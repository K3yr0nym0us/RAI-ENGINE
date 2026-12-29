//! Estado de generación de terreno en el `State` del engine.
//!
//! El plugin produce la geometría (crate `rai-worldgen` compilado a DLL); este
//! módulo solo la consume: mallas → GPU, entidades ECS y eventos de progreso,
//! con presupuesto por frame (mismo patrón que la precarga de modelos).

use super::scatter_queue::{ScatterRequest, ScatterStats};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use rai_engine_core::terraform::TerraformSegment;

use super::loader::WorldgenLibrary;
use super::worker::{PendingCpuChunk, WorldgenJob, WorldgenWorkerMsg};

/// Subidas de chunk a GPU garantizadas por frame. El scan/mesh CPU va en el
/// hilo `rai-worldgen`; este tope solo cubre `Mesh::upload` + ECS.
pub const CHUNKS_PER_FRAME: usize = 2;
/// Tope de subidas por frame cuando [`CHUNK_UPLOAD_BUDGET`] alcanza para más.
pub const MAX_CHUNKS_PER_FRAME: usize = 16;
/// Tiempo del frame dedicado a subir chunks por encima del mínimo.
pub const CHUNK_UPLOAD_BUDGET: Duration = Duration::from_millis(6);
/// Instancias de scatter garantizadas por frame. Colocar todas en un comando
/// congelaba el editor al terminar la generación.
pub const PLACEMENTS_PER_FRAME: usize = 8;
/// Tope de instancias por frame cuando [`PLACEMENT_BUDGET`] alcanza para más.
pub const MAX_PLACEMENTS_PER_FRAME: usize = 64;
/// Tiempo del frame dedicado a colocar instancias por encima del mínimo.
pub const PLACEMENT_BUDGET: Duration = Duration::from_millis(3);

/// ¿Cabe otro elemento en este frame? Siempre hasta `min`; después, hasta
/// `max` mientras no se agote `budget`.
#[must_use]
pub fn frame_budget_allows(
    done: usize,
    min: usize,
    max: usize,
    elapsed: Duration,
    budget: Duration,
) -> bool {
    done < min || (done < max && elapsed < budget)
}
/// Columnas XZ entre eventos de progreso de scan (el worker no recorta el
/// hilo de render; el UI sigue recibiendo `completed/total`).
pub const SCAN_COLUMNS_PER_FRAME: usize = 512;

/// Resolución del splat que entrega el plugin (su `SPLAT_DIM` en LOD 0). NO es
/// el lado del tile en el atlas: ese lo fija el lado de la capa GPU
/// (`splat_tile_px`), porque el atlas vive dentro del array estándar.
pub const SPLAT_SOURCE_TILE_PX: u32 = 64;
/// Tiles por eje de una página del atlas. Es la constante del contrato con
/// `forward.frag` (`SPLAT_ATLAS_TILES`): la capa se parte en 16×16 tiles y el
/// **lado del tile** absorbe el cambio de tier (`side / 16`). Mantener la
/// rejilla fija deja el atlas invariante en UV, así que `resize_side` lo
/// reescala con el resto de capas sin remapear tiles ni índices.
pub const SPLAT_ATLAS_TILES: u32 = 16;
/// Tiles (columnas) por página: una página es una capa del array.
pub const SPLAT_ATLAS_TILES_PER_PAGE: u32 = SPLAT_ATLAS_TILES * SPLAT_ATLAS_TILES;

/// Lado en píxeles de un tile de splat dentro de una capa de lado `array_side`.
/// En 1024 son los 64 px nativos del plugin; en 512 (tier Low) la capa entera
/// mide la mitad y el tile la sigue (32 px) para que 16×16 siga cubriéndola.
pub fn splat_tile_px(array_side: u32) -> u32 {
    (array_side / SPLAT_ATLAS_TILES).max(1)
}

/// Páginas del atlas de splats (una capa GPU = [`SPLAT_ATLAS_TILES_PER_PAGE`]
/// columnas). El lado de la capa lo pone el array estándar (tier).
#[derive(Debug, Default)]
pub struct SplatAtlas {
    /// Índices en `tex_layers` de cada página.
    pub pages: Vec<usize>,
    /// Siguiente tile global (página * 256 + local). Al regenerar se vuelve a 0
    /// y se pisan tiles en orden; no se reutiliza el tile de una columna viva.
    pub next_tile: u32,
}

impl SplatAtlas {
    /// Olvida las páginas (el array GPU se resetea aparte).
    pub fn reset(&mut self) {
        self.pages.clear();
        self.next_tile = 0;
    }
}

/// Handle opaco del mundo en la DLL.
///
/// `unsafe impl Send` justified: the handle is used on the engine thread or,
/// while Generating, on the `rai-worldgen` worker. Never both at once: a new
/// job invalidates the previous one and the engine waits for its terminal
/// message (`Cancelled`/`Finished`/`Failed`) before `world_free` / scatter.
/// `wg_world_create` runs on the worker. The `Library` lives in
/// [`WorldgenState`] and must outlive every handle it created.
pub struct WgWorldHandle(pub *mut std::ffi::c_void);
// # Seguridad: el contrato del plugin no permite usos concurrentes del handle.
unsafe impl Send for WgWorldHandle {}

/// Clave de chunk (debe coincidir con `rai_worldgen::chunks::ChunkKey`).
pub type ChunkKey = (i32, i32, i32);

/// Chunk de terreno ya subido a GPU y presente en la escena.
pub struct WorldgenChunk {
    /// Entidad ECS del chunk (`MeshComponent`).
    pub entity_id: crate::engine3d::ecs::EntityId,
    /// Índice en `State::meshes`. `None` si el chunk no subió geometría.
    pub mesh_idx: Option<usize>,
}

/// Chunk pendiente de generar/meshear/subir.
#[derive(Debug, Clone, Copy)]
pub struct PendingChunk {
    /// Clave del chunk.
    pub key: ChunkKey,
}

/// Pose pendiente de spawn tras `wg_scatter` (presupuesto por frame).
#[derive(Debug, Clone)]
pub struct PendingScatterPose {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub index: usize,
}

/// Trabajo de scatter: un blueprint, N instancias en cola.
#[derive(Debug, Clone)]
pub struct PendingScatterJob {
    pub blueprint_id: String,
    pub model_path: String,
    pub display: String,
    pub category: Option<String>,
    pub physics_enabled: bool,
    pub physics_type: String,
    /// Ground blend height of every instance, 0 for none.
    pub ground_blend: f32,
    pub remaining: VecDeque<PendingScatterPose>,
    pub placed: u32,
}

/// Colocación registrada por el scatter (para persistencia F8).
#[derive(Debug, Clone)]
pub struct WorldgenPlacement {
    /// Blueprint colocado.
    pub blueprint_id: String,
    /// Posición (metros).
    pub position: [f32; 3],
    /// Rotación (quat x,y,z,w).
    pub rotation: [f32; 4],
    /// Escala.
    pub scale: [f32; 3],
    /// Entidad ECS de esta instancia. `0` si se restauró sin spawn.
    /// No se persiste: el manifiesto guarda posición, rotación y escala.
    pub entity_id: crate::engine3d::ecs::EntityId,
    /// The entity still has to be rested on the terrain mesh.
    pub snap: bool,
    /// Loaded from the manifest and not yet linked to an entity.
    pub restore: Option<Box<RestoreSpawn>>,
}

/// What is needed to spawn a saved placement that has no saved entity.
#[derive(Debug, Clone)]
pub struct RestoreSpawn {
    pub model_path: String,
    pub name: String,
    pub category: Option<String>,
    pub physics_enabled: bool,
    pub physics_type: String,
}

/// Barrido de columnas XZ repartido en varios frames antes de meshear.
pub struct ScanCursor {
    /// Próxima columna X.
    pub cx: i32,
    /// Próxima columna Z.
    pub cz: i32,
    /// Primera columna X del barrido (inclusive).
    pub cx_min: i32,
    /// Columna X final del barrido (exclusiva).
    pub cx_max: i32,
    /// Primera columna Z del barrido (inclusive).
    pub cz_min: i32,
    /// Columna Z final del barrido (exclusiva).
    pub cz_max: i32,
    /// Capa Y mínima inclusive (puede ser negativa: cuevas bajo el piso).
    pub min_y: i32,
    /// Capa Y máxima inclusive.
    pub max_y: i32,
    /// Tamaño de chunk en metros.
    pub cell: f32,
    /// Cámara en el momento de `world_gen_start` (orden).
    pub camera: [f32; 3],
    /// Chunks con contenido hallados hasta ahora.
    pub collected: Vec<PendingChunk>,
    /// Columnas XZ explícitas (recorte o crecimiento); `None` = barrido
    /// rectangular `cx_min..cx_max × cz_min..cz_max`.
    pub columns: Option<Vec<(i32, i32)>>,
    /// Siguiente columna de `columns` a barrer.
    pub column_index: usize,
}

/// Rectángulo que cubre el mundo en la DLL. Puede ser mayor que los límites
/// visibles (`WorldBounds3D`) para crecer sin regenerar todo el terreno.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GenerationArea {
    /// Esquina mínima X en coordenadas de mundo.
    pub min_x: f32,
    /// Esquina mínima Z en coordenadas de mundo.
    pub min_z: f32,
    /// Ancho generado (m).
    pub width: f32,
    /// Largo generado (m).
    pub depth: f32,
}

impl GenerationArea {
    pub fn max_x(&self) -> f32 {
        self.min_x + self.width
    }

    pub fn max_z(&self) -> f32 {
        self.min_z + self.depth
    }

    /// `true` si los límites visibles caben dentro del área generada.
    pub fn contains(&self, bounds: &crate::engine3d::config_3d::WorldBounds3D) -> bool {
        const EPS: f32 = 0.01;
        bounds.min_x() >= self.min_x - EPS
            && bounds.max_x() <= self.max_x() + EPS
            && bounds.min_z() >= self.min_z - EPS
            && bounds.max_z() <= self.max_z() + EPS
    }
}

/// Rango inclusivo de columnas de chunk que se solapan con un rectángulo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkColumns {
    pub cx_min: i32,
    pub cx_max: i32,
    pub cz_min: i32,
    pub cz_max: i32,
}

impl ChunkColumns {
    pub fn contains(self, cx: i32, cz: i32) -> bool {
        cx >= self.cx_min && cx <= self.cx_max && cz >= self.cz_min && cz <= self.cz_max
    }
}

/// Estados de alto nivel del plugin visibles por el editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldgenStatus {
    /// Sin ruta de DLL configurada.
    MissingLibrary,
    /// Error de carga/ABI (ver `last_error`).
    LibraryError,
    /// DLL cargada, esperando config.
    Idle,
    /// Config aplicada; listo para generar.
    Ready,
    /// Generando (quedan chunks en la cola).
    Generating,
    /// Generación completa.
    Complete,
}

impl WorldgenStatus {
    /// Nombre para los eventos IPC (`world_gen_status`).
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MissingLibrary => "missing_library",
            Self::LibraryError => "library_error",
            Self::Idle => "idle",
            Self::Ready => "ready",
            Self::Generating => "generating",
            Self::Complete => "complete",
        }
    }
}

/// Resultado del hilo `rai-terrain-prep`: token de la preparación y las 7
/// capas de terreno ya reducidas al lado del array, cada una con su cadena
/// de mips completa (mip 0 → 1×1), o el motivo del fallo.
pub(crate) type TerrainPrepResult = (
    u64,
    Result<Vec<super::terrain_prep::TerrainLayerChains>, String>,
);

/// Estado completo del generador dentro del `State` del engine.
pub struct WorldgenState {
    /// Ruta de la DLL configurada por el editor (plugin instalado).
    pub library_path: Option<String>,
    /// Último error legible (carga de DLL, ABI o generación).
    pub last_error: Option<String>,
    /// Biblioteca cargada (diferida hasta `world_gen_set_library_path`).
    pub library: Option<WorldgenLibrary>,
    /// Handle del mundo en la DLL (creado con la config aplicada).
    pub world: Option<WgWorldHandle>,
    /// Handles that must be freed only once the worker is quiescent (stale
    /// `WorldCreated` messages or a replaced handle). Freed after the worker
    /// sends its terminal message or is joined in `Drop`.
    pub retired_worlds: Vec<WgWorldHandle>,
    /// Config JSON camelCase (se aplica cuando la biblioteca esté disponible).
    pub config_json: Option<String>,
    /// Estado de alto nivel.
    pub status: WorldgenStatus,
    /// Cola de chunks pendientes. Tras el barrido queda invertida para que
    /// `pop` saque primero la capa alta y la más cercana a la cámara.
    pub pending: Vec<PendingChunk>,
    /// Barrido de columnas en curso. `None` cuando ya se puede meshear.
    pub scan: Option<ScanCursor>,
    /// Generación de albedo: al cambiar la config se incrementa para reescribir
    /// las capas ya reservadas en vez de empaquetar otras nuevas.
    pub column_epoch: u64,
    /// Total de chunks planificados (para progreso).
    pub total_chunks: u32,
    /// Chunks completados.
    pub completed_chunks: u32,
    /// Chunks activos en escena.
    pub spawned: HashMap<ChunkKey, WorldgenChunk>,
    /// Splat de la columna XZ: `(tex_idx del atlas, tile primario, tile bosque, epoch)`.
    pub columns: HashMap<(i32, i32), (usize, u32, u32, u64)>,
    /// Dominant biome per generated column (index into
    /// `rai_plugin_api::worldgen::BIOME_NAMES`), for footsteps.
    pub biome_columns: HashMap<(i32, i32), u8>,
    /// Snow and mud of each generated column, for footsteps.
    pub surface_columns: HashMap<(i32, i32), super::surface::SurfaceColumn>,
    /// Own photos of the snow and mud layers.
    pub surface_textures: super::surface::SurfaceTextures,
    /// Snow and mud layers being decoded after their photo changed.
    pub(crate) surface_prep_rx: Option<Receiver<super::terrain_prep::PreparedTerrainTierLayer>>,
    /// Atlas de splats: varias columnas por capa (16×16 tiles de `side / 16`).
    pub splat_atlas: SplatAtlas,
    /// Tiles de splat por entidad de chunk (primario, bosque) para el instance buffer.
    pub entity_splat_tile: HashMap<crate::engine3d::ecs::EntityId, (u32, u32)>,
    /// Capa GPU de la hierba de terreno. Las seis siguientes, en orden, son
    /// Dirt, Clay, Sand, Stone, Snow y Mud.
    pub material_base: Option<u32>,
    /// Primera de las ocho capas de normales del terreno, si se han reservado.
    pub normal_base: Option<u32>,
    /// Canal del hilo `rai-terrain-prep`: capas de terreno ya decodificadas
    /// y reducidas al lado del array, listas para subir a GPU. `Some`
    /// mientras la preparación sigue en curso.
    pub(crate) terrain_prep_rx: Option<Receiver<TerrainPrepResult>>,
    /// Token de la preparación vigente; al cambiar la ruta de la DLL se
    /// incrementa y el resultado en vuelo se descarta.
    pub terrain_prep_token: u64,
    /// Hierba, piedrecitas y ramas alrededor de la cámara.
    pub(crate) ground_cover: super::ground_cover::GroundCover,
    /// Ground under the models that blend into the terrain.
    pub ground_contacts: super::ground_blend::GroundContacts,
    /// Blend values of the loaded project.
    pub(crate) blend_settings: super::ground_blend::BlendSettings,
    /// Side of a chunk column in metres, 0 before the first generation.
    pub chunk_cell: f32,
    /// Capa de textura de fallback (checker) mientras no haya texturas.
    pub fallback_tex_idx: Option<usize>,
    /// Lake and river columns of the generation in progress and their size.
    pub water: Option<(Vec<rai_plugin_api::WgWaterColumn>, f32)>,
    pub water_done: bool,
    /// A world asked for by the user is being generated: the player and the
    /// cameras leave its water when it completes.
    pub leave_water: bool,
    /// Colocaciones de blueprints registradas por el scatter (persistencia F8).
    pub placements: Vec<WorldgenPlacement>,
    /// Some placement may still have to be linked to its entity.
    pub restore_pending: bool,
    /// Some placement may still have to be snapped to the terrain.
    pub snap_pending: bool,
    /// Instancias de scatter pendientes de spawn (presupuesto por frame).
    pub scatter_jobs: VecDeque<PendingScatterJob>,
    /// Scatter commands waiting for their model to be in the GPU cache.
    pub scatter_requests: VecDeque<ScatterRequest>,
    pub scatter_stats: ScatterStats,
    /// Reglas de scatter aplicadas por blueprint (persistencia F8).
    pub scatter_rules: Vec<(String, String)>,
    /// Traslación de la geometría de la DLL: esquina mínima del área generada.
    /// Se fija en `world_gen_start` y no cambia al mover las caras.
    pub scene_offset: glam::Vec3,
    /// Rectángulo de la DLL (mundo + margen de crecimiento).
    pub generation: Option<GenerationArea>,
    /// Ya se generó terreno al menos una vez (activa el seguimiento automático
    /// de los límites del mundo).
    pub generated: bool,
    /// Si es true, al completar la cola se quita el suelo checker.
    pub replace_ground: bool,
    /// Generación viva: el worker aborta si no coincide con el job.
    pub live_generation: Arc<AtomicU64>,
    /// Último id de job enviado al worker.
    pub generation_id: u64,
    /// Job cuyo Finished/Failed/Cancelled aún no llegó.
    pub inflight: Option<u64>,
    /// Mallas CPU listas para subir a GPU este / próximos frames.
    pub gpu_queue: VecDeque<PendingCpuChunk>,
    pub job_tx: Option<Sender<WorldgenJob>>,
    pub result_rx: Option<Receiver<WorldgenWorkerMsg>>,
    pub worker: Option<JoinHandle<()>>,
    /// Y mundial mínima de las mallas subidas (para ensanchar el piso).
    pub lowest_mesh_y: f32,
    /// Y mundial máxima de las mallas subidas (picos de montaña).
    pub highest_mesh_y: f32,
    /// Terraforming strokes (each a list of per-frame segments), persisted
    /// in `worldGen3d.terraformEdits` and replayed on every chunk upload.
    pub terrain_edits: Vec<Vec<TerraformSegment>>,
    /// Stroke currently being sculpted (mouse held), if any.
    pub terraform_stroke: Option<crate::engine3d::config_3d::terraform::TerraformStrokeInProgress>,
}

impl WorldgenState {
    /// Scatter rules that still follow blueprint edits: applied and queued.
    pub(super) fn rules_mut(&mut self) -> impl Iterator<Item = (&str, &mut String)> {
        self.scatter_rules
            .iter_mut()
            .map(|(id, rules)| (id.as_str(), rules))
            .chain(
                self.scatter_requests
                    .iter_mut()
                    .map(|request| (request.blueprint_id.as_str(), &mut request.rules_json)),
            )
    }
}

impl Default for WorldgenState {
    fn default() -> Self {
        Self {
            library_path: None,
            last_error: None,
            library: None,
            world: None,
            retired_worlds: Vec::new(),
            config_json: None,
            status: WorldgenStatus::MissingLibrary,
            pending: Vec::new(),
            scan: None,
            column_epoch: 0,
            total_chunks: 0,
            completed_chunks: 0,
            spawned: HashMap::new(),
            columns: HashMap::new(),
            biome_columns: HashMap::new(),
            surface_columns: HashMap::new(),
            surface_textures: Default::default(),
            surface_prep_rx: None,
            splat_atlas: SplatAtlas::default(),
            entity_splat_tile: HashMap::new(),
            material_base: None,
            normal_base: None,
            terrain_prep_rx: None,
            terrain_prep_token: 0,
            ground_cover: Default::default(),
            ground_contacts: Default::default(),
            blend_settings: Default::default(),
            chunk_cell: 0.0,
            fallback_tex_idx: None,
            water: None,
            water_done: false,
            leave_water: false,
            placements: Vec::new(),
            restore_pending: false,
            snap_pending: false,
            scatter_jobs: VecDeque::new(),
            scatter_requests: VecDeque::new(),
            scatter_stats: ScatterStats::default(),
            scatter_rules: Vec::new(),
            scene_offset: glam::Vec3::ZERO,
            generation: None,
            generated: false,
            replace_ground: false,
            live_generation: Arc::new(AtomicU64::new(0)),
            generation_id: 0,
            inflight: None,
            gpu_queue: VecDeque::new(),
            job_tx: None,
            result_rx: None,
            worker: None,
            lowest_mesh_y: f32::MAX,
            highest_mesh_y: f32::MIN,
            terrain_edits: Vec::new(),
            terraform_stroke: None,
        }
    }
}

impl Drop for WorldgenState {
    fn drop(&mut self) {
        // Invalidate the live job and queue shutdown. Drain the result channel
        // until the worker disconnects (it exits after finishing the current
        // job and consuming `Shutdown`), collecting any handle the worker
        // created via `WorldCreated` so it is freed after the join.
        self.generation_id = self.generation_id.wrapping_add(1);
        self.live_generation
            .store(self.generation_id, std::sync::atomic::Ordering::Release);
        if let Some(tx) = self.job_tx.take() {
            let _ = tx.send(WorldgenJob::Shutdown);
        }
        let mut retired = std::mem::take(&mut self.retired_worlds);
        if let Some(rx) = self.result_rx.take() {
            while let Ok(msg) = rx.recv() {
                if let WorldgenWorkerMsg::WorldCreated { handle, .. } = msg {
                    let ptr = handle as *mut std::ffi::c_void;
                    if !ptr.is_null() {
                        retired.push(WgWorldHandle(ptr));
                    }
                }
            }
        }
        // If the plugin is truly stuck inside an FFI call forever, this join
        // waits forever on purpose: freeing the handle or dropping the DLL
        // while the worker is inside it would be a use-after-free.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // The `library` field is destroyed after this body. Free every retired
        // handle and the active handle now that the worker can no longer call
        // into the DLL, before the library itself is unloaded.
        if let Some(library) = self.library.as_ref() {
            for handle in retired {
                if !handle.0.is_null() {
                    // # Seguridad: handle creado por esta biblioteca, una sola vez y con el worker ya unido.
                    unsafe { (library.world_free)(handle.0) };
                }
            }
            if let Some(handle) = self.world.take()
                && !handle.0.is_null()
            {
                // # Seguridad: handle activo creado por esta biblioteca; el worker ya terminó.
                unsafe { (library.world_free)(handle.0) };
            }
        }
    }
}
