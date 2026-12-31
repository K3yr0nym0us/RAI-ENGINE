use bytemuck::{Pod, Zeroable};

use crate::engine3d::config_3d::world_bounds::SkyUniform;
use crate::engine3d::particles::light::{
    MAX_ACTIVE_POINT_LIGHTS, POINT_LIGHT_NEAR, POINT_SHADOW_MAP_SIZE, SelectedPointLight,
};
use crate::engine3d::vulkan::gpu::{GpuBuffer, GpuImage, SharedGpu};

use super::accel::Accel;

/// One point light in the std140 layout of `forward.frag`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PointLightGpu {
    /// xyz = visual world position, w = range (m).
    pub position_range: [f32; 4],
    /// rgb = linear color, w = intensity.
    pub color_intensity: [f32; 4],
    /// x = shadow layer slot (`< 0` = no shadow), yzw reserved.
    pub shadow_info: [f32; 4],
    /// xyz = stable shadow anchor position, w = near plane (m).
    pub shadow_pos_near: [f32; 4],
}

/// Per-frame point-light UBO (binding 5 of the scene set).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PointLightsUniform {
    /// x = active count, y = 1 / shadow map size, z = near plane, w reserved.
    pub header: [f32; 4],
    pub lights: [PointLightGpu; MAX_ACTIVE_POINT_LIGHTS],
}

impl PointLightsUniform {
    pub fn from_selected(selected: &[SelectedPointLight]) -> Self {
        let mut uniform = Self::zeroed();
        uniform.header = [
            selected.len().min(MAX_ACTIVE_POINT_LIGHTS) as f32,
            1.0 / POINT_SHADOW_MAP_SIZE as f32,
            POINT_LIGHT_NEAR,
            0.0,
        ];
        for (slot, light) in uniform
            .lights
            .iter_mut()
            .zip(selected.iter().take(MAX_ACTIVE_POINT_LIGHTS))
        {
            let source = light.light;
            slot.position_range = [
                source.position[0],
                source.position[1],
                source.position[2],
                source.range.max(0.0),
            ];
            slot.color_intensity = [
                source.color[0],
                source.color[1],
                source.color[2],
                source.intensity.max(0.0),
            ];
            slot.shadow_info = [
                light.shadow_slot.map_or(-1.0, |slot| slot as f32),
                0.0,
                0.0,
                0.0,
            ];
            slot.shadow_pos_near = [
                source.shadow_position[0],
                source.shadow_position[1],
                source.shadow_position[2],
                source.shadow_near.max(POINT_LIGHT_NEAR),
            ];
        }
        uniform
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

/// One instanced draw of a cascade: a run of the instances of a caster batch.
pub struct ShadowDraw<'a> {
    /// Index into FrameInput::shadow_static_batches, which holds the instances.
    pub batch: usize,
    pub vertex: &'a GpuBuffer,
    pub index: &'a GpuBuffer,
    pub index_count: u32,
    pub first: u32,
    pub count: u32,
}

/// Instances of a skinned caster batch that project onto one point-light
/// shadow face.
#[derive(Clone, Copy, Debug)]
pub struct SkinnedShadowDraw {
    /// Index into `FrameInput::shadow_skinned_batches`.
    pub batch: usize,
    /// First instance inside that batch.
    pub first: u32,
    pub count: u32,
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
    /// instancia empaquetada.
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
    /// copia neutra del color fuente.
    pub camera_filters: rai_engine_core::camera_filters::CameraFilters,
    /// Tint of the whole view while the camera is under water.
    pub underwater: Option<[f32; 3]>,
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
    /// What each cascade draws of them.
    pub shadow_draws: &'a [Vec<ShadowDraw<'a>>],
    /// Per-point-light-face draws (`slot * 6 + face`) of the static casters.
    pub point_shadow_static_draws: &'a [Vec<ShadowDraw<'a>>],
    /// Per-point-light-face draws (`slot * 6 + face`) of the skinned casters.
    pub point_shadow_skinned_draws: &'a [Vec<SkinnedShadowDraw>],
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
    /// Active point lights (MaterialKind::Light particles), bounded to 8.
    pub point_lights: &'a PointLightsUniform,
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

const _: () = assert!(
    std::mem::size_of::<PointLightsUniform>() == 16 + 8 * 64,
    "PointLightsUniform must match the std140 layout in forward.frag"
);

/// Geometry identity of a cached BLAS. `accel::record_blas`'s internal signature omits
/// `vertex_count` (its `max_vertex` bound), so a key reused for a different mesh with a
/// coincidentally equal buffer address/shape needs an explicit invalidation here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlasGeometry {
    pub(crate) vertex_address: u64,
    pub(crate) index_address: u64,
    pub(crate) vertex_stride: u64,
    pub(crate) vertex_count: u32,
    pub(crate) index_count: u32,
}

/// Cached BLAS plus the frame it was last referenced by the TLAS builder.
pub(crate) struct BlasCacheEntry {
    pub(crate) accel: Accel,
    pub(crate) geometry: BlasGeometry,
    pub(crate) last_seen: u32,
}

impl BlasCacheEntry {
    pub(crate) fn new(gpu: &SharedGpu, geometry: BlasGeometry) -> Self {
        Self {
            accel: Accel::empty(gpu),
            geometry,
            last_seen: 0,
        }
    }
}
