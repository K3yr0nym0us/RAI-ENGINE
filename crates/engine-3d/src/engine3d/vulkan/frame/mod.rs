//! Frame 3D: raster (sombras, forward, probes, TAA, SSR, denoise), reflejos RT o BVH, gizmo y HUD.
//! El `unsafe` de este archivo es FFI de Vulkan (pipelines, descriptores y barreras).

use std::collections::HashMap;

use ash::vk;
use gpu_allocator::MemoryLocation;

use crate::engine3d::bvh::RtMaterialGpu;
use crate::engine3d::config_3d::shadow_cascades::MAX_SHADOW_CASCADES;
use crate::engine3d::config_3d::world_bounds::SkyUniform;
use crate::engine3d::engine::types::{SCENE_UBO_BYTES, SceneUniforms};

use super::accel::{self, Accel, BlasInput, TlasInstance, TlasSlot};
use super::error::{VulkanError, vk_error};
use super::select::align_up;
use crate::engine3d::vulkan::gpu::{FrameTarget, GpuBuffer, GpuImage, SharedGpu};
pub(super) use crate::engine3d::vulkan::gpu::{
    GraphicsPipelineDesc, alloc_set, alpha_blend_attachment, binding, compare_sampler,
    create_graphics_pipeline, material_sampler, nearest_sampler, pipeline_layout,
    pipeline_layout_stages, sampler, set_layout, shader, write_acceleration, write_combined,
    write_storage, write_storage_image, write_uniform,
};

const FRAMES: usize = 2;
/// A cached BLAS is kept alive for this many RT frames after its last TLAS use before
/// being evicted. 120 frames (~2 s at 60 Hz) avoids thrashing when off-screen meshes are
/// culled while still releasing storage of removed/reused meshes and swept scenes.
const BLAS_CACHE_MAX_AGE_FRAMES: u32 = 120;
/// Máximo de pasadas extra de denoise (tier Ultra = 4 pasadas en total → 3 extra).
const MAX_EXTRA_DENOISE_PASSES: usize = 3;
/// Push vec4 compartido por composite, denoise y TAA.
const REFLECTION_PUSH_BYTES: u32 = 16;
/// Push de SSR: cuatro vec4 con marcha, grosor, cámara y resolución.
const SSR_PUSH_BYTES: u32 = 64;
/// Push del pase final (present): cuatro vec4 de filtros de cámara.
const PRESENT_PUSH_BYTES: u32 = 64;
const COLOR: vk::Format = vk::Format::R8G8B8A8_UNORM;
const WORLD: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
const VELOCITY: vk::Format = vk::Format::R16G16_SFLOAT;
const DEPTH: vk::Format = vk::Format::D32_SFLOAT;

/// Atajos de layout para las imágenes de profundidad compartidas.
const DEPTH_ATTACHMENT: vk::ImageLayout = vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
const DEPTH_READ_ONLY: vk::ImageLayout = vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL;

/// Suelo del shadow map: un mapa de 1 px no es muestreable y `ShadowTier::Off` reporta 1.
const SHADOW_MAP_MIN: u32 = 512;
/// Capas del array de sombras: siempre se asignan todas, el tier solo decide cuántas se dibujan.
const SHADOW_LAYERS: u32 = MAX_SHADOW_CASCADES as u32;
const MRT: [vk::Format; 5] = [COLOR, COLOR, COLOR, WORLD, VELOCITY];

/// Override de cascadas `RAI_SHADOW_CASCADES=1..4` (leído una vez, coste cero si no está).
fn shadow_cascade_override() -> Option<usize> {
    use std::sync::OnceLock;
    static OVERRIDE: OnceLock<Option<usize>> = OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        std::env::var("RAI_SHADOW_CASCADES")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
    })
}

/// Sonda de capas del shadow map: `RAI_SHADOW_DEBUG=1`. Sin la variable no se crea el buffer
/// ni se emite copia alguna. Leído una vez.
fn shadow_debug_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("RAI_SHADOW_DEBUG")
            .map(|value| value.trim() == "1" || value.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    })
}

/// Extent del G-buffer para SSAA: `viewport × escala`, recortado de forma uniforme para que
/// ninguna dimensión supere el límite de imagen del adaptador (así se conserva el aspecto).
fn supersampled_extent(extent: vk::Extent2D, scale: f32, max_dimension: u32) -> vk::Extent2D {
    let limit = max_dimension.max(1) as f32;
    let scale = (scale.max(1.0))
        .min(limit / extent.width.max(1) as f32)
        .min(limit / extent.height.max(1) as f32)
        .max(1.0);
    vk::Extent2D {
        width: (extent.width as f32 * scale).round().max(1.0) as u32,
        height: (extent.height as f32 * scale).round().max(1.0) as u32,
    }
}

/// A BLAS cache entry is stale once it has gone `max_age` full RT frames without being
/// referenced. Wrapping subtraction keeps the clock valid across u32 wrap-around.
fn blas_cache_entry_stale(last_seen: u32, current: u32, max_age: u32) -> bool {
    current.wrapping_sub(last_seen) > max_age
}

fn spv(name: &str) -> &'static [u8] {
    match name {
        "primary.rgen" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rgen.spv")),
        "reflect.rgen" => include_bytes!(concat!(env!("OUT_DIR"), "/reflect.rgen.spv")),
        "primary.rmiss" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rmiss.spv")),
        "primary.rchit" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rchit.spv")),
        "bvh" => include_bytes!(concat!(env!("OUT_DIR"), "/bvh.comp.spv")),
        "forward.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/forward.vert.spv")),
        "forward.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/forward.frag.spv")),
        "shadow.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/shadow.vert.spv")),
        "skinned.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/skinned.vert.spv")),
        "shadow_skinned.vert" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/shadow_skinned.vert.spv"))
        }
        "gizmo.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/gizmo.vert.spv")),
        "gizmo.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/gizmo.frag.spv")),
        "hud.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/hud_inst.vert.spv")),
        "hud.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/hud_inst.frag.spv")),
        "full.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/fullscreen.vert.spv")),
        "taa.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/taa.frag.spv")),
        "ssr.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/ssr.frag.spv")),
        "temporal.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/temporal.frag.spv")),
        "denoise.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/denoise.frag.spv")),
        "composite.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/composite.frag.spv")),
        "present.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/present.frag.spv")),
        "depth_only.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/depth_only.frag.spv")),
        "sky.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/sky.frag.spv")),
        "sky_bg.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/sky_bg.frag.spv")),
        // Partículas GPU-driven.
        "particle_spawn_sim" => include_bytes!(concat!(env!("OUT_DIR"), "/spawn_sim.comp.spv")),
        "particle_build_indirect" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/build_indirect.comp.spv"))
        }
        "particle_render.vert" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_render.vert.spv"))
        }
        "particle_render.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_render.frag.spv"))
        }
        // WBOIT (F3): acumulación + resolve.
        "particle_wboit.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_wboit.frag.spv"))
        }
        "particle_wboit_resolve.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_wboit_resolve.frag.spv"))
        }
        // Sombras volumétricas.
        "volume_splat" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_splat.comp.spv")),
        "volume_density" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_density.comp.spv")),
        "volume_light" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_light.comp.spv")),
        _ => &[],
    }
}

pub struct MeshBatch<'a> {
    pub vertex: &'a GpuBuffer,
    pub index: &'a GpuBuffer,
    pub index_count: u32,
    pub instances: &'a [u8],
    pub instance_count: u32,
    /// Array del que se lee el albedo de este lote: estándar, principal del tier
    /// o intermedio. El shader no cambia: se enlaza el set con la imagen.
    pub albedo: crate::engine3d::texture::AlbedoArray,
}

/// Lote de partículas de un emisor para este frame. `read_is_a` ya viene decidido por el
/// `sim_step` PROPIO del emisor (precisión 1 del plan); el pool GPU lo consume tal cual.
pub struct ParticleBatch {
    pub id: u64,
    /// Presupuesto del pool (capacidad); el pool GPU crece/recicla según esto.
    pub max_particles: u32,
    /// Partículas nuevas este frame (CPU: rate·dt con acarreo).
    pub spawn: u32,
    /// 1 = el pool reinicia contadores/indirecto de este emisor antes de simular
    /// (clima reemplazado con el mismo id / restauración de escena, F6).
    pub reset: u32,
    /// Emisión estimada del frame siguiente (`build_indirect.comp` la usa para el dispatch).
    pub next_spawn: u32,
    /// Delta time ya acotado (≤ 0.05 s).
    pub dt: f32,
    /// Semilla RNG del emisor (avanza por frame).
    pub seed: u32,
    /// 1 = este frame leyó A y escribió B.
    pub read_is_a: u32,
    /// 0 = blending aditivo (fuego), 1 = alpha estándar (lluvia/nieve, F2).
    pub blend_alpha: u32,
    /// 1 = acumulador WBOIT (humo/niebla/agua, F3); 0 = pase directo.
    pub wboit: u32,
    /// 1 = soft particles contra la depth del forward (F3).
    pub soft: u32,
    /// Banda (m) del desvanecimiento soft-particle (push `depth_params.z`).
    pub softness: f32,
    /// Parámetros del emisor (160 B, espejo std140 del GLSL).
    pub params: crate::engine3d::particles::EmitterParams,
}

/// Cámara para el pase de billboards: el jitter TAA de `view_proj` es el mismo que
/// rasterizó el forward, así que los billboards no parpadean respecto a la escena.
#[derive(Clone, Copy, Debug)]
pub struct ParticleCamera {
    pub view_proj: [[f32; 4]; 4],
    /// xyz = derecha de cámara en mundo, w reservado.
    pub cam_right: [f32; 4],
    /// xyz = arriba de cámara en mundo, w reservado.
    pub cam_up: [f32; 4],
    /// `[near, far]` de la cámara: linealización de la depth para soft particles (F3).
    pub near_far: [f32; 2],
}

pub struct SkinnedBatch<'a> {
    pub vertex: &'a GpuBuffer,
    pub index: &'a GpuBuffer,
    pub index_count: u32,
    /// Bytes de `SkinnedInstanceData` contiguos: una instancia por personaje
    /// cuando el lote va instanciado, o una sola en los lotes unitarios.
    pub instances: &'a [u8],
    pub instance_count: u32,
    /// Una paleta por instancia, en el mismo orden que `instances`.
    /// `prepare_uploads` deduplica por puntero, calcula la base de cada una
    /// en el SSBO de joints y la parchea en el campo `joint_base` de su
    /// instancia empaquetada (ya no viaja en push constants por draw).
    pub palettes: &'a [&'a [[[f32; 4]; 4]]],
    /// Ver `MeshBatch::albedo`.
    pub albedo: crate::engine3d::texture::AlbedoArray,
}

pub struct GizmoBatch<'a> {
    pub vertices: &'a GpuBuffer,
    pub vertex_count: u32,
    pub uniform: &'a [u8],
    /// `true` para topología `LINE_LIST` (rejillas, bounds, esqueletos).
    pub lines: bool,
}

/// Geometría para BLAS. `rebuild` reconstruye el BLAS (mallas skinned).
pub struct RtBatch<'a> {
    pub key: u64,
    pub vertex: &'a GpuBuffer,
    pub index: &'a GpuBuffer,
    pub vertex_stride: u64,
    pub vertex_count: u32,
    pub index_count: u32,
    pub transform: [f32; 12],
    pub rebuild: bool,
    /// Índice en `FrameInput::materials`. Se pasa explícito porque los lotes skinned van despues
    /// de los estáticos y el BLAS de una pieza puede caer (buffer no creado, índice corto): si se
    /// dedujera del índice de lote, un salto desalinearía todos los materiales siguientes.
    pub material_slot: usize,
}

/// Captura de una sonda: centro de la esfera y ranura de cubemap (`slot * 6` es la primera capa).
#[derive(Clone, Copy, Debug)]
pub struct ProbeCapture {
    pub origin: [f32; 3],
    pub slot: usize,
}

pub struct FrameInput<'a> {
    pub scene: &'a [u8],
    /// Esfera de cielo: degradado azul oscuro → azul cielo con brillo alineado al sol.
    pub sky: SkyUniform,
    /// Sombra solo mientras el sol está sobre el horizonte (si no, el mapa se
    /// capturaría desde debajo del suelo y se rompería).
    pub sun_above_horizon: bool,
    pub shadows: bool,
    /// Lado del shadow map (px) exigido por el tier de sombras. `FrameRenderer` reasigna el mapa
    /// cuando cambia; sin esto el tier solo movía un número en el log.
    pub shadow_map_size: u32,
    /// Número de cascadas activas (1..=MAX_SHADOW_CASCADES); cuántas capas del array se dibujan.
    pub shadow_cascades: usize,
    /// Muestras de MSAA pedidas por el tier (1 = sin multisampling). `FrameRenderer` lo recorta
    /// a lo que el adaptador admite y recrea el G-buffer multisampleado.
    pub msaa_samples: u32,
    /// Escala de SSAA pedida por el tier (1 = sin supersampling). El G-buffer se rasteriza a
    /// `viewport × escala` y se reduce al presentar; `FrameRenderer` la recorta al límite de imagen.
    pub ssaa_scale: f32,
    pub taa_enabled: bool,
    pub taa_blend: f32,
    /// Filtros de cámara del pase final (`present.frag`). Todo apagado =
    /// copia neutra del color fuente, igual que antes de los filtros.
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
    /// Cualquier sistema de reflejos activo (SSR o RT).
    pub reflections: bool,
    /// `true`: se ejecuta la cadena SSR. `false`: solo RT (o ninguno).
    pub ssr: bool,
    /// `true`: el pase de reflejos traza rayos (HW o BVH). `false`: solo SSR.
    pub raytracing: bool,
    /// Parámetros reales del tier RTX (resolución, rayos, rebotes, denoise...).
    pub rtx: crate::engine3d::config_3d::reflection_graphics::RtxPreset,
    /// Parámetros reales del tier SSR (marcha, búsqueda binaria, denoise...).
    pub ssr_preset: crate::engine3d::config_3d::reflection_graphics::SsrPreset,
    /// Sondas a capturar este frame, cada una con su ranura del cubemap array.
    pub probe_captures: &'a [ProbeCapture],
    /// Vista de debug: en vez del resultado final se presenta la imagen SSR en crudo.
    pub debug_ssr_view: bool,
    /// Vista de debug: presenta la imagen de reflejo trazado en crudo.
    pub debug_rt_view: bool,
    pub static_batches: &'a [MeshBatch<'a>],
    /// Casters opacos. Suele ser el mismo backing que `static_batches` (prefijo
    /// más extra off-camera); `prepare_uploads` no vuelve a copiar el prefijo.
    pub shadow_static_batches: &'a [MeshBatch<'a>],
    /// Casters skinned (frustum ampliado). Reutilizan bytes/paleta del forward
    /// cuando la entidad ya está en ese pase.
    pub shadow_skinned_batches: &'a [SkinnedBatch<'a>],
    /// Batches con alpha < 0.98 para el pase blend.
    pub static_transparent_batches: &'a [MeshBatch<'a>],
    pub skinned_batches: &'a [SkinnedBatch<'a>],
    pub skinned_transparent_batches: &'a [SkinnedBatch<'a>],
    pub gizmos: &'a [GizmoBatch<'a>],
    pub hud_vertex: Option<&'a GpuBuffer>,
    pub hud_index: Option<&'a GpuBuffer>,
    pub hud_index_count: u32,
    pub hud_instances: &'a [u8],
    pub hud_instance_count: u32,
    pub hud_atlas: Option<&'a GpuImage>,
    pub albedo: &'a GpuImage,
    /// Array 4K de modelos, cuando ya se creó. Se enlaza en un set propio para
    /// los lotes con `hi_res = true`; el shader sigue usando `v_tex.x` directo.
    /// Los material maps lo leen del set 4 (`maps`), no de este set: pueden estar
    /// en este array aunque el albedo de la pieza viva en el estándar.
    pub model_albedo: Option<&'a GpuImage>,
    /// Array BC5 de normales, cuando ya se creó. Solo lo leen los normal maps con
    /// capa del lado de modelos (`v_material_maps.w` negativo) en el set 4.
    pub normal_maps: Option<&'a GpuImage>,
    /// Array intermedio BC7 (2048), cuando ya se creó. Se enlaza en el set de
    /// albedo para los lotes con `albedo = Mid` y en el set 4 para los mapas.
    pub mid_model_albedo: Option<&'a GpuImage>,
    /// Array intermedio BC5 (2048) de normales.
    pub mid_normal_maps: Option<&'a GpuImage>,
    /// `true` si los material maps del frame viven en el array intermedio. El
    /// set 4 es único por frame y no puede mezclar arrays entre componentes.
    pub maps_in_mid: bool,
    pub rt: &'a [RtBatch<'a>],
    pub materials: &'a [u8],
    pub material_count: u32,
    pub bvh_nodes: &'a [u8],
    pub bvh_node_count: u32,
    pub bvh_tris: &'a [u8],
    pub bvh_tri_count: u32,
    /// Lotes de partículas GPU-driven (F1: fuego). El pool GPU crece/recicla por `id`.
    pub particles: &'a [ParticleBatch],
    /// Cámara del pase de billboards (misma `view_proj` con jitter que el forward).
    pub particle_camera: ParticleCamera,
    /// Centro del volumen de sombras volumétricas (sigue a la cámara, como la niebla).
    pub volumetric_center: [f32; 3],
    /// Dirección hacia la luz (para la marcha desde cada voxel).
    pub volumetric_light_dir: [f32; 3],
    /// Resolución/pasos/blend del volumen derivados del tier de sombras (0 = desactivado).
    pub volumetric_resolution: u32,
    pub volumetric_steps: u32,
    pub volumetric_blend: f32,
}

/// Geometry identity of a cached BLAS. `accel::record_blas`'s internal signature omits
/// `vertex_count` (its `max_vertex` bound), so a key reused for a different mesh with a
/// coincidentally equal buffer address/shape needs an explicit invalidation here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlasGeometry {
    vertex_address: u64,
    index_address: u64,
    vertex_stride: u64,
    vertex_count: u32,
    index_count: u32,
}

/// Cached BLAS plus the frame it was last referenced by the TLAS builder.
struct BlasCacheEntry {
    accel: Accel,
    geometry: BlasGeometry,
    last_seen: u32,
}

impl BlasCacheEntry {
    fn new(gpu: &SharedGpu, geometry: BlasGeometry) -> Self {
        Self {
            accel: Accel::empty(gpu),
            geometry,
            last_seen: 0,
        }
    }
}

pub struct FrameRenderer {
    gpu: SharedGpu,
    targets: Targets,
    shaders: Vec<vk::ShaderModule>,
    layouts: Vec<vk::PipelineLayout>,
    pipelines: Vec<vk::Pipeline>,
    pool: vk::DescriptorPool,
    /// Los `VkDescriptorSetLayout` del renderer. Se guardan porque hay que destruirlos: el leak que
    /// reportaba `vkDestroyDevice(): N leaked objects` al cerrar eran exactamente estos. Son 15
    /// campos pero 14 objetos (`taa` comparte layout con `full`; `sky_bg` y `ssr` son propios).
    set_layouts: SetLayouts,
    samplers: Vec<vk::Sampler>,
    sets: DescriptorSets,
    scene_ubo: [GpuBuffer; FRAMES],
    /// Seis view-proj de sonda (binding 4 del set de escena) para el pase multiview.
    probe_faces_ubo: [GpuBuffer; FRAMES],
    /// Forward/skinned con `view_mask` y `PROBE_MULTIVIEW = true` (solo con la feature).
    probe_mv_forward: Option<vk::Pipeline>,
    probe_mv_skinned: Option<vk::Pipeline>,
    gizmo_ubo: [GpuBuffer; FRAMES],
    /// UBO del pase de reflejos (resolución reducida según el tier RTX).
    rt_ubo: [GpuBuffer; FRAMES],
    /// UBO del pase de fondo (resolución completa). No puede compartir buffer con `rt_ubo`:
    /// ambos sets apuntan al mismo buffer y el último write ganaría para los dos dispatches.
    rt_ubo_bg: [GpuBuffer; FRAMES],
    bvh_ubo: [GpuBuffer; FRAMES],
    /// UBO del fondo en el fallback BVH (misma razón que `rt_ubo_bg`).
    bvh_ubo_bg: [GpuBuffer; FRAMES],
    instances: [GpuBuffer; FRAMES],
    joints: [GpuBuffer; FRAMES],
    /// Per-slot storage buffers for HW RT/BVH: the sibling in-flight frame may still be
    /// tracing its own snapshot while this slot uploads the next one.
    materials: [GpuBuffer; FRAMES],
    geos: [GpuBuffer; FRAMES],
    nodes: [GpuBuffer; FRAMES],
    tris: [GpuBuffer; FRAMES],
    /// Mantiene vivo el buffer del SBT (su `Drop` libera la memoria).
    #[allow(dead_code)]
    sbt: Option<GpuBuffer>,
    /// Imagen de albedo con la que está enlazado el descriptor set; evita reescribirlo cada frame.
    albedo_image: vk::Image,
    /// Imagen enlazada en el set 4K y en `maps` b1. Sin array de modelos vale lo mismo
    /// que `albedo_image`; el centinela no decide si hay array (eso lo dice
    /// `FrameInput::model_albedo`).
    model_albedo_image: vk::Image,
    /// Imagen enlazada en `maps` b2 (array BC5 de normales). Sin array de normales
    /// repite la del array estándar para no dejar el binding huérfano.
    normal_map_image: vk::Image,
    /// Imagen enlazada en el set intermedio de albedo y en `mid_maps` b1.
    mid_albedo_image: vk::Image,
    /// Imagen enlazada en `mid_maps` b2 (normales intermedias).
    mid_normal_image: vk::Image,
    /// Imagen del atlas HUD enlazada a `sets.hud` (se escribe una sola vez por atlas).
    hud_image: vk::Image,
    rt_pipeline: vk::Pipeline,
    bvh_pipeline: vk::Pipeline,
    rt_layout: vk::PipelineLayout,
    bvh_layout: vk::PipelineLayout,
    /// Cielo raster (`sky_bg.frag`) cuando RT está apagado: no despacha BVH vacío.
    sky_bg_pipeline: vk::Pipeline,
    sky_bg_layout: vk::PipelineLayout,
    sbt_stride: u32,
    sbt_address: u64,
    blas_cache: HashMap<u64, BlasCacheEntry>,
    /// Monotonic counter of hardware-RT rebuild_tlas calls (wrapping u32), used as the
    /// BLAS cache clock for last-seen eviction.
    rt_cache_frame: u32,
    /// Whether the last recorded frame had hardware RT enabled. Used to release TLAS/BLAS
    /// storage once on the RT on/off transition without waiting on every disabled frame.
    rt_active: bool,
    /// Un TLAS por slot en vuelo: el fence del slot ya esperó, así se puede UPDATE in-place.
    tlas: [TlasSlot; FRAMES],
    history_slot: usize,
    taa_frame: u32,
    taa_history_valid: bool,
    /// Última combinación SSR/RT (bit 0 = SSR, bit 1 = RT) para invalidar el historial TAA.
    last_reflection_mode: u8,
    /// Escala de resolución del target de reflejos RT (del tier RTX).
    rt_scale: f32,
    /// Escala de resolución del target SSR (del tier SSR).
    ssr_scale: f32,
    /// Calidad de BVH con la que se construyó la caché de BLAS.
    blas_fast_trace: bool,
    static_offsets: Vec<u64>,
    /// Offsets de los lotes que escriben el shadow map. Es un SUBCONJUNTO filtrado
    /// de `static_batches`, así que no puede usar `static_offsets` (índice distinto).
    shadow_offsets: Vec<u64>,
    static_transparent_offsets: Vec<u64>,
    skinned_offsets: Vec<u64>,
    /// Offsets de los casters skinned del shadow map. Las bases de paleta
    /// viajan por instancia (`SkinnedInstanceData::joint_base`), no por draw.
    shadow_skinned_offsets: Vec<u64>,
    skinned_transparent_offsets: Vec<u64>,
    hud_offset: u64,
    /// Layout REAL de las imágenes de profundidad. Fuente única de verdad para las barreras:
    /// si un descriptor declara un layout distinto al que tiene la imagen, el resultado es
    /// contenido indefinido (los bloques negros en el cielo) y la validación lo reporta.
    shadow_layout: vk::ImageLayout,
    depth_layout: vk::ImageLayout,
    /// Lado actual del shadow map; coincide con `targets.shadow.extent.width`.
    shadow_size: u32,
    /// Buffer mapeado de la sonda `RAI_SHADOW_DEBUG`: cuadrado central 32×32 de cada capa.
    shadow_probe: Option<GpuBuffer>,
    /// Contador de copias de la sonda (informe cada 30 frames).
    shadow_probe_tick: u32,
    /// Miniatura fuera de pantalla (una en vuelo como máximo), creada al primer uso.
    thumbnail: Option<ThumbnailPass>,
    /// Muestras activas del G-buffer forward (1 = sin MSAA). Sigue al tier elegido por el editor.
    msaa_samples: u32,
    /// Escala de SSAA activa (1 = sin supersampling). Redimensiona el G-buffer respecto al viewport
    /// y el `present` reduce esa imagen al tamaño nativo con filtrado bilineal.
    ssaa_scale: f32,
    /// Pipelines forward por `(GbufferMask, samples)`, fuera de `pipe_handles`.
    gbuffer_pipe_cache: HashMap<(GbufferMask, u32), GbufferPipeSet>,
    /// Máscara activa del G-buffer de pantalla (las sondas usan siempre `COLOR`).
    gbuffer_mask: GbufferMask,
    /// Dummy 1×1 para descriptores de ranuras apagadas (RGBA8 / RGBA16F / RG16F).
    dummy_rgba8: GpuImage,
    dummy_rgba16f: GpuImage,
    dummy_rg16f: GpuImage,
    /// `[depth_only, depth_only_skinned]` a 1×: rellenan `targets.depth` tras el pase MSAA.
    depth_pipelines: [vk::Pipeline; 2],
    /// Pool GPU del sistema de partículas (buffers, pipelines y descriptores dedicados).
    particle_pool: ParticlePool,
    /// Volúmenes de densidad/transmitancia que proyectan la sombra del humo y la niebla
    /// sobre las superficies opacas.
    volumetric: VolumetricState,
    /// Módulos del forward, guardados para poder recrear los pipelines cuando cambia el tier.
    forward_vert: vk::ShaderModule,
    forward_frag: vk::ShaderModule,
    skinned_vert: vk::ShaderModule,
    /// Triángulo full-screen + shader de fondo, para recrear el pipeline del cielo con las
    /// muestras activas.
    full_vert: vk::ShaderModule,
    sky_frag: vk::ShaderModule,
    layout_full: vk::PipelineLayout,
    /// Layout dedicado de SSR. Se appenda al registro para no desplazar índices de RT/probes.
    ssr_layout: vk::PipelineLayout,
    /// Layout dedicado del present (push de 64 B para los filtros de cámara).
    /// Se appenda al registro al final, tras SSR, sin desplazar ningún índice.
    present_layout: vk::PipelineLayout,
}

/// Los sets se indexan por slot en vuelo (`FRAMES`). Un set único reescrito cada frame era
/// inseguro: `begin_frame` solo espera el fence de SU slot, así que el frame anterior podía estar
/// aún en vuelo mientras la CPU actualizaba el mismo set, y actualizar un set ya enlazado
/// invalida todo el command buffer (VVL: "destroyed or updated without UPDATE_AFTER_BIND").
/// `empty` queda compartido porque no se reescribe después de la inicialización.
pub struct DescriptorSets {
    scene: [vk::DescriptorSet; FRAMES],
    albedo: [vk::DescriptorSet; FRAMES],
    /// Segundo juego con la MISMA layout que `albedo`, para el array 4K de modelos.
    model_albedo: [vk::DescriptorSet; FRAMES],
    /// Tercer juego con la misma layout, para el array intermedio (2048).
    mid_albedo: [vk::DescriptorSet; FRAMES],
    /// Arrays de los material maps (set 4 del forward): b0 = array estándar,
    /// b1 = array de modelos. Se enlazan los dos y el shader elige por mapa.
    maps: [vk::DescriptorSet; FRAMES],
    /// Misma layout que `maps`, con el array intermedio en b1/b2.
    mid_maps: [vk::DescriptorSet; FRAMES],
    probe: [vk::DescriptorSet; FRAMES],
    joints: [vk::DescriptorSet; FRAMES],
    empty: vk::DescriptorSet,
    gizmo: [vk::DescriptorSet; FRAMES],
    hud: [vk::DescriptorSet; FRAMES],
    /// Un set por uso (0 = fondo, 1 = reflejos) y por slot: el trazado de fondo y el de reflejos
    /// no pueden compartir set aunque vayan en el mismo frame.
    rt: [[vk::DescriptorSet; 2]; FRAMES],
    bvh: [[vk::DescriptorSet; 2]; FRAMES],
    taa: [vk::DescriptorSet; FRAMES],
    ssr: [vk::DescriptorSet; FRAMES],
    denoise: [vk::DescriptorSet; FRAMES],
    /// Un set DISTINTO por pasada extra de denoise: actualizar un set ya enlazado en el mismo
    /// command buffer invalida todo el buffer (VUID sin UPDATE_AFTER_BIND).
    denoise_extra: [[vk::DescriptorSet; MAX_EXTRA_DENOISE_PASSES]; FRAMES],
    composite: [vk::DescriptorSet; FRAMES],
    present: [vk::DescriptorSet; FRAMES],
    /// Fondo trazado para el quad del cielo del pase MSAA (misma layout que `full`).
    sky: [vk::DescriptorSet; FRAMES],
    /// UBO de cámara/cielo del triángulo `sky_bg` (un set por slot en vuelo).
    sky_bg: [vk::DescriptorSet; FRAMES],
}

#[derive(Clone, Copy)]
pub struct Pipes {
    forward: vk::Pipeline,
    forward_blend: vk::Pipeline,
    skinned: vk::Pipeline,
    skinned_blend: vk::Pipeline,
    shadow: vk::Pipeline,
    shadow_skinned: vk::Pipeline,
    gizmo: vk::Pipeline,
    gizmo_lines: vk::Pipeline,
    hud: vk::Pipeline,
    taa: vk::Pipeline,
    ssr: vk::Pipeline,
    denoise: vk::Pipeline,
    composite: vk::Pipeline,
    present: vk::Pipeline,
    /// Quad del cielo del pase MSAA. Sin MSAA no se usa; se rellena con `present` para no dejar un
    /// pipeline nulo suelto en `Pipes`.
    sky: vk::Pipeline,
}

impl Drop for FrameRenderer {
    fn drop(&mut self) {
        let device = self.gpu.device();
        unsafe {
            let _ = device.device_wait_idle();
            // The thumbnail frees its descriptor set from the pool: drop it before the pool.
            drop(self.thumbnail.take());
            let cache = std::mem::take(&mut self.gbuffer_pipe_cache);
            for pipes in cache.into_values() {
                pipes.destroy(device);
            }
            // Dummy 1×1 (RGBA8 / RGBA16F / RG16F): el GPU ya está idle. `GpuImage::drop`
            // destruye image/view/memory al caer los campos, justo después de este cuerpo.
            for pipeline in self.pipelines.drain(..) {
                device.destroy_pipeline(pipeline, None);
            }
            for layout in self.layouts.drain(..) {
                device.destroy_pipeline_layout(layout, None);
            }
            for shader in self.shaders.drain(..) {
                device.destroy_shader_module(shader, None);
            }
            for sampler in self.samplers.drain(..) {
                device.destroy_sampler(sampler, None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            // Despues del pool: los sets del pool mueren con él, y los pipeline layouts (que
            // apuntan a estos layouts) ya se destruyeron arriba.
            self.set_layouts.destroy(device);
        }
    }
}

pub mod commands;
pub mod forward;
pub mod gbuffer;
pub mod layouts;
pub mod particles;
pub mod pipelines;
pub mod present;
pub mod reflections;
pub mod rt;
pub mod shadow;
pub mod targets;
pub mod thumbnail;
pub mod volumetric;
use self::commands::*;
use self::gbuffer::{GbufferMask, GbufferPipeSet};
use self::layouts::*;
use self::particles::ParticlePool;
use self::pipelines::*;
use self::targets::*;
pub use self::thumbnail::ThumbnailOutcome;
use self::thumbnail::ThumbnailPass;
use self::volumetric::VolumetricState;

impl FrameRenderer {
    pub fn new(gpu: &SharedGpu, albedo: &GpuImage) -> Result<Self, VulkanError> {
        let extent = gpu.extent();
        let gbuffer_mask = GbufferMask::color_only();
        let targets = Targets::new(gpu, extent, gbuffer_mask)?;
        clear_probe_cube(gpu, targets.probe.image)?;
        let device = gpu.device();
        let (pool, set_layouts, sets) = create_sets(device)?;
        let mut shaders = Vec::new();
        let mut layouts = Vec::new();
        let mut pipelines = Vec::new();
        // Sampler de materiales (albedo/modelo/mapas/set 4 y probes enlazados
        // con él): anisotropía hasta el límite del adaptador, capada a 16.
        let linear = material_sampler(
            device,
            vk::SamplerAddressMode::REPEAT,
            gpu.max_sampler_anisotropy(),
        )?;
        let shadow_sampler = compare_sampler(device)?;
        let clamp = sampler(device, vk::SamplerAddressMode::CLAMP_TO_EDGE)?;
        // Índice 3, exclusivo de la depth de SSR: no mezcla siluetas ni desplaza 0..=2.
        let nearest = nearest_sampler(device)?;
        let samplers = vec![linear, shadow_sampler, clamp, nearest];
        // Las vistas de álbum y probes se escriben en TODOS los slots: cambian en momentos
        // arbitrarios (carga de modelos, recreate) y un slot con la vista vieja apuntando a una
        // imagen ya destruida es ilegal.
        for slot in 0..FRAMES {
            write_combined(
                device,
                sets.albedo[slot],
                0,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            // El array 4K aún no existe: el set arranca enlazado al álbum estándar
            // para no dejar descriptores nulos si nunca se crea.
            write_combined(
                device,
                sets.model_albedo[slot],
                0,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                sets.mid_albedo[slot],
                0,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 (material maps): b0 = array estándar y b1 = array de modelos. Sin
            // array de modelos los dos apuntan al estándar: ningún mapa llega marcado
            // como hi-res hasta que exista, así que la imagen no cambia.
            write_combined(
                device,
                sets.maps[slot],
                0,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                sets.maps[slot],
                1,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            // b2: array de normales (BC5). Aún no existe; se enlaza el estándar
            // hasta que `ensure_normal_texture_array` lo cree y se rebinde.
            write_combined(
                device,
                sets.maps[slot],
                2,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 intermedio: arranca igual que el principal (todo el estándar).
            for binding in 0..3 {
                write_combined(
                    device,
                    sets.mid_maps[slot],
                    binding,
                    albedo.view,
                    linear,
                    vk::ImageLayout::GENERAL,
                )?;
            }
            write_combined(
                device,
                sets.probe[slot],
                0,
                targets.probe.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
        }
        let scene_ubo = [
            host_buffer(gpu, SCENE_UBO_BYTES as u64, "scene-ubo-0")?,
            host_buffer(gpu, SCENE_UBO_BYTES as u64, "scene-ubo-1")?,
        ];
        let probe_faces_ubo = [
            host_buffer(gpu, 6 * 64, "probe-faces-0")?,
            host_buffer(gpu, 6 * 64, "probe-faces-1")?,
        ];
        let gizmo_ubo = [
            host_buffer(gpu, 256, "gizmo-ubo-0")?,
            host_buffer(gpu, 256, "gizmo-ubo-1")?,
        ];
        let rt_ubo = [
            host_buffer(gpu, 256, "rt-ubo-0")?,
            host_buffer(gpu, 256, "rt-ubo-1")?,
        ];
        let rt_ubo_bg = [
            host_buffer(gpu, 256, "rt-ubo-bg-0")?,
            host_buffer(gpu, 256, "rt-ubo-bg-1")?,
        ];
        let bvh_ubo = [
            host_buffer(gpu, 256, "bvh-ubo-0")?,
            host_buffer(gpu, 256, "bvh-ubo-1")?,
        ];
        let bvh_ubo_bg = [
            host_buffer(gpu, 256, "bvh-ubo-bg-0")?,
            host_buffer(gpu, 256, "bvh-ubo-bg-1")?,
        ];
        let instances = [
            host_buffer(gpu, 4096, "inst-0")?,
            host_buffer(gpu, 4096, "inst-1")?,
        ];
        let joints = [
            host_buffer(gpu, 4096, "joints-0")?,
            host_buffer(gpu, 4096, "joints-1")?,
        ];
        let materials = [
            host_buffer(gpu, 64 * 1024, "rt-materials-0")?,
            host_buffer(gpu, 64 * 1024, "rt-materials-1")?,
        ];
        let geos = [
            host_buffer(gpu, 64 * 1024, "rt-geos-0")?,
            host_buffer(gpu, 64 * 1024, "rt-geos-1")?,
        ];
        let nodes = [
            host_buffer(gpu, 1024 * 1024, "bvh-nodes-0")?,
            host_buffer(gpu, 1024 * 1024, "bvh-nodes-1")?,
        ];
        let tris = [
            host_buffer(gpu, 1024 * 1024, "bvh-tris-0")?,
            host_buffer(gpu, 1024 * 1024, "bvh-tris-1")?,
        ];
        for slot in 0..FRAMES {
            write_uniform(device, sets.scene[slot], 0, &scene_ubo[slot])?;
            write_uniform(device, sets.scene[slot], 4, &probe_faces_ubo[slot])?;
            // SSR binding 3: prefijo de cámara del mismo UBO que ya consume el forward.
            write_uniform(device, sets.ssr[slot], 3, &scene_ubo[slot])?;
            write_combined(
                device,
                sets.scene[slot],
                1,
                targets.shadow.view,
                shadow_sampler,
                vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
            )?;
            write_uniform(device, sets.gizmo[slot], 0, &gizmo_ubo[slot])?;
            write_uniform(device, sets.sky_bg[slot], 0, &rt_ubo_bg[slot])?;
            write_storage(device, sets.joints[slot], 0, &joints[slot])?;
            // Fondo para el quad del cielo del pase MSAA.
            write_combined(
                device,
                sets.sky[slot],
                0,
                targets.background.view,
                clamp,
                vk::ImageLayout::GENERAL,
            )?;
        }
        let forward_layout = pipeline_layout(
            device,
            &[
                set_layouts.scene,
                set_layouts.albedo,
                set_layouts.empty,
                set_layouts.probe,
                set_layouts.maps,
            ],
            8,
        )?;
        let skinned_layout = pipeline_layout(
            device,
            &[
                set_layouts.scene,
                set_layouts.albedo,
                set_layouts.joints,
                set_layouts.probe,
                set_layouts.maps,
            ],
            8,
        )?;
        let shadow_layout = shadow_pipeline_layout(device, &[set_layouts.scene])?;
        let shadow_skinned_layout = shadow_pipeline_layout(
            device,
            &[set_layouts.scene, set_layouts.empty, set_layouts.joints],
        )?;
        let gizmo_layout = pipeline_layout(device, &[set_layouts.gizmo], 0)?;
        let hud_layout = pipeline_layout(device, &[set_layouts.hud], 0)?;
        // composite/denoise/TAA comparten el contrato vec4 (16 B). `full` también lo usa present,
        // cuyo shader no consume push constants; un rango sin usar es inocuo.
        let full_layout = pipeline_layout(device, &[set_layouts.full], REFLECTION_PUSH_BYTES)?;
        let taa_layout = pipeline_layout(device, &[set_layouts.taa], REFLECTION_PUSH_BYTES)?;
        let denoise_layout =
            pipeline_layout(device, &[set_layouts.denoise], REFLECTION_PUSH_BYTES)?;
        let sky_bg_layout = pipeline_layout(device, &[set_layouts.sky_bg], 0)?;
        layouts.extend([
            forward_layout,
            skinned_layout,
            shadow_layout,
            shadow_skinned_layout,
            gizmo_layout,
            hud_layout,
            full_layout,
            taa_layout,
            denoise_layout,
            sky_bg_layout,
        ]);
        // SSR tiene set y push propios. El objeto se registra al FINAL del vec, después de RT/BVH,
        // para conservar incluso los índices que esos sistemas añaden al registro.
        let ssr_layout = pipeline_layout(device, &[set_layouts.ssr], SSR_PUSH_BYTES)?;
        let vert = shader(device, spv("forward.vert"), &mut shaders)?;
        let frag = shader(device, spv("forward.frag"), &mut shaders)?;
        let skinned_vert = shader(device, spv("skinned.vert"), &mut shaders)?;
        let shadow_vert = shader(device, spv("shadow.vert"), &mut shaders)?;
        let shadow_skinned_vert = shader(device, spv("shadow_skinned.vert"), &mut shaders)?;
        let forward = graphics(
            device,
            gpu.pipeline_cache(),
            forward_layout,
            vert,
            Some(frag),
            &static_vertex(),
            &MRT,
            Some(DEPTH),
            false,
            false,
            &mut pipelines,
        )?;
        let forward_blend = graphics_blend_color_only(
            device,
            gpu.pipeline_cache(),
            forward_layout,
            vert,
            Some(frag),
            &static_vertex(),
            &MRT,
            Some(DEPTH),
            false,
            &mut pipelines,
        )?;
        let skinned = graphics(
            device,
            gpu.pipeline_cache(),
            skinned_layout,
            skinned_vert,
            Some(frag),
            &skinned_vertex(),
            &MRT,
            Some(DEPTH),
            false,
            false,
            &mut pipelines,
        )?;
        let skinned_blend = graphics_blend_color_only(
            device,
            gpu.pipeline_cache(),
            skinned_layout,
            skinned_vert,
            Some(frag),
            &skinned_vertex(),
            &MRT,
            Some(DEPTH),
            false,
            &mut pipelines,
        )?;
        let shadow = graphics(
            device,
            gpu.pipeline_cache(),
            shadow_layout,
            shadow_vert,
            None,
            &shadow_static_vertex(),
            &[],
            Some(DEPTH),
            false,
            true,
            &mut pipelines,
        )?;
        let shadow_skinned = graphics(
            device,
            gpu.pipeline_cache(),
            shadow_skinned_layout,
            shadow_skinned_vert,
            None,
            &skinned_vertex(),
            &[],
            Some(DEPTH),
            false,
            true,
            &mut pipelines,
        )?;
        let gizmo_vert = shader(device, spv("gizmo.vert"), &mut shaders)?;
        let gizmo_frag = shader(device, spv("gizmo.frag"), &mut shaders)?;
        let gizmo = graphics(
            device,
            gpu.pipeline_cache(),
            gizmo_layout,
            gizmo_vert,
            Some(gizmo_frag),
            &gizmo_vertex(),
            &[gpu.swapchain_format()],
            None,
            true,
            false,
            &mut pipelines,
        )?;
        let hud_vert = shader(device, spv("hud.vert"), &mut shaders)?;
        let hud_frag = shader(device, spv("hud.frag"), &mut shaders)?;
        let hud = graphics(
            device,
            gpu.pipeline_cache(),
            hud_layout,
            hud_vert,
            Some(hud_frag),
            &hud_instance_vertex(),
            &[gpu.swapchain_format()],
            None,
            true,
            false,
            &mut pipelines,
        )?;
        let full_vert = shader(device, spv("full.vert"), &mut shaders)?;
        let taa_frag = shader(device, spv("taa.frag"), &mut shaders)?;
        let ssr_frag = shader(device, spv("ssr.frag"), &mut shaders)?;
        let temporal_frag = shader(device, spv("temporal.frag"), &mut shaders)?;
        let denoise_frag = shader(device, spv("denoise.frag"), &mut shaders)?;
        let composite_frag = shader(device, spv("composite.frag"), &mut shaders)?;
        let present_frag = shader(device, spv("present.frag"), &mut shaders)?;
        let sky_frag = shader(device, spv("sky.frag"), &mut shaders)?;
        let taa = graphics(
            device,
            gpu.pipeline_cache(),
            taa_layout,
            full_vert,
            Some(taa_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        let ssr = graphics(
            device,
            gpu.pipeline_cache(),
            ssr_layout,
            full_vert,
            Some(ssr_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        let temporal = graphics(
            device,
            gpu.pipeline_cache(),
            full_layout,
            full_vert,
            Some(temporal_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        let denoise = graphics(
            device,
            gpu.pipeline_cache(),
            denoise_layout,
            full_vert,
            Some(denoise_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        let composite = graphics(
            device,
            gpu.pipeline_cache(),
            full_layout,
            full_vert,
            Some(composite_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        // Layout propio del present: el rango de 64 B de los filtros no toca
        // el contrato vec4 (16 B) de composite/temporal en `full_layout`.
        let present_layout = pipeline_layout(device, &[set_layouts.full], PRESENT_PUSH_BYTES)?;
        let present = graphics(
            device,
            gpu.pipeline_cache(),
            present_layout,
            full_vert,
            Some(present_frag),
            &empty_vertex(),
            &[gpu.swapchain_format()],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        // Mismo shader que el gizmo, pero `LINE_LIST` para rejillas, bounds,
        // esqueletos y sockets (paridad con el `grid_pipeline` de wgpu).
        let gizmo_lines = graphics_topology(
            device,
            gpu.pipeline_cache(),
            gizmo_layout,
            gizmo_vert,
            Some(gizmo_frag),
            &gizmo_vertex(),
            &[gpu.swapchain_format()],
            None,
            true,
            false,
            vk::PrimitiveTopology::LINE_LIST,
            &mut pipelines,
        )?;
        let (rt_pipeline, sbt, sbt_stride, sbt_address) = if gpu.hw_rt() {
            let built = create_rt_pipeline(
                gpu,
                &set_layouts.rt,
                &mut shaders,
                &mut layouts,
                &mut pipelines,
            )?;
            (built.0, Some(built.1), built.2, built.3)
        } else {
            (vk::Pipeline::null(), None, 0, 0)
        };
        let rt_layout = if gpu.hw_rt() {
            *layouts.last().unwrap_or(&vk::PipelineLayout::null())
        } else {
            vk::PipelineLayout::null()
        };
        let bvh_pipe = create_compute(
            device,
            gpu.pipeline_cache(),
            spv("bvh"),
            set_layouts.bvh,
            &mut shaders,
            &mut layouts,
            &mut pipelines,
        )?;
        let bvh_layout = *layouts.last().unwrap_or(&vk::PipelineLayout::null());
        // Registro final de SSR: RT (si existe) y BVH conservan sus posiciones históricas.
        layouts.push(ssr_layout);
        layouts.push(present_layout);
        // Pipelines de solo-profundidad (sin adjuntos de color) para el segundo pase que rellena
        // la depth 1× cuando el G-buffer está multisampleado. Usan `depth_only.frag`, que solo
        // repite el `discard` del alfa cortado: así la profundidad coincide con la imagen resuelta.
        let depth_frag = shader(device, spv("depth_only.frag"), &mut shaders)?;
        let depth_only = graphics(
            device,
            gpu.pipeline_cache(),
            forward_layout,
            vert,
            Some(depth_frag),
            &static_vertex(),
            &[],
            Some(DEPTH),
            false,
            false,
            &mut pipelines,
        )?;
        let depth_only_skinned = graphics(
            device,
            gpu.pipeline_cache(),
            skinned_layout,
            skinned_vert,
            Some(depth_frag),
            &skinned_vertex(),
            &[],
            Some(DEPTH),
            false,
            false,
            &mut pipelines,
        )?;
        let depth_pipelines = [depth_only, depth_only_skinned];
        // Después del registro indexado (`pipe_handles` 0..=14) y de depth_only: el MSAA
        // hace pop de los últimos, y meter esto entre taa y present desplazaba los índices.
        let sky_bg_frag = shader(device, spv("sky_bg.frag"), &mut shaders)?;
        let sky_bg_pipeline = graphics(
            device,
            gpu.pipeline_cache(),
            sky_bg_layout,
            full_vert,
            Some(sky_bg_frag),
            &empty_vertex(),
            &[COLOR],
            None,
            false,
            false,
            &mut pipelines,
        )?;
        // Después de TODO el registro indexado (pipe_handles 0..=14): estos dos pipelines
        // no deben desplazar los índices fijos de shadow/present/gizmo_lines.
        let (probe_mv_forward, probe_mv_skinned) = if gpu.multiview() {
            let probe_formats = GbufferMask::color_only().formats();
            let forward_probe = graphics_probe(
                device,
                gpu.pipeline_cache(),
                forward_layout,
                vert,
                frag,
                &static_vertex(),
                &probe_formats,
                Some(DEPTH),
                1,
                &mut pipelines,
            )?;
            let skinned_probe = graphics_probe(
                device,
                gpu.pipeline_cache(),
                skinned_layout,
                skinned_vert,
                frag,
                &skinned_vertex(),
                &probe_formats,
                Some(DEPTH),
                1,
                &mut pipelines,
            )?;
            (Some(forward_probe), Some(skinned_probe))
        } else {
            log::warn!("[vulkan] multiview ausente: captura de sondas con seis pases");
            (None, None)
        };
        // Pool GPU de partículas: pipelines y descriptores dedicados, sin tocar el registro
        // indexado de `pipelines` del renderer (el MSAA hace pop de los últimos).
        let volume = VolumetricState::new(gpu, 32, 8, 0.0)?;
        let volume_ubos = [volume.ubo(0).buffer, volume.ubo(1).buffer];
        let atomic_views = [volume.atomic_view(0), volume.atomic_view(1)];
        let mut particle_pool =
            ParticlePool::new(gpu, targets.depth.view, volume_ubos, atomic_views)?;
        // Publicamos la textura 3D en el set de escena (bindings 2/3): es lo que el
        // forward consulta para proyectar la sombra del medio sobre las superficies.
        for (slot, set) in sets.scene.iter().enumerate() {
            write_combined(
                device,
                *set,
                2,
                volume.light_view(slot),
                volume.sampler(),
                vk::ImageLayout::GENERAL,
            )?;
            write_uniform(device, *set, 3, volume.ubo(slot))?;
        }
        // Enlace inicial de la depth (soft particles) y de los samplers del resolve WBOIT;
        // `rewrite_target_descriptors` lo repite cuando los targets se recrean.
        particle_pool.rewrite_targets(
            targets.scene.view,
            targets.particles_accum.view,
            targets.particles_reveal.view,
            targets.depth.view,
        )?;
        // El volumen existe desde el primer frame con resolución mínima; `record` ajusta
        // su resolución al tier activo y reenlaza los descriptores cuando cambia.
        let _kept = (
            forward,
            forward_blend,
            skinned,
            skinned_blend,
            shadow,
            shadow_skinned,
            gizmo,
            hud,
            taa,
            ssr,
            temporal,
            denoise,
            composite,
            present,
            gizmo_lines,
            depth_only,
            depth_only_skinned,
        );
        let dummy_extent = vk::Extent2D {
            width: 1,
            height: 1,
        };
        let dummy_usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let dummy_rgba8 = gpu.create_image(
            dummy_extent,
            COLOR,
            dummy_usage,
            vk::ImageAspectFlags::COLOR,
            "gbuffer-dummy-rgba8",
        )?;
        let dummy_rgba16f = gpu.create_image(
            dummy_extent,
            WORLD,
            dummy_usage,
            vk::ImageAspectFlags::COLOR,
            "gbuffer-dummy-rgba16f",
        )?;
        let dummy_rg16f = gpu.create_image(
            dummy_extent,
            VELOCITY,
            dummy_usage,
            vk::ImageAspectFlags::COLOR,
            "gbuffer-dummy-rg16f",
        )?;
        let mut gbuffer_pipe_cache = HashMap::new();
        gbuffer_pipe_cache.insert(
            (gbuffer_mask, 1),
            GbufferPipeSet::create(
                device,
                gpu.pipeline_cache(),
                layouts[0],
                layouts[1],
                vert,
                frag,
                skinned_vert,
                &gbuffer_mask.formats(),
                1,
                None,
            )?,
        );
        Ok(Self {
            msaa_samples: 1,
            ssaa_scale: 1.0,
            gbuffer_pipe_cache,
            gbuffer_mask,
            dummy_rgba8,
            dummy_rgba16f,
            dummy_rg16f,
            forward_vert: vert,
            forward_frag: frag,
            skinned_vert,
            depth_pipelines,
            particle_pool,
            volumetric: volume,
            full_vert,
            sky_frag,
            layout_full: full_layout,
            ssr_layout,
            present_layout,
            gpu: gpu.clone(),
            targets,
            shaders,
            layouts,
            pipelines,
            pool,
            set_layouts,
            samplers,
            sets,
            scene_ubo,
            probe_faces_ubo,
            probe_mv_forward,
            probe_mv_skinned,
            gizmo_ubo,
            rt_ubo,
            rt_ubo_bg,
            bvh_ubo,
            bvh_ubo_bg,
            instances,
            joints,
            materials,
            geos,
            nodes,
            tris,
            sbt,
            albedo_image: albedo.image,
            model_albedo_image: albedo.image,
            normal_map_image: albedo.image,
            mid_albedo_image: albedo.image,
            mid_normal_image: albedo.image,
            hud_image: vk::Image::null(),
            rt_pipeline,
            bvh_pipeline: bvh_pipe,
            rt_layout,
            bvh_layout,
            sky_bg_pipeline,
            sky_bg_layout,
            sbt_stride,
            sbt_address,
            blas_cache: HashMap::new(),
            rt_cache_frame: 0,
            rt_active: false,
            tlas: [TlasSlot::new(), TlasSlot::new()],
            history_slot: 0,
            taa_frame: 0,
            taa_history_valid: false,
            last_reflection_mode: 0,
            rt_scale: 1.0,
            ssr_scale: 1.0,
            blas_fast_trace: false,
            static_offsets: Vec::new(),
            shadow_offsets: Vec::new(),
            static_transparent_offsets: Vec::new(),
            skinned_offsets: Vec::new(),
            shadow_skinned_offsets: Vec::new(),
            skinned_transparent_offsets: Vec::new(),
            hud_offset: 0,
            // `create_image` deja las imágenes de aspecto DEPTH en ATTACHMENT.
            shadow_layout: DEPTH_ATTACHMENT,
            depth_layout: DEPTH_ATTACHMENT,
            shadow_size: crate::engine3d::engine::SHADOW_MAP_SIZE,
            shadow_probe: None,
            shadow_probe_tick: 0,
            thumbnail: None,
        })
    }

    /// El fondo (raygen/mode 0) SIEMPRE se traza al extent completo: el preset RTX solo
    /// reduce el pase de reflejos (mode 1). Reducir el fondo partía el cielo por la mitad.
    pub fn rt_pass_extent(&self, use_rt_scale: bool) -> vk::Extent2D {
        if use_rt_scale {
            self.rt_extent()
        } else {
            self.targets.extent
        }
    }

    /// Extent del target SSR según la resolución del tier SSR.
    pub fn ssr_extent(&self) -> vk::Extent2D {
        let base = self.targets.extent;
        let scale = self.ssr_scale.clamp(0.1, 1.0);
        vk::Extent2D {
            width: ((base.width as f32) * scale).round().max(1.0) as u32,
            height: ((base.height as f32) * scale).round().max(1.0) as u32,
        }
    }

    /// Extent del target de reflejos RT según la resolución del tier RTX.
    pub fn rt_extent(&self) -> vk::Extent2D {
        let base = self.targets.extent;
        let scale = self.rt_scale.clamp(0.1, 1.0);
        vk::Extent2D {
            width: ((base.width as f32) * scale).round().max(1.0) as u32,
            height: ((base.height as f32) * scale).round().max(1.0) as u32,
        }
    }

    pub fn record(
        &mut self,
        frame: &FrameTarget,
        input: &FrameInput<'_>,
    ) -> Result<(), VulkanError> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/vulkan_record");
        // SSAA: el G-buffer se rasteriza a `viewport × escala`. El tier puede cambiar en caliente
        // igual que MSAA, así que se recalcula el extent antes de decidir si hay que recrear los
        // targets; el pase `present` reduce de vuelta al extent nativo de `frame`.
        if (self.ssaa_scale - input.ssaa_scale).abs() > 1e-4 {
            self.ssaa_scale = input.ssaa_scale.max(1.0);
        }
        let render_extent = supersampled_extent(
            frame.extent,
            self.ssaa_scale,
            self.gpu.max_image_dimension(),
        );
        if self.targets.extent != render_extent {
            self.targets
                .recreate(&self.gpu, render_extent, self.gbuffer_mask)?;
            // Las imágenes nuevas nacen en su layout inicial (DEPTH → ATTACHMENT); el registro
            // anterior ya no describe la realidad y hay que reiniciarlo.
            self.depth_layout = DEPTH_ATTACHMENT;
            self.shadow_layout = DEPTH_ATTACHMENT;
            // `recreate` también destruye el G-buffer multisampleado y el shadow map en su tamaño
            // base: hay que volver a crearlos, si no MSAA (ni el tamaño SSAA) se apaga solo tras
            // un resize porque `ensure_msaa` ve el mismo nivel de muestras y sale por su early-return.
            self.targets
                .ensure_ms(&self.gpu, self.msaa_samples, self.gbuffer_mask)?;
            self.shadow_size = crate::engine3d::engine::SHADOW_MAP_SIZE;
            self.rewrite_target_descriptors()?;
        }
        // Resolución RTX: se reasigna solo el target de reflejos, sin tocar el G-buffer.
        if (self.rt_scale - input.rtx.resolution_scale).abs() > 1e-4 {
            self.rt_scale = input.rtx.resolution_scale.clamp(0.1, 1.0);
            let extent = self.rt_extent();
            self.targets.resize_rt(&self.gpu, extent)?;
        } else if self.targets.reflection.extent != self.rt_extent() {
            // Tras un recreate de targets el reflection vuelve al extent base.
            let extent = self.rt_extent();
            self.targets.resize_rt(&self.gpu, extent)?;
        }
        // Resolución SSR: se reasigna solo su target, sin tocar el G-buffer ni el de RT.
        if (self.ssr_scale - input.ssr_preset.resolution_scale).abs() > 1e-4 {
            self.ssr_scale = input.ssr_preset.resolution_scale.clamp(0.1, 1.0);
            let extent = self.ssr_extent();
            self.targets.resize_ssr(&self.gpu, extent)?;
        } else if self.targets.ssr.extent != self.ssr_extent() {
            let extent = self.ssr_extent();
            self.targets.resize_ssr(&self.gpu, extent)?;
        }
        // El tier de sombras exige otra resolución: se reasigna SOLO el shadow map.
        // `begin_frame` espera el fence de ESTE slot; con el solapamiento normal
        // (serialise_frames desactivado por defecto) el otro frame en vuelo puede seguir
        // muestreando la vista vieja. Hay que esperar a la GPU, reescribir los sets y soltar el
        // `GpuImage` antiguo después: si el Drop corre antes, el validador invalida el
        // command buffer que ya está en recording.
        let wanted_shadow = input
            .shadow_map_size
            .clamp(SHADOW_MAP_MIN, self.gpu.max_image_dimension());
        if wanted_shadow != self.shadow_size {
            unsafe {
                self.gpu.device().device_wait_idle().map_err(|error| {
                    vk_error("esperar a la GPU antes de reasignar el shadow map", error)
                })?;
            }
            let mut size = wanted_shadow;
            // Un tier Ultra pide 8192² de D32 (256 MB). Si el adaptador no lo aguanta, se baja a
            // la mitad en vez de abortar el frame en cada fotograma.
            let retired_shadow = loop {
                match self.targets.recreate_shadow(&self.gpu, size) {
                    Ok(old) => break old,
                    Err(error) if size > SHADOW_MAP_MIN => {
                        log::warn!(
                            "[sombras] no se pudo crear el shadow map de {size} px ({error}); se intenta con la mitad."
                        );
                        size /= 2;
                    }
                    Err(error) => return Err(error),
                }
            };
            self.shadow_size = size;
            self.shadow_layout = DEPTH_ATTACHMENT;
            self.rewrite_target_descriptors()?;
            drop(retired_shadow);
            log::info!("[sombras] array de {SHADOW_LAYERS} capas reasignado a {size}x{size} px");
        }
        // Los dos arrays se reenlazan juntos: el estándar se recrea al crecer
        // (`TextureArray::ensure_capacity`/`resize_side`) y el de modelos puede aparecer o
        // desaparecer. Se compara la imagen efectiva de b1 (`None` ⇒ el estándar) y se
        // decide con `input.model_albedo`, no con el centinela del campo.
        let model_albedo = input.model_albedo;
        let model_image = model_albedo
            .map(|image| image.image)
            .unwrap_or(input.albedo.image);
        let normal_image = input
            .normal_maps
            .map(|image| image.image)
            .unwrap_or(input.albedo.image);
        let mid_albedo = input.mid_model_albedo;
        let mid_albedo_image = mid_albedo.map(|image| image.image).unwrap_or(model_image);
        let mid_normal_image = input
            .mid_normal_maps
            .map(|image| image.image)
            .unwrap_or(normal_image);
        if self.albedo_image != input.albedo.image
            || self.model_albedo_image != model_image
            || self.normal_map_image != normal_image
            || self.mid_albedo_image != mid_albedo_image
            || self.mid_normal_image != mid_normal_image
        {
            // Antes de grabar ningún CB de este frame, para no reescribir un set ya
            // enlazado en un command buffer en vuelo.
            self.rebind_texture_arrays(
                input.albedo,
                model_albedo,
                input.normal_maps,
                mid_albedo,
                input.mid_normal_maps,
            )?;
            self.albedo_image = input.albedo.image;
            self.model_albedo_image = model_image;
            self.normal_map_image = normal_image;
            self.mid_albedo_image = mid_albedo_image;
            self.mid_normal_image = mid_normal_image;
        }
        if let Some(atlas) = input.hud_atlas
            && self.hud_image != atlas.image
        {
            // Same as the texture album: the new atlas is bound in all slots. No pending frame
            // from the other slot may still be using the previous set.
            unsafe {
                self.gpu.device().device_wait_idle().map_err(|error| {
                    vk_error("esperar a la GPU antes de reenlazar el atlas HUD", error)
                })?;
            }
            for index in 0..FRAMES {
                write_combined(
                    self.gpu.device(),
                    self.sets.hud[index],
                    0,
                    atlas.view,
                    self.samplers[0],
                    vk::ImageLayout::GENERAL,
                )?;
            }
            self.hud_image = atlas.image;
        }
        let slot = frame.slot.min(FRAMES - 1);
        self.scene_ubo[slot].write(0, input.scene)?;
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("engine3d/prepare_uploads");
            self.prepare_uploads(slot, input)?;
        }
        let pipes = self.pipe_handles();
        let device = self.gpu.device().clone();
        let cmd = frame.command;
        // Máscara del G-buffer (TAA/SSR/RT) y MSAA: se ajustan adjuntos y la caché de pipelines
        // antes de cualquier pase. `pipes` se queda con los de 1× indexados; `forward_pass` y
        // `capture_probe` overlayan la caché `(máscara, samples)`.
        let gbuffer_mask =
            GbufferMask::from_settings(input.taa_enabled, input.ssr, input.raytracing);
        self.ensure_gbuffer_mask(gbuffer_mask, &device)?;
        self.ensure_msaa(input.msaa_samples, &device)?;
        // Sombras volumétricas: la calidad la fija el tier de sombras. Hay que reasignar
        // (y reenlazar) ANTES del sim de partículas: si `ensure` destruye las vistas 3D
        // después de `cmd_bind_descriptor_sets`, el CB queda inválido el resto del frame.
        let volume_wanted =
            input.volumetric_resolution > 0 && input.shadows && input.sun_above_horizon;
        if let Some(retired_volume) = self.volumetric.ensure(
            &self.gpu,
            input.volumetric_resolution.max(8),
            input.volumetric_steps,
            input.volumetric_blend,
        )? {
            self.particle_pool
                .rewrite_volumetric_views(&self.volumetric)?;
            let sampler = self.volumetric.sampler();
            let light_views = [self.volumetric.light_view(0), self.volumetric.light_view(1)];
            let ubos = [self.volumetric.ubo(0).buffer, self.volumetric.ubo(1).buffer];
            self.rewrite_scene_volume_descriptors(sampler, light_views, ubos)?;
            drop(retired_volume);
        }
        // Partículas: compute de simulación ANTES de cualquier pase gráfico (fill del
        // contador de salida + sim + build_indirect + barreras Compute -> Graphics).
        if !input.particles.is_empty() {
            self.particle_pool
                .sim(slot, input.particles, &device, cmd)?;
        }
        let volume = &mut self.volumetric;
        let casters: Vec<(u32, vk::DescriptorSet, u32)> = if volume_wanted {
            self.particle_pool.volumetric_casters(input.particles, slot)
        } else {
            Vec::new()
        };
        // Sin emisores de humo/niebla el compute 32³ no aporta sombra y se omite.
        let volume_active = volume_wanted && !casters.is_empty();
        volume.update(
            slot,
            input,
            &device,
            cmd,
            &casters,
            self.particle_pool.volumetric_splat_pipeline(),
            self.particle_pool.volumetric_splat_layout(),
            volume_active,
        )?;
        self.trace_background(slot, input, &pipes, &device, cmd)?;
        if input.shadows && input.sun_above_horizon {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("engine3d/shadow_pass");
            self.shadow_pass(slot, input, &pipes, &device, cmd)?;
        } else {
            // Sin pase de sombras el mapa nunca pasó a READ_ONLY; el descriptor lo espera
            // en ese layout aunque el shader no lo muestree. Las 4 capas a la vez: el array
            // entero es lo que apunta el descriptor del `sampler2DArrayShadow`.
            self.shadow_read_only(&device, cmd);
        }
        for capture in input.probe_captures {
            self.capture_probe(slot, input, *capture, &pipes, &device, cmd)?;
        }
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("engine3d/forward_pass");
            self.forward_pass(slot, input, &pipes, &device, cmd)?;
        }
        // Partículas: billboards aditivos sobre el HDR del forward (con su depth ya en
        // READ_ONLY) y antes de reflejos/SSR/composite, así el humo/llama entra en el
        // color que consumen los reflejos. Orden documentado respecto a translúcidos:
        // `forward_blend` dibuja los objetos translúcidos del forward ANTES (mismo
        // render pass, depth-write off) y las partículas se mezclan ENCIMA; F3 (WBOIT)
        // añadirá su propio pase entre ambos para humo/niebla/agua sin ordenar en CPU.
        if !input.particles.is_empty() {
            self.particles_draw(slot, input, &device, cmd)?;
        }
        if input.reflections && input.raytracing {
            self.reflection_pass(slot, input, &pipes, &device, cmd)?;
        }
        self.resolve_present(slot, frame, input, &pipes, &device, cmd)?;
        self.history_slot ^= 1;
        self.taa_frame = self.taa_frame.wrapping_add(1);
        Ok(())
    }
}

impl FrameRenderer {
    /// Invalida el historial temporal tras cargar una escena o cambiar de escena.
    pub fn reset_taa_history(&mut self) {
        self.taa_history_valid = false;
        self.volumetric.reset();
    }

    /// Transita la imagen del swapchain a `PRESENT_SRC_KHR`.
    ///
    /// La llama el host standalone tras `record`. En ventana única el editor graba egui
    /// encima de la misma imagen y hace la transición al final de su propio pase.
    pub fn finish_present(&self, frame: &FrameTarget) {
        crate::engine3d::vulkan::gpu::cmd_image_barrier(
            self.gpu.device(),
            frame.command,
            frame.color_image,
            vk::ImageAspectFlags::COLOR,
            1,
            1,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::PRESENT_SRC_KHR,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::AccessFlags::empty(),
        );
    }
}

impl FrameRenderer {
    /// Enlaza la textura 3D de transmitancia en el set de escena de todos los slots, para
    /// que el forward proyecte la sombra del humo/niebla sobre superficies opacas.
    pub fn rewrite_scene_volume_descriptors(
        &mut self,
        sampler: vk::Sampler,
        light_views: [vk::ImageView; FRAMES],
        ubos: [vk::Buffer; FRAMES],
    ) -> Result<(), VulkanError> {
        for slot in 0..FRAMES {
            write_combined(
                self.gpu.device(),
                self.sets.scene[slot],
                2,
                light_views[slot],
                sampler,
                vk::ImageLayout::GENERAL,
            )?;
            let info = vk::DescriptorBufferInfo {
                buffer: ubos[slot],
                offset: 0,
                range: vk::WHOLE_SIZE,
            };
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.sets.scene[slot])
                .dst_binding(3)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .buffer_info(std::slice::from_ref(&info));
            unsafe { self.gpu.device().update_descriptor_sets(&[write], &[]) };
        }
        Ok(())
    }

    pub fn sampled_normal(&self) -> vk::ImageView {
        self.targets
            .normal
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba8.view)
    }

    pub fn sampled_albedo(&self) -> vk::ImageView {
        self.targets
            .albedo_out
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba8.view)
    }

    pub fn sampled_world(&self) -> vk::ImageView {
        self.targets
            .world
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rgba16f.view)
    }

    pub fn sampled_velocity(&self) -> vk::ImageView {
        self.targets
            .velocity
            .as_ref()
            .map(|image| image.view)
            .unwrap_or(self.dummy_rg16f.view)
    }

    /// Enlaza los arrays de texturas en TODOS los slots en vuelo. Es el ÚNICO punto de
    /// escritura de `sets.albedo`, `sets.model_albedo`, `sets.mid_albedo` y del set 4
    /// (`maps`/`mid_maps`), así que sus bindings no pueden desincronizarse: b0 es siempre
    /// el array estándar, b1 el de modelos y b2 el de normales cuando existen (si no, el
    /// estándar). El estándar se recrea en cada crecimiento del array y los de bloques
    /// pueden pasar de `Some` a `None`; reenlazar todos a la vez evita que un binding
    /// conserve la vista de una imagen ya destruida.
    pub fn rebind_texture_arrays(
        &self,
        albedo: &GpuImage,
        model_albedo: Option<&GpuImage>,
        normal_maps: Option<&GpuImage>,
        mid_model_albedo: Option<&GpuImage>,
        mid_normal_maps: Option<&GpuImage>,
    ) -> Result<(), VulkanError> {
        let bindings = texture_array_bindings(
            albedo.view,
            model_albedo.map(|image| image.view),
            normal_maps.map(|image| image.view),
            mid_model_albedo.map(|image| image.view),
            mid_normal_maps.map(|image| image.view),
        );
        let device = self.gpu.device();
        // Descriptor sets of ALL slots are rewritten: wait for in-flight frames to finish
        // (and any pending thumbnail, which uses slot 0's sets).
        unsafe {
            device.device_wait_idle().map_err(|error| {
                vk_error(
                    "esperar a la GPU antes de reenlazar los arrays de texturas",
                    error,
                )
            })?;
        }
        for slot in 0..FRAMES {
            // b0 del set de albedo: array estándar.
            write_combined(
                device,
                self.sets.albedo[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b0 del set 4K: array de modelos si existe; si no, el estándar.
            write_combined(
                device,
                self.sets.model_albedo[slot],
                0,
                bindings.model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b0 del set intermedio: array 2K si existe; si no, el de modelos.
            write_combined(
                device,
                self.sets.mid_albedo[slot],
                0,
                bindings.mid_model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 (material maps): b0 = array estándar, b1 = array de modelos o el
            // estándar. El índice de b1 viene de `v_material_maps`, no del set de albedo.
            write_combined(
                device,
                self.sets.maps[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.maps[slot],
                1,
                bindings.model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // b2 = array de normales (BC5) o el estándar mientras no exista.
            write_combined(
                device,
                self.sets.maps[slot],
                2,
                bindings.normal,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            // Set 4 intermedio: mismos bindings con los arrays de 2048. El shader
            // no distingue: el set decide el array de cada componente.
            write_combined(
                device,
                self.sets.mid_maps[slot],
                0,
                bindings.standard,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.mid_maps[slot],
                1,
                bindings.mid_model,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
            write_combined(
                device,
                self.sets.mid_maps[slot],
                2,
                bindings.mid_normal,
                self.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
        }
        Ok(())
    }
}

/// Imagen que alimenta cada binding del set 4: `standard` es el array estándar
/// (b0), `model` el de modelos (b1) y `normal` el de normales BC5 (b2). Sin array
/// de modelos/normales, esos bindings repiten el estándar para no quedar huérfanos.
/// `mid_model`/`mid_normal` son los arrays intermedios (2048) del set 4 alternativo.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TextureArrayBindings<T> {
    standard: T,
    model: T,
    normal: T,
    mid_model: T,
    mid_normal: T,
}

/// Decisión pura (fuera de Vulkan) de qué imagen va a cada binding. `model_albedo` y
/// `normal_maps` salen siempre de `FrameInput`: los campos de imagen del renderer
/// arrancan en el array estándar como centinela y no distinguen "no hay array" de "hay uno".
fn texture_array_bindings<T: Copy>(
    albedo: T,
    model_albedo: Option<T>,
    normal_maps: Option<T>,
    mid_model_albedo: Option<T>,
    mid_normal_maps: Option<T>,
) -> TextureArrayBindings<T> {
    let model = model_albedo.unwrap_or(albedo);
    let normal = normal_maps.unwrap_or(albedo);
    TextureArrayBindings {
        standard: albedo,
        model,
        normal,
        mid_model: mid_model_albedo.unwrap_or(model),
        mid_normal: mid_normal_maps.unwrap_or(normal),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssaa_extent_scales_and_clamps_uniformly() {
        let viewport = vk::Extent2D {
            width: 800,
            height: 600,
        };
        assert_eq!(
            supersampled_extent(viewport, 1.0, 4096),
            viewport,
            "1× no cambia el extent"
        );
        assert_eq!(
            supersampled_extent(viewport, 2.0, 4096),
            vk::Extent2D {
                width: 1600,
                height: 1200
            }
        );
        // El límite se aplica a la vez en ambos ejes para no distorsionar el aspecto.
        let capped = supersampled_extent(
            vk::Extent2D {
                width: 1000,
                height: 500,
            },
            4.0,
            2000,
        );
        assert_eq!(capped.width, 2000);
        assert_eq!(capped.height, 1000);
    }

    #[test]
    fn sin_array_de_modelos_los_bindings_reptien_el_estandar() {
        // Caso que se rompía: al crecer el array estándar b1 conservaba la vista vieja.
        let bindings = texture_array_bindings(1u32, None, None, None, None);
        assert_eq!(bindings.standard, 1, "b0 es el array estándar");
        assert_eq!(
            bindings.model, 1,
            "sin array de modelos b1 repite el estándar vigente"
        );
        assert_eq!(
            bindings.normal, 1,
            "sin array de normales b2 repite el estándar vigente"
        );
        assert_eq!(
            bindings.mid_model, 1,
            "sin array intermedio b1 del set intermedio repite el de modelos"
        );
        assert_eq!(bindings.mid_normal, 1);
    }

    #[test]
    fn con_array_de_modelos_b1_es_el_de_modelos() {
        let bindings = texture_array_bindings(1u32, Some(2), None, None, None);
        assert_eq!(bindings.standard, 1, "b0 sigue siendo el estándar");
        assert_eq!(bindings.model, 2, "b1 usa el array de modelos");
        assert_eq!(
            bindings.normal, 1,
            "sin array de normales b2 sigue en el estándar"
        );
        assert_eq!(
            bindings.mid_model, 2,
            "sin array intermedio se usa el de modelos en su lugar"
        );
    }

    #[test]
    fn con_array_de_normales_b2_es_el_bc5() {
        let bindings = texture_array_bindings(1u32, Some(2), Some(3), None, None);
        assert_eq!(bindings.model, 2, "b1 usa el array de modelos");
        assert_eq!(bindings.normal, 3, "b2 usa el array de normales");
    }

    #[test]
    fn el_array_intermedio_se_enlaza_en_su_set_y_no_pisa_al_principal() {
        let bindings = texture_array_bindings(1u32, Some(2), Some(3), Some(4), Some(5));
        assert_eq!(bindings.model, 2, "el principal sigue en su binding");
        assert_eq!(bindings.normal, 3);
        assert_eq!(bindings.mid_model, 4, "el intermedio va al set intermedio");
        assert_eq!(bindings.mid_normal, 5);
    }

    #[test]
    fn blas_cache_eviction_uses_age_and_wraps_cleanly() {
        // A fresh entry survives; an entry older than max_age is evicted.
        assert!(!blas_cache_entry_stale(10, 10, 120));
        assert!(!blas_cache_entry_stale(10, 10 + 120, 120));
        assert!(blas_cache_entry_stale(10, 10 + 121, 120));
        // The u32 frame clock wraps without evicting entries seen one frame ago.
        assert!(!blas_cache_entry_stale(u32::MAX, 0, 120));
        assert!(blas_cache_entry_stale(u32::MAX - 1, 120, 120));
    }
}
