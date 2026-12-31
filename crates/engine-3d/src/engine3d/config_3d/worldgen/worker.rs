//! Scan y meshing CPU del plugin en un hilo aparte del render.
//!
//! El hilo del engine no llama a `wg_chunk_status` / `wg_mesh_chunk` /
//! `wg_chunk_textures` mientras este worker está en un job. Un `generation`
//! nuevo invalida el job; el worker termina la llamada FFI en curso y sale.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use glam::Vec3;

use crate::engine3d::config_3d::worldgen::abi::{Status, WgChunkTextures, WgMeshBuffers};
use crate::engine3d::config_3d::worldgen::loader::WorldgenLibrary;
use crate::engine3d::config_3d::worldgen::types::{
    ChunkKey, PendingChunk, SCAN_COLUMNS_PER_FRAME, ScanCursor,
};
use crate::engine3d::mesh::Vertex;

/// Tope de mallas CPU en vuelo: el worker se bloquea si el tick no drena.
pub const WORKER_RESULT_BOUND: usize = 8;

/// Upper bounds for plugin-provided mesh buffers. Legitimate plugin chunks use
/// a padded 34^3 grid at LOD 0 (at most ~157k vertex slots) and at most 15
/// indices per cell (~540k indices); these caps keep ample headroom while
/// rejecting corrupt counts before any `from_raw_parts`.
const MAX_CHUNK_VERTICES: usize = 1 << 19;
const MAX_CHUNK_INDICES: usize = 1 << 21;

/// Plugin splat/albedo textures are at most `SPLAT_DIM = 64` texels per side at
/// LOD 0; 1024 is a generous hard cap over `len == dim * dim * 4` bytes.
const MAX_TEXTURE_DIM: u32 = 1024;
const MAX_TEXTURE_BYTES: usize = 4 * 1024 * 1024;

struct MeshBuffersGuard {
    ffi: WorldgenFfi,
    buffers: WgMeshBuffers,
}

impl Drop for MeshBuffersGuard {
    fn drop(&mut self) {
        // # Seguridad: el struct proviene de esta misma biblioteca y se libera una sola vez.
        unsafe { (self.ffi.free_mesh_buffers)(&self.buffers) };
    }
}

struct WaterGuard {
    api: rai_plugin_api::WorldgenWaterApiV1,
    out: rai_plugin_api::WgWater,
}

impl Drop for WaterGuard {
    fn drop(&mut self) {
        // # Safety: the output comes from this library and is released once.
        unsafe { (self.api.free_water)(&self.out) };
    }
}

/// Copies the lakes and rivers of a world out of the plugin.
///
/// # Safety
///
/// `handle` must be a live world of the library of `api`, used by no one else.
unsafe fn read_water(
    api: rai_plugin_api::WorldgenWaterApiV1,
    handle: *mut std::ffi::c_void,
) -> Result<(Vec<rai_plugin_api::WgWaterColumn>, f32), String> {
    let mut guard = WaterGuard {
        api,
        out: rai_plugin_api::WgWater::empty(),
    };
    // # Safety: live handle and writable output, as required above.
    let status = unsafe { (api.water)(handle, &mut guard.out) };
    if status != Status::Ok as i32 {
        return Err(format!("wg_water = {status}"));
    }
    let (data, len, cell) = (guard.out.data, guard.out.len, guard.out.cell_size);
    if len == 0 {
        return Ok((Vec::new(), cell));
    }
    if data.is_null()
        || !(data as usize).is_multiple_of(std::mem::align_of::<rai_plugin_api::WgWaterColumn>())
        || len > rai_plugin_api::WORLDGEN_WATER_MAX_COLUMNS
        || !(0.25..=8.0).contains(&cell)
    {
        return Err(format!("wg_water: invalid output (len={len}, cell={cell})"));
    }
    // # Safety: non-null, aligned and capped; copied before the guard frees it.
    let mut columns = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
    columns.retain(|c| {
        // Indices far outside any world would only allocate tiles.
        c.x.unsigned_abs() < 8192
            && c.z.unsigned_abs() < 8192
            && c.floor.is_finite()
            && c.level.is_finite()
            && c.flow.iter().all(|v| v.is_finite())
    });
    Ok((columns, cell))
}

struct ChunkTexturesGuard {
    ffi: WorldgenFfi,
    buffers: WgChunkTextures,
}

impl Drop for ChunkTexturesGuard {
    fn drop(&mut self) {
        // # Seguridad: el struct proviene de esta misma biblioteca y se libera una sola vez.
        unsafe { (self.ffi.free_chunk_textures)(&self.buffers) };
    }
}

/// Frees a newly created plugin world handle if the job unwinds or cancels
/// before the handle is delivered to the engine.
struct NewWorldGuard {
    ffi: WorldgenFfi,
    handle: *mut std::ffi::c_void,
    armed: bool,
}

impl Drop for NewWorldGuard {
    fn drop(&mut self) {
        if self.armed && !self.handle.is_null() {
            // # Seguridad: handle recién creado por esta misma FFI.
            unsafe { (self.ffi.world_free)(self.handle) };
        }
    }
}

/// Punteros ABI copiados. Válidos mientras viva la `WorldgenLibrary` del engine.
#[derive(Clone, Copy)]
pub struct WorldgenFfi {
    pub world_create: unsafe extern "C" fn(*const u8, usize) -> *mut std::ffi::c_void,
    pub world_free: unsafe extern "C" fn(*mut std::ffi::c_void),
    pub chunk_status: unsafe extern "C" fn(*const std::ffi::c_void, i32, i32, i32) -> i32,
    pub mesh_chunk:
        unsafe extern "C" fn(*mut std::ffi::c_void, i32, i32, i32, u32, *mut WgMeshBuffers) -> i32,
    pub last_error: unsafe extern "C" fn(*const std::ffi::c_void, *mut u8, usize) -> usize,
    pub free_mesh_buffers: unsafe extern "C" fn(*const WgMeshBuffers),
    pub chunk_textures:
        unsafe extern "C" fn(*mut std::ffi::c_void, i32, i32, u32, *mut WgChunkTextures) -> i32,
    pub free_chunk_textures: unsafe extern "C" fn(*const WgChunkTextures),
}

impl WorldgenLibrary {
    pub fn ffi(&self) -> WorldgenFfi {
        WorldgenFfi {
            world_create: self.world_create,
            world_free: self.world_free,
            chunk_status: self.chunk_status,
            mesh_chunk: self.mesh_chunk,
            last_error: self.last_error,
            free_mesh_buffers: self.free_mesh_buffers,
            chunk_textures: self.chunk_textures,
            free_chunk_textures: self.free_chunk_textures,
        }
    }
}

pub struct WorldgenRunJob {
    pub generation: u64,
    pub handle: usize,
    pub create_json: Option<String>,
    pub ffi: WorldgenFfi,
    /// Set when the lakes and rivers have to be computed after the meshes.
    pub water: Option<rai_plugin_api::WorldgenWaterApiV1>,
    pub scan: Option<ScanCursor>,
    pub pending: Vec<PendingChunk>,
    pub origin: [f32; 3],
}

pub enum WorldgenJob {
    Run(Box<WorldgenRunJob>),
    Shutdown,
}

#[derive(Clone, Debug)]
struct ColumnSplatData {
    splat: Vec<u8>,
    forest: Vec<u8>,
    dim: u32,
    biome: u8,
}

type ColumnSplat = Option<ColumnSplatData>;
type ColumnSplatCache = std::collections::HashMap<(i32, i32), ColumnSplat>;

pub enum WorldgenWorkerMsg {
    WorldCreated {
        generation: u64,
        handle: usize,
    },
    ScanProgress {
        generation: u64,
        completed: u32,
        total: u32,
    },
    MeshPhase {
        generation: u64,
        total: u32,
    },
    ChunkReady {
        generation: u64,
        chunk: PendingCpuChunk,
    },
    Water {
        generation: u64,
        columns: Vec<rai_plugin_api::WgWaterColumn>,
        cell: f32,
    },
    Failed {
        generation: u64,
        message: String,
    },
    Cancelled {
        generation: u64,
    },
    Finished {
        generation: u64,
    },
}

#[derive(Debug)]
pub struct PendingCpuChunk {
    pub key: ChunkKey,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub splat: Option<(Vec<u8>, u32)>,
    pub forest_splat: Option<(Vec<u8>, u32)>,
    pub biome: Option<u8>,
}

pub fn spawn_worldgen_worker(
    live: Arc<AtomicU64>,
) -> (
    Sender<WorldgenJob>,
    Receiver<WorldgenWorkerMsg>,
    JoinHandle<()>,
) {
    let (job_tx, job_rx) = mpsc::channel::<WorldgenJob>();
    let (msg_tx, msg_rx) = mpsc::sync_channel::<WorldgenWorkerMsg>(WORKER_RESULT_BOUND);
    let join = std::thread::Builder::new()
        .name("rai-worldgen".into())
        .spawn(move || worker_loop(live, job_rx, msg_tx))
        .expect("no se pudo crear el hilo rai-worldgen");
    (job_tx, msg_rx, join)
}

fn worker_loop(
    live: Arc<AtomicU64>,
    job_rx: Receiver<WorldgenJob>,
    msg_tx: mpsc::SyncSender<WorldgenWorkerMsg>,
) {
    while let Ok(job) = job_rx.recv() {
        match job {
            WorldgenJob::Shutdown => break,
            WorldgenJob::Run(job) => run_job(&live, &msg_tx, job),
        }
    }
}

fn run_job(
    live: &AtomicU64,
    msg_tx: &mpsc::SyncSender<WorldgenWorkerMsg>,
    job: Box<WorldgenRunJob>,
) {
    let generation = job.generation;
    let result = catch_unwind(AssertUnwindSafe(move || {
        run_job_inner(live, msg_tx, *job);
    }));
    if let Err(payload) = result {
        let _ = msg_tx.send(WorldgenWorkerMsg::Failed {
            generation,
            message: format!("panic en rai-worldgen: {}", panic_message(&payload)),
        });
    }
}

fn run_job_inner(
    live: &AtomicU64,
    msg_tx: &mpsc::SyncSender<WorldgenWorkerMsg>,
    job: WorldgenRunJob,
) {
    let generation = job.generation;
    let ffi = job.ffi;
    let origin = Vec3::from_array(job.origin);
    let mut handle = job.handle as *mut std::ffi::c_void;
    let mut pending = job.pending;
    let mut create_json = job.create_json;
    if !still_current(live, generation) {
        let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
        return;
    }

    if let Some(json) = create_json.take() {
        // # Seguridad: buffer de solo lectura de json.len() bytes.
        let created = unsafe { (ffi.world_create)(json.as_ptr(), json.len()) };
        if created.is_null() {
            let _ = msg_tx.send(WorldgenWorkerMsg::Failed {
                generation,
                message: last_error_text(ffi, std::ptr::null()),
            });
            return;
        }
        let mut guard = NewWorldGuard {
            ffi,
            handle: created,
            armed: true,
        };
        if !still_current(live, generation) {
            // Nobody owns the handle yet: free it in the plugin before telling
            // the engine the job is over and that it may unload the library.
            drop(guard);
            let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
            return;
        }
        if msg_tx
            .send(WorldgenWorkerMsg::WorldCreated {
                generation,
                handle: created as usize,
            })
            .is_err()
        {
            return;
        }
        // The engine now owns the handle (even if the generation is stale, it
        // defers `world_free` until this job sends its terminal message).
        guard.armed = false;
        handle = created;
    } else if handle.is_null() {
        let _ = msg_tx.send(WorldgenWorkerMsg::Failed {
            generation,
            message: "worldgen sin handle de mundo".into(),
        });
        return;
    }

    if let Some(mut scan) = job.scan {
        match scan_columns(live, generation, handle, ffi, &mut scan, msg_tx) {
            ScanOutcome::Cancelled => {
                let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
                return;
            }
            ScanOutcome::Failed(message) => {
                let _ = msg_tx.send(WorldgenWorkerMsg::Failed {
                    generation,
                    message,
                });
                return;
            }
            ScanOutcome::Done => {
                pending = scan.collected;
                super::dedupe_pending(&mut pending);
                super::finalize_pending(
                    &mut pending,
                    scan.cell,
                    Vec3::from_array(scan.camera),
                    origin,
                );
            }
        }
    }

    if !still_current(live, generation) {
        let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
        return;
    }

    let total = pending.len() as u32;
    if msg_tx
        .send(WorldgenWorkerMsg::MeshPhase { generation, total })
        .is_err()
    {
        return;
    }

    let mut splat_cache = ColumnSplatCache::new();
    while let Some(chunk) = pending.pop() {
        if !still_current(live, generation) {
            let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
            return;
        }
        match mesh_chunk_cpu(ffi, handle, chunk.key, 0, &mut splat_cache) {
            Ok(cpu) => {
                if msg_tx
                    .send(WorldgenWorkerMsg::ChunkReady {
                        generation,
                        chunk: cpu,
                    })
                    .is_err()
                {
                    return;
                }
            }
            Err(message) => {
                let _ = msg_tx.send(WorldgenWorkerMsg::Failed {
                    generation,
                    message,
                });
                return;
            }
        }
    }

    if let Some(api) = job.water
        && still_current(live, generation)
    {
        // # Safety: live world; the engine leaves it alone until this job ends.
        match unsafe { read_water(api, handle) } {
            Ok((columns, cell)) => {
                let _ = msg_tx.send(WorldgenWorkerMsg::Water {
                    generation,
                    columns,
                    cell,
                });
            }
            // The world is still good without its water.
            Err(error) => log::warn!("[agua] {error}"),
        }
    }

    if still_current(live, generation) {
        let _ = msg_tx.send(WorldgenWorkerMsg::Finished { generation });
    } else {
        let _ = msg_tx.send(WorldgenWorkerMsg::Cancelled { generation });
    }
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic desconocido".to_string()
    }
}

enum ScanOutcome {
    Done,
    Cancelled,
    Failed(String),
}

fn scan_columns(
    live: &AtomicU64,
    generation: u64,
    handle: *mut std::ffi::c_void,
    ffi: WorldgenFfi,
    scan: &mut ScanCursor,
    msg_tx: &mpsc::SyncSender<WorldgenWorkerMsg>,
) -> ScanOutcome {
    let mut scanned = 0usize;
    while let Some((cx, cz)) = next_scan_column(scan) {
        if !still_current(live, generation) {
            return ScanOutcome::Cancelled;
        }
        if let Some(message) = scan_column(scan, ffi, handle, cx, cz) {
            return ScanOutcome::Failed(message);
        }
        scanned += 1;
        if scanned.is_multiple_of(SCAN_COLUMNS_PER_FRAME) {
            let (completed, total) = scan_progress(scan);
            if msg_tx
                .send(WorldgenWorkerMsg::ScanProgress {
                    generation,
                    completed,
                    total,
                })
                .is_err()
            {
                return ScanOutcome::Cancelled;
            }
        }
    }
    ScanOutcome::Done
}

fn scan_column(
    scan: &mut ScanCursor,
    ffi: WorldgenFfi,
    handle: *mut std::ffi::c_void,
    cx: i32,
    cz: i32,
) -> Option<String> {
    for cy in scan.min_y..=scan.max_y {
        // # Seguridad: handle vivo; el engine no llama a la DLL hasta Cancelled/Finished.
        let status = unsafe { (ffi.chunk_status)(handle, cx, cy, cz) };
        if status == 1 {
            scan.collected.push(PendingChunk { key: (cx, cy, cz) });
        } else if status < 0 {
            return Some(format!("wg_chunk_status({cx}, {cy}, {cz}) inválido"));
        }
    }
    None
}

pub fn next_scan_column(scan: &mut ScanCursor) -> Option<(i32, i32)> {
    if let Some(columns) = scan.columns.as_ref() {
        let pair = *columns.get(scan.column_index)?;
        scan.column_index += 1;
        return Some(pair);
    }
    if scan.cz >= scan.cz_max {
        return None;
    }
    let cx = scan.cx;
    let cz = scan.cz;
    scan.cx += 1;
    if scan.cx >= scan.cx_max {
        scan.cx = scan.cx_min;
        scan.cz += 1;
    }
    Some((cx, cz))
}

pub fn scan_progress(scan: &ScanCursor) -> (u32, u32) {
    match scan.columns.as_ref() {
        Some(columns) => (scan.column_index as u32, columns.len().max(1) as u32),
        None => {
            let width = (scan.cx_max - scan.cx_min).max(0);
            let height = (scan.cz_max - scan.cz_min).max(0);
            let scanned = (scan.cz - scan.cz_min).max(0) * width + (scan.cx - scan.cx_min).max(0);
            (scanned as u32, (width * height).max(1) as u32)
        }
    }
}

fn mesh_chunk_cpu(
    ffi: WorldgenFfi,
    handle: *mut std::ffi::c_void,
    key: ChunkKey,
    lod: u32,
    splat_cache: &mut ColumnSplatCache,
) -> Result<PendingCpuChunk, String> {
    let (cx, cy, cz) = key;
    let mut buffers = MeshBuffersGuard {
        ffi,
        buffers: WgMeshBuffers::empty(),
    };
    // # Seguridad: handle vivo de esta generación; out es un struct del ABI.
    let status = unsafe { (ffi.mesh_chunk)(handle, cx, cy, cz, lod, &mut buffers.buffers) };
    if status != Status::Ok as i32 {
        return Err(format!(
            "wg_mesh_chunk({cx}, {cy}, {cz}) = {status:?}: {}",
            last_error_text(ffi, handle)
        ));
    }
    let vertices = copy_vertices(&buffers.buffers)?;
    let indices = copy_indices(&buffers.buffers)?;
    // Free before making any other plugin call; Drop owns the single free on
    // error/panic paths too.
    drop(buffers);

    let splat = match splat_cache.entry((cx, cz)) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let pixels = copy_column_splat(ffi, handle, cx, cz)?;
            entry.insert(pixels.clone());
            pixels
        }
    };
    let (splat, forest_splat, biome) = match splat {
        Some(data) => (
            Some((data.splat, data.dim)),
            Some((data.forest, data.dim)),
            Some(data.biome),
        ),
        None => (None, None, None),
    };

    Ok(PendingCpuChunk {
        key,
        vertices,
        indices,
        splat,
        forest_splat,
        biome,
    })
}

fn aligned_to<T>(ptr: *const T) -> bool {
    (ptr as usize).is_multiple_of(std::mem::align_of::<T>())
}

fn copy_vertices(buffers: &WgMeshBuffers) -> Result<Vec<Vertex>, String> {
    let count = buffers.vertex_count;
    if count == 0 {
        return Ok(Vec::new());
    }
    if count > MAX_CHUNK_VERTICES {
        return Err(format!(
            "wg_mesh_chunk: vertex_count={count} supera el máximo {MAX_CHUNK_VERTICES}"
        ));
    }
    let pos_len = count
        .checked_mul(3)
        .ok_or_else(|| format!("wg_mesh_chunk: vertex_count={count} desborda"))?;
    let uv_len = count
        .checked_mul(2)
        .ok_or_else(|| format!("wg_mesh_chunk: vertex_count={count} desborda"))?;
    if buffers.positions.is_null() || buffers.normals.is_null() || buffers.uvs.is_null() {
        return Err(format!(
            "wg_mesh_chunk: punteros nulos con vertex_count={count}"
        ));
    }
    if !aligned_to(buffers.positions) || !aligned_to(buffers.normals) || !aligned_to(buffers.uvs) {
        return Err(format!(
            "wg_mesh_chunk: punteros desalineados con vertex_count={count}"
        ));
    }
    // # Seguridad: punteros no nulos/alneados y longitudes comprobadas.
    let (positions, normals, uvs) = unsafe {
        (
            std::slice::from_raw_parts(buffers.positions, pos_len),
            std::slice::from_raw_parts(buffers.normals, pos_len),
            std::slice::from_raw_parts(buffers.uvs, uv_len),
        )
    };
    let mut vertices = Vec::with_capacity(count);
    for i in 0..count {
        let (u, tangent) = super::splat::unpack_terrain_uv(uvs[i * 2]);
        vertices.push(Vertex {
            position: [positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]],
            normal: [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]],
            uv: [u, uvs[i * 2 + 1]],
            tangent,
        });
    }
    Ok(vertices)
}

fn copy_indices(buffers: &WgMeshBuffers) -> Result<Vec<u32>, String> {
    let count = buffers.index_count;
    if count == 0 {
        return Ok(Vec::new());
    }
    if count > MAX_CHUNK_INDICES {
        return Err(format!(
            "wg_mesh_chunk: index_count={count} supera el máximo {MAX_CHUNK_INDICES}"
        ));
    }
    if !count.is_multiple_of(3) {
        return Err(format!(
            "wg_mesh_chunk: index_count={count} no es múltiplo de 3"
        ));
    }
    if buffers.indices.is_null() {
        return Err(format!(
            "wg_mesh_chunk: puntero de índices nulo con index_count={count}"
        ));
    }
    if !aligned_to(buffers.indices) {
        return Err(format!(
            "wg_mesh_chunk: puntero de índices desalineado con index_count={count}"
        ));
    }
    // # Seguridad: puntero no nulo/alneado y longitud acotada.
    Ok(unsafe { std::slice::from_raw_parts(buffers.indices, count) }.to_vec())
}

fn copy_column_splat(
    ffi: WorldgenFfi,
    handle: *mut std::ffi::c_void,
    cx: i32,
    cz: i32,
) -> Result<ColumnSplat, String> {
    let mut guard = ChunkTexturesGuard {
        ffi,
        buffers: WgChunkTextures::empty(),
    };
    // # Seguridad: handle vivo; struct del ABI.
    let status = unsafe { (ffi.chunk_textures)(handle, cx, cz, 0, &mut guard.buffers) };
    if status != Status::Ok as i32 {
        return Ok(None);
    }
    let splat_nonnull = !guard.buffers.splat.is_null();
    let albedo_nonnull = !guard.buffers.albedo.is_null();
    if !splat_nonnull && !albedo_nonnull {
        if guard.buffers.len == 0 && guard.buffers.dim == 0 {
            return Ok(None);
        }
        return Err(format!(
            "wg_chunk_textures({cx}, {cz}): punteros nulos con len={} dim={}",
            guard.buffers.len, guard.buffers.dim
        ));
    }
    let dim = guard.buffers.dim;
    if dim == 0 {
        return Err(format!(
            "wg_chunk_textures({cx}, {cz}): dim=0 con texturas no nulas"
        ));
    }
    if dim > MAX_TEXTURE_DIM {
        return Err(format!(
            "wg_chunk_textures({cx}, {cz}): dim={dim} supera el máximo {MAX_TEXTURE_DIM}"
        ));
    }
    let side = dim as usize;
    let expected = side
        .checked_mul(side)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| format!("wg_chunk_textures({cx}, {cz}): dim={dim} desborda"))?;
    if guard.buffers.len > MAX_TEXTURE_BYTES || guard.buffers.len != expected {
        return Err(format!(
            "wg_chunk_textures({cx}, {cz}): len={} != dim*dim*4={expected} (dim={dim})",
            guard.buffers.len
        ));
    }
    let biome = guard.buffers.biome;
    if biome as usize >= rai_plugin_api::worldgen::BIOME_NAMES.len() {
        return Err(format!(
            "wg_chunk_textures({cx}, {cz}): biome={biome} fuera de rango"
        ));
    }
    let source_ptr = if splat_nonnull {
        guard.buffers.splat
    } else {
        guard.buffers.albedo
    };
    // # Seguridad: puntero no nulo (u8 siempre alineado) y len==dim²*4 acotado.
    let splat = unsafe { std::slice::from_raw_parts(source_ptr, guard.buffers.len) }.to_vec();
    let mut forest = vec![0u8; guard.buffers.len];
    if albedo_nonnull {
        // # Seguridad: puntero no nulo y len==dim²*4 acotado.
        let albedo = unsafe { std::slice::from_raw_parts(guard.buffers.albedo, guard.buffers.len) };
        for (i, px) in albedo.as_chunks::<4>().0.iter().enumerate() {
            // Alpha del albedo = peso de bosque (contrato plugin+engine).
            forest[i * 4] = px[3];
        }
    }
    drop(guard);
    Ok(Some(ColumnSplatData {
        splat,
        forest,
        dim,
        biome,
    }))
}

fn last_error_text(ffi: WorldgenFfi, world: *const std::ffi::c_void) -> String {
    let mut buffer = [0u8; 512];
    // # Seguridad: buffer local; firma del contrato.
    let n = unsafe { (ffi.last_error)(world, buffer.as_mut_ptr(), buffer.len()) };
    let len = n.min(buffer.len().saturating_sub(1));
    std::str::from_utf8(&buffer[..len])
        .unwrap_or("error del plugin ilegible")
        .trim_end_matches('\0')
        .to_string()
}

fn still_current(live: &AtomicU64, generation: u64) -> bool {
    live.load(Ordering::Acquire) == generation
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_scan(cx_min: i32, cx_max: i32, cz_min: i32, cz_max: i32) -> ScanCursor {
        ScanCursor {
            cx: cx_min,
            cz: cz_min,
            cx_min,
            cx_max,
            cz_min,
            cz_max,
            min_y: 0,
            max_y: 0,
            cell: 32.0,
            camera: [0.0; 3],
            collected: Vec::new(),
            columns: None,
            column_index: 0,
        }
    }

    #[test]
    fn next_scan_column_recorre_el_rectangulo() {
        let mut scan = empty_scan(0, 2, 0, 2);
        let mut seen = Vec::new();
        while let Some(pair) = next_scan_column(&mut scan) {
            seen.push(pair);
        }
        assert_eq!(seen, vec![(0, 0), (1, 0), (0, 1), (1, 1)]);
    }

    #[test]
    fn next_scan_column_sigue_la_lista_explicita() {
        let mut scan = empty_scan(0, 0, 0, 0);
        scan.columns = Some(vec![(3, 1), (4, 1)]);
        assert_eq!(next_scan_column(&mut scan), Some((3, 1)));
        assert_eq!(next_scan_column(&mut scan), Some((4, 1)));
        assert_eq!(next_scan_column(&mut scan), None);
        let (completed, total) = scan_progress(&scan);
        assert_eq!((completed, total), (2, 2));
    }

    #[test]
    fn copy_vertices_validates_pointers_and_caps() {
        let mut buffers = WgMeshBuffers::empty();
        buffers.vertex_count = 1;
        assert!(copy_vertices(&buffers).is_err());
        buffers.vertex_count = MAX_CHUNK_VERTICES + 1;
        assert!(copy_vertices(&buffers).is_err());

        let mut positions = [1.0f32, 2.0, 3.0];
        let mut normals = [0.0f32, 1.0, 0.0];
        let mut uvs = [0.0f32, 1.0];
        buffers.vertex_count = 1;
        buffers.positions = positions.as_mut_ptr();
        buffers.normals = normals.as_mut_ptr();
        buffers.uvs = uvs.as_mut_ptr();
        let vertices = copy_vertices(&buffers).expect("valid vertex buffer");
        assert_eq!(vertices.len(), 1);
        assert_eq!(vertices[0].position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn copy_indices_validates_caps_and_triangle_multiple() {
        let mut indices = [0u32, 1, 2];
        let mut buffers = WgMeshBuffers::empty();
        buffers.indices = indices.as_mut_ptr();
        buffers.index_count = 3;
        assert_eq!(copy_indices(&buffers).expect("valid indices").len(), 3);

        buffers.index_count = 2;
        assert!(copy_indices(&buffers).is_err());
        buffers.index_count = MAX_CHUNK_INDICES + 3;
        assert!(copy_indices(&buffers).is_err());
        buffers.index_count = 3;
        buffers.indices = std::ptr::null_mut();
        assert!(copy_indices(&buffers).is_err());
    }
}
