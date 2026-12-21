//! Renderer Vulkan del 2D (fase 5): escena instanciada a un objetivo fuera de pantalla, blit al
//! swapchain, rejilla/colisiones y gizmo.
//!
//! Es la traducción del `render()` wgpu a Ash. La lógica de qué se dibuja (culling, orden, flags,
//! UVs, rejilla, colisiones, gizmo) se calcula fuera, en `engine/vulkan_render.rs`, y llega aquí
//! como datos CPU; este módulo solo se ocupa de Vulkan.
//!
//! Orden del frame, calcado del camino wgpu ya validado:
//! 1. pase de escena en `SceneTargets` (color+depth, `load CLEAR`) con el pipeline instanciado;
//! 2. la imagen de color pasa a `GENERAL` y se muestrea;
//! 3. un único `begin_rendering` en el swapchain: blit fullscreen + rejilla + colisiones + gizmo.
//!    Al ser un solo pase sobre la misma imagen no hace falta dependencia entre ellos (el fallo de
//!    los `begin_rendering` consecutivos que documentó el CSM).

use ash::vk;
use rai_engine_core::player_ui::grid::NDC_SCREEN_UNIFORM;
use rai_engine_core::player_ui::ndc_draw::NdcVertex;
use rai_engine_vulkan::{GpuBuffer, GpuImage, SharedGpu};

use crate::engine2d::engine::types::SceneUniforms;
use crate::engine2d::mesh::{InstanceData, Mesh};

use super::targets::SceneTargets;

mod frame;
mod init;
mod resources;
mod support;

const ATLAS_SIZE: u32 = 4096;
const ATLAS_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;

/// Uniformes NDC compartidos por la rejilla de pantalla y todos los overlays de Player UI:
/// `view_proj` + `model` identidad + `flags` (-1,-1,0,0). Los dos `NDC_IDENTITY` que usaba wgpu
/// eran idénticos a `NDC_SCREEN_UNIFORM`, así que aquí se usa uno solo.
const NDC_UNIFORM: [[f32; 4]; 9] = NDC_SCREEN_UNIFORM;

/// Un batch de rejilla: uniformes + vértices de línea.
pub struct GridBatch<'a> {
    pub uniforms: [[f32; 4]; 9],
    pub vertices: &'a [NdcVertex],
}

/// El gizmo usa los ejes estáticos del renderer; el frame solo aporta sus uniformes.
pub struct GizmoBatch {
    pub uniforms: [[f32; 4]; 9],
}

/// Overlays NDC de Player UI. Todo lo que va aquí ya está en espacio de pantalla.
pub struct NdcOverlay<'a> {
    /// Rejilla de edición de UI (líneas, `LINE_LIST`).
    pub screen_grid: &'a [NdcVertex],
    /// Overlay de dibujo de objetos (triángulos).
    pub object: &'a [NdcVertex],
    /// Marco de selección de cuadros de texto (triángulos).
    pub text: &'a [NdcVertex],
    /// Cursor de edición de texto (triángulos).
    pub caret: &'a [NdcVertex],
}

/// Glyphs HUD instanciados sobre el quad unitario (`screen_hud_pipeline`).
pub struct HudBatch<'a> {
    pub instances: &'a [InstanceData],
    pub quad: &'a Mesh,
}

/// Datos CPU de un frame. Se construyen en `render_vulkan` desde el `State`, sin depender de wgpu.
pub struct FrameInput<'a> {
    pub clear: [f32; 4],
    pub scene_uniforms: &'a SceneUniforms,
    pub use_2d_pipeline: bool,
    pub batches: &'a [(usize, Vec<InstanceData>)],
    pub meshes: &'a [Mesh],
    pub grid: Option<GridBatch<'a>>,
    pub collision: &'a [NdcVertex],
    /// Cruces y líneas de construcción de la herramienta activa (mundo, mismo pass que la rejilla).
    pub tool_overlay: &'a [NdcVertex],
    pub gizmo: Option<GizmoBatch>,
    pub ui: NdcOverlay<'a>,
    pub hud: Option<HudBatch<'a>>,
}

struct VkMesh {
    vertex: GpuBuffer,
    index: GpuBuffer,
    index_count: u32,
}

/// Imagen del atlas compartida por todos los sprites (set 1).
struct Atlas {
    image: GpuImage,
}

pub struct Renderer {
    gpu: SharedGpu,
    scene: SceneTargets,
    atlas: Atlas,
    /// Atlas de glyphs/UI de pantalla (espejo del atlas wgpu de `ScreenHudAtlas`).
    hud_atlas: Atlas,
    meshes: Vec<VkMesh>,
    /// Firma del último contenido subido; `None` hasta la primera subida.
    mesh_signature: Option<support::MeshSignature>,
    hud_quad: Option<VkMesh>,
    hud_quad_signature: Option<support::MeshSignature>,

    shaders: Vec<vk::ShaderModule>,
    sampler_atlas: vk::Sampler,
    sampler_blit: vk::Sampler,
    sampler_hud: vk::Sampler,

    set_layout_scene: vk::DescriptorSetLayout,
    set_layout_atlas: vk::DescriptorSetLayout,
    set_layout_line: vk::DescriptorSetLayout,
    set_layout_blit: vk::DescriptorSetLayout,
    layout_scene: vk::PipelineLayout,
    layout_line: vk::PipelineLayout,
    layout_blit: vk::PipelineLayout,
    layout_hud: vk::PipelineLayout,
    pool: vk::DescriptorPool,

    scene_sets: Vec<vk::DescriptorSet>,
    line_sets: Vec<vk::DescriptorSet>,
    gizmo_sets: Vec<vk::DescriptorSet>,
    ndc_sets: Vec<vk::DescriptorSet>,
    hud_scene_sets: Vec<vk::DescriptorSet>,
    atlas_set: vk::DescriptorSet,
    hud_atlas_set: vk::DescriptorSet,
    blit_set: vk::DescriptorSet,

    scene_uniforms: Vec<GpuBuffer>,
    line_uniforms: Vec<GpuBuffer>,
    gizmo_uniforms: Vec<GpuBuffer>,
    ndc_uniforms: Vec<GpuBuffer>,
    hud_scene_uniforms: Vec<GpuBuffer>,
    instance_buffers: Vec<GpuBuffer>,
    line_buffers: Vec<GpuBuffer>,
    ndc_line_buffers: Vec<GpuBuffer>,
    ndc_tri_buffers: Vec<GpuBuffer>,
    hud_instance_buffers: Vec<GpuBuffer>,
    gizmo_vertices: GpuBuffer,
    gizmo_vertex_count: u32,

    pipe_scene_opaque: vk::Pipeline,
    pipe_scene_2d: vk::Pipeline,
    pipe_blit: vk::Pipeline,
    pipe_line: vk::Pipeline,
    pipe_gizmo: vk::Pipeline,
    pipe_hud: vk::Pipeline,
}
