//! Exports `#[unsafe(no_mangle)]` de la DLL del plugin.
//!
//! Cada export captura panics con `catch_unwind(AssertUnwindSafe(..))` y registra
//! el error en el handle para `wg_last_error`. Ninguna lógica unsafe vive aquí:
//! las exports son adaptadores finos sobre la API segura del crate, y los bloques
//! `unsafe` se limitan a la desreferenciación validada de punteros del contrato.

use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, OnceLock};

use rai_plugin_api::worldgen::WorldgenApiV1;
use rai_plugin_api::{
    PLUGIN_API_VERSION, PLUGIN_CAPABILITY_WORLDGEN, PLUGIN_CAPABILITY_WORLDGEN_WATER,
    PluginDescriptorV1, PluginStatus, PluginStr, WgWater, WorldgenWaterApiV1,
};

use super::abi::{ABI_VERSION, Status, WgChunkTextures, WgMeshBuffers, WgScatterPlacements};
use super::buffers;
use crate::biomes::BiomeMap;
use crate::chunks::{CHUNK_SIZE, ChunkKey, active_y_chunks, sample_chunk_grid_lod};
use crate::config::WorldGenConfig;
use crate::field::DensityField;
use crate::mesher::mesh_chunk;
use crate::scatter::{ScatterRules, blueprint_hash, is_tree_blueprint, scatter, thin_summit_trees};
use crate::splat::{SplatContext, chunk_splat};
use crate::water::{WaterColumns, generate_water};

/// Estado opaco del mundo generado, expuesto como handle `*mut WgWorld`.
pub struct WgWorld {
    config: WorldGenConfig,
    field: DensityField,
    biomes: BiomeMap,
    last_error: Mutex<String>,
    /// Capas Y activas por columna XZ. El barrido pregunta cada (cx,cy,cz);
    /// sin esto el pruning 5×5 se recalcula por cada capa Y.
    column_cache: Mutex<HashMap<(i32, i32), Vec<i32>>>,
    /// `water.fill` of the config; on unless turned off.
    fills_water: bool,
    /// Lakes and rivers, computed once: every scatter call needs them.
    water: OnceLock<WaterColumns>,
}

impl WgWorld {
    fn water(&self) -> &WaterColumns {
        self.water
            .get_or_init(|| generate_water(&self.field, &self.config))
    }

    fn set_error(&self, message: String) {
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = message;
        }
    }
}

const MAX_CONFIG_BYTES: usize = 4 * 1024 * 1024;

/// Crea un mundo a partir de un JSON de configuración (`WorldGenConfig`, camelCase).
///
/// Devuelve nulo si el JSON es inválido o no pasa la validación; en ese caso el
/// motivo queda en `wg_last_error(null)` (error global del proceso).
///
/// # Safety
///
/// `config_json` debe apuntar a un buffer de solo lectura de exactamente
/// `config_len` bytes, válido durante la llamada.
pub unsafe extern "C" fn wg_world_create(config_json: *const u8, config_len: usize) -> *mut c_void {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if config_json.is_null() || config_len == 0 || config_len > MAX_CONFIG_BYTES {
            return Err("config vacia o demasiado grande".to_string());
        }
        // # Seguridad: buffer de solo lectura de `config_len` bytes según el contrato.
        let json = unsafe { std::slice::from_raw_parts(config_json, config_len) };
        let json = std::str::from_utf8(json).map_err(|err| err.to_string())?;
        let mut config =
            serde_json::from_str::<WorldGenConfig>(json).map_err(|err| err.to_string())?;
        config.validate().map_err(|err| err.to_string())?;
        crate::scale::fit_config_to_world(&mut config);
        let fills_water = serde_json::from_str::<serde_json::Value>(json)
            .ok()
            .and_then(|config| config.get("water")?.get("fill")?.as_bool())
            .unwrap_or(true);
        let field = DensityField::new(&config);
        let biomes = BiomeMap::for_field(&config, &field);
        if let Some(desert) = biomes.desert_shortfall() {
            eprintln!(
                "[worldgen] Desierto reducido: ocupa el {:.0} % del suelo en vez del {:.0} % \
                 (solo cabe en la zona baja y lejos del agua).",
                desert.actual * 100.0,
                desert.requested * 100.0
            );
        }
        let world = WgWorld {
            config,
            field,
            biomes,
            last_error: Mutex::new(String::new()),
            column_cache: Mutex::new(HashMap::new()),
            fills_water,
            water: OnceLock::new(),
        };
        Ok(Box::into_raw(Box::new(world)).cast::<c_void>())
    }));

    match result {
        Ok(Ok(handle)) => handle,
        Ok(Err(message)) => {
            set_global_error(message);
            std::ptr::null_mut()
        }
        Err(panic) => {
            set_global_error(format!(
                "panic en wg_world_create: {}",
                panic_message(&panic)
            ));
            std::ptr::null_mut()
        }
    }
}

/// Libera un mundo creado por `wg_world_create`. Nulo es válido (no-op).
///
/// # Safety
///
/// `world` debe provenir de `wg_world_create` y no usarse después.
pub unsafe extern "C" fn wg_world_free(world: *mut c_void) {
    if !world.is_null() {
        // # Seguridad: handle opaco de esta DLL, no usado después del free.
        drop(unsafe { Box::from_raw(world.cast::<WgWorld>()) });
    }
}

/// Indica si el chunk necesita malla: `1` = hay contenido, `0` = chunk vacío
/// (aire), `-1` = handle nulo o chunk fuera de rango.
///
/// El engine lo usa para el Y-layer pruning antes de pedir mallas.
///
/// # Safety
///
/// `world` debe ser un handle válido de `wg_world_create` (o nulo).
pub unsafe extern "C" fn wg_chunk_status(world: *const c_void, cx: i32, cy: i32, cz: i32) -> i32 {
    // # Seguridad: handle opaco de esta DLL.
    let world = unsafe { world.cast::<WgWorld>().as_ref() };
    let Some(world) = world else {
        return -1;
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        if !chunk_in_range(&world.config, cx, cz) {
            return 0;
        }
        let active = cached_active_y(world, cx, cz);
        if active.contains(&cy) { 1 } else { 0 }
    }));
    result.unwrap_or(-1)
}

/// Genera la malla del chunk y entrega los buffers en `out`.
///
/// El chunk vacío es un `Status::Ok` con contadores a 0. El consumidor copia los
/// buffers a su memoria/GPU y libera con `wg_free_mesh_buffers` (allocator único).
///
/// Devuelve `0` ([`Status::Ok`]) o el código del [`Status`] de error.
///
/// # Safety
///
/// `world` debe ser un handle válido de `wg_world_create`; `out` debe apuntar a
/// un `WgMeshBuffers` escribible (o ser nulo para invalidar la llamada).
pub unsafe extern "C" fn wg_mesh_chunk(
    world: *mut c_void,
    cx: i32,
    cy: i32,
    cz: i32,
    lod: u32,
    out: *mut WgMeshBuffers,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // # Seguridad: handle opaco de esta DLL; `out` es un struct del contrato.
        let world = unsafe { world.cast::<WgWorld>().as_mut() }.ok_or(Status::NullArgument)?;
        let out = unsafe { out.as_mut() }.ok_or(Status::NullArgument)?;
        *out = WgMeshBuffers::empty();

        if !chunk_in_range(&world.config, cx, cz) {
            return Err(Status::ChunkOutOfRange);
        }

        let chunk = ChunkKey {
            x: cx,
            y: cy,
            z: cz,
        };
        let grid = sample_chunk_grid_lod(&world.field, &world.config, chunk, lod);
        *out = buffers::mesh_into_raw(mesh_chunk(grid));
        Ok(())
    }));

    match result {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(status)) => {
            // # Seguridad: `world` ya se validó dentro del closure; aquí solo
            // reconsultamos el handle para registrar el error.
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("{status:?}"));
            }
            status as i32
        }
        Err(panic) => {
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("panic en wg_mesh_chunk: {}", panic_message(&panic)));
            }
            Status::InternalPanic as i32
        }
    }
}

/// Copia el último error del handle a `buffer` (UTF-8, truncado a `cap` bytes y
/// terminado en NUL). Devuelve el número de bytes escritos (sin NUL). Con handle
/// nulo usa el error global del proceso.
///
/// # Safety
///
/// `buffer` debe apuntar a memoria escribible de al menos `cap` bytes, o ser nulo
/// con `cap == 0` para consultar el largo necesario.
pub unsafe extern "C" fn wg_last_error(world: *const c_void, buffer: *mut u8, cap: usize) -> usize {
    let message = if world.is_null() {
        GLOBAL_ERROR
            .lock()
            .map(|slot| slot.clone())
            .unwrap_or_default()
    } else {
        // # Seguridad: handle opaco de esta DLL.
        let world = unsafe { world.cast::<WgWorld>().as_ref() };
        world
            .and_then(|w| w.last_error.lock().ok().map(|slot| slot.clone()))
            .unwrap_or_default()
    };
    if buffer.is_null() || cap == 0 {
        return message.len();
    }
    let bytes = message.as_bytes();
    let n = bytes.len().min(cap - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, n);
        // # Seguridad: buffer tiene al menos `cap` bytes según el contrato.
        *buffer.add(n) = 0;
    }
    n
}

/// Libera los buffers de una malla entregada por `wg_mesh_chunk`.
///
/// Debe llamarse una única vez por `WgMeshBuffers` recibido, con el mismo struct
/// (los contadores definen la longitud exacta de cada allocation). Nulo es válido.
///
/// # Safety
///
/// `buffers` debe provenir de esta misma DLL (allocator único). Tras la llamada,
/// los punteros del struct quedan invalidados y el struct no debe liberarse de nuevo.
pub unsafe extern "C" fn wg_free_mesh_buffers(buffers: *const WgMeshBuffers) {
    // # Seguridad: puntero a struct del contrato entregado por `wg_mesh_chunk`.
    let buffers = unsafe { buffers.as_ref() };
    if let Some(buffers) = buffers {
        unsafe { buffers::free_mesh_buffers(buffers) };
    }
}

/// Genera los buffers de texturas de una columna de chunks (splat + albedo).
///
/// El splat es por columna de superficie: todos los chunks Y de la misma columna
/// comparten texturas. El consumidor copia y libera con `wg_free_chunk_textures`.
///
/// # Safety
///
/// `world` debe ser un handle válido; `out` un `WgChunkTextures` escribible.
pub unsafe extern "C" fn wg_chunk_textures(
    world: *mut c_void,
    cx: i32,
    cz: i32,
    lod: u32,
    out: *mut WgChunkTextures,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // # Seguridad: handle opaco de esta DLL y struct del contrato.
        let world = unsafe { world.cast::<WgWorld>().as_mut() }.ok_or(Status::NullArgument)?;
        let out = unsafe { out.as_mut() }.ok_or(Status::NullArgument)?;
        *out = WgChunkTextures::empty();

        if !chunk_in_range(&world.config, cx, cz) {
            return Err(Status::ChunkOutOfRange);
        }

        let ctx = SplatContext::new(
            &world.field,
            &world.biomes,
            world.config.bounds.height,
            world.config.resolution.voxel_size,
        )
        .with_water(world.water());
        let (splat, albedo, dim, biome) = chunk_splat(&world.field, &ctx, cx, cz, lod);
        *out = buffers::textures_into_raw(splat, albedo, dim, biome);
        Ok(())
    }));

    match result {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(status)) => {
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("{status:?}"));
            }
            status as i32
        }
        Err(panic) => {
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!(
                    "panic en wg_chunk_textures: {}",
                    panic_message(&panic)
                ));
            }
            Status::InternalPanic as i32
        }
    }
}

/// Libera los buffers de texturas entregados por `wg_chunk_textures`.
///
/// # Safety
///
/// `textures` debe provenir de esta misma DLL (allocator único), liberado una
/// única vez. Nulo es válido.
pub unsafe extern "C" fn wg_free_chunk_textures(textures: *const WgChunkTextures) {
    // # Seguridad: puntero a struct del contrato entregado por wg_chunk_textures.
    let textures = unsafe { textures.as_ref() };
    if let Some(textures) = textures {
        unsafe { buffers::free_chunk_textures(textures) };
    }
}

/// Calcula las colocaciones de un blueprint según las reglas (JSON camelCase de
/// `ScatterRules` + campo obligatorio `blueprintId`).
///
/// El consumidor copia el array y libera con `wg_free_scatter`.
///
/// # Safety
///
/// `world` debe ser un handle válido; `rules_json` un buffer de solo lectura de
/// `rules_len` bytes; `out` un `WgScatterPlacements` escribible.
pub unsafe extern "C" fn wg_scatter(
    world: *mut c_void,
    rules_json: *const u8,
    rules_len: usize,
    out: *mut WgScatterPlacements,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let world = unsafe { world.cast::<WgWorld>().as_mut() }.ok_or(Status::NullArgument)?;
        let out = unsafe { out.as_mut() }.ok_or(Status::NullArgument)?;
        *out = WgScatterPlacements::empty();

        if rules_json.is_null() || rules_len == 0 || rules_len > MAX_CONFIG_BYTES {
            return Err(Status::NullArgument);
        }
        // # Seguridad: buffer de solo lectura de `rules_len` bytes.
        let json = unsafe { std::slice::from_raw_parts(rules_json, rules_len) };
        let json = std::str::from_utf8(json).map_err(|_| Status::InvalidConfig)?;
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|_| Status::InvalidConfig)?;
        // El `blueprintId` es obligatorio para sembrar la secuencia del scatter.
        let blueprint_id = value
            .get("blueprintId")
            .and_then(|v| v.as_str())
            .ok_or(Status::InvalidConfig)?
            .to_string();
        let mut rules: ScatterRules =
            serde_json::from_value(value).map_err(|_| Status::InvalidConfig)?;
        rules.max_instances = rules.max_instances.min(MAX_SCATTER_INSTANCES);

        let mut placements = scatter(
            &world.field,
            &world.config,
            &rules,
            blueprint_hash(&blueprint_id),
            world.fills_water.then(|| world.water()),
        );
        if is_tree_blueprint(&blueprint_id) {
            let hash = blueprint_hash(&blueprint_id);
            thin_summit_trees(&world.field, &world.config, hash, &mut placements);
        }
        let placement_values: Vec<super::abi::WgPlacement> = placements
            .iter()
            .map(|p| super::abi::WgPlacement {
                position: p.position,
                yaw: p.yaw,
                scale: p.scale,
            })
            .collect();
        *out = buffers::scatter_into_raw(placement_values);
        Ok(())
    }));

    match result {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(status)) => {
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("{status:?}"));
            }
            status as i32
        }
        Err(panic) => {
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("panic en wg_scatter: {}", panic_message(&panic)));
            }
            Status::InternalPanic as i32
        }
    }
}

/// Límite duro de instancias por llamada de scatter (protección de memoria).
const MAX_SCATTER_INSTANCES: u32 = 200_000;

/// Libera la lista de colocaciones entregada por `wg_scatter`.
///
/// # Safety
///
/// Debe provenir de esta misma DLL (allocator único), liberada una única vez.
pub unsafe extern "C" fn wg_free_scatter(placements: *const WgScatterPlacements) {
    // # Seguridad: puntero a struct del contrato entregado por wg_scatter.
    let placements = unsafe { placements.as_ref() };
    if let Some(placements) = placements {
        unsafe { buffers::free_scatter_placements(placements) };
    }
}

static GLOBAL_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_global_error(message: String) {
    if let Ok(mut slot) = GLOBAL_ERROR.lock() {
        *slot = message;
    }
}

/// Verifica que el chunk esté dentro de los límites del mundo configurado (X, Z
/// contra los límites de dimensiones; Y contra la altura máxima en chunks).
fn cached_active_y(world: &WgWorld, cx: i32, cz: i32) -> Vec<i32> {
    let mut cache = world
        .column_cache
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    if let Some(active) = cache.get(&(cx, cz)) {
        return active.clone();
    }
    let active = active_y_chunks(&world.field, &world.config, cx, cz);
    cache.insert((cx, cz), active.clone());
    active
}

fn chunk_in_range(config: &WorldGenConfig, cx: i32, cz: i32) -> bool {
    let (chunks_x, chunks_z) = config.chunk_count_xz(CHUNK_SIZE);
    cx >= 0 && cz >= 0 && (cx as u32) < chunks_x && (cz as u32) < chunks_z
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

static WORLDGEN_API: WorldgenApiV1 = WorldgenApiV1 {
    abi_version: ABI_VERSION,
    world_create: wg_world_create,
    world_free: wg_world_free,
    chunk_status: wg_chunk_status,
    mesh_chunk: wg_mesh_chunk,
    last_error: wg_last_error,
    free_mesh_buffers: wg_free_mesh_buffers,
    chunk_textures: wg_chunk_textures,
    free_chunk_textures: wg_free_chunk_textures,
    scatter: wg_scatter,
    free_scatter: wg_free_scatter,
};

/// Columns of the lakes and rivers of a world, already filled to a level that
/// does not spill. Release them with `wg_free_water`.
///
/// # Safety
///
/// `world` must be a live handle of `wg_world_create` and `out` writable.
pub unsafe extern "C" fn wg_water(world: *mut c_void, out: *mut WgWater) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // # Safety: opaque handle of this library and struct of the contract.
        let world = unsafe { world.cast::<WgWorld>().as_ref() }.ok_or(Status::NullArgument)?;
        let out = unsafe { out.as_mut() }.ok_or(Status::NullArgument)?;
        *out = WgWater::empty();
        *out = buffers::water_into_raw(world.water().clone());
        Ok::<(), Status>(())
    }));
    match result {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(status)) => status as i32,
        Err(panic) => {
            // # Safety: opaque handle of this library.
            if let Some(world) = unsafe { world.cast::<WgWorld>().as_ref() } {
                world.set_error(format!("panic in wg_water: {}", panic_message(&panic)));
            }
            Status::InternalPanic as i32
        }
    }
}

/// Releases the columns returned by `wg_water`.
///
/// # Safety
///
/// `water` must come from this library and be released only once.
pub unsafe extern "C" fn wg_free_water(water: *const WgWater) {
    // # Safety: struct of the contract delivered by `wg_water`.
    if let Some(water) = unsafe { water.as_ref() } {
        unsafe { buffers::free_water(water) };
    }
}

static WATER_API: WorldgenWaterApiV1 = WorldgenWaterApiV1 {
    abi_version: rai_plugin_api::WORLDGEN_WATER_ABI_VERSION,
    water: wg_water,
    free_water: wg_free_water,
};

/// Generic plugin entrypoint used by `rai-plugin-host`.
///
/// # Safety
///
/// `out` must point to writable memory for one `PluginDescriptorV1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rai_plugin_entry_v1(out: *mut PluginDescriptorV1) -> i32 {
    if out.is_null() {
        return PluginStatus::NullArgument as i32;
    }
    let descriptor = PluginDescriptorV1 {
        api_version: PLUGIN_API_VERSION,
        capabilities: PLUGIN_CAPABILITY_WORLDGEN | PLUGIN_CAPABILITY_WORLDGEN_WATER,
        id: PluginStr::from_bytes(b"world-gen"),
        name: PluginStr::from_bytes(b"World Generator"),
        version: PluginStr::from_bytes(b"0.0.1"),
        worldgen: &WORLDGEN_API,
        texture_upscale: std::ptr::null(),
        ui_modal: std::ptr::null(),
        worldgen_water: &WATER_API,
    };
    // # Safety: caller guarantees writable memory for one descriptor.
    unsafe { out.write(descriptor) };
    PluginStatus::Ok as i32
}
