//! Frame 3D: raster (sombras, forward, probes, TAA, SSR, denoise), reflejos RT o BVH, gizmo y HUD.
//! El `unsafe` de este archivo es FFI de Vulkan (pipelines, descriptores y barreras).

pub(super) use ash::vk;
pub(super) use gpu_allocator::MemoryLocation;

pub(super) use crate::engine3d::bvh::RtMaterialGpu;
pub(super) use crate::engine3d::config_3d::shadow_cascades::MAX_SHADOW_CASCADES;
pub(super) use crate::engine3d::config_3d::world_bounds::SkyUniform;
pub(super) use crate::engine3d::engine::types::{SCENE_UBO_BYTES, SceneUniforms};

pub(super) use super::accel::{self, BlasInput, TlasInstance, TlasSlot};
pub(super) use super::error::{VulkanError, vk_error};
pub(super) use super::select::align_up;
pub(super) use crate::engine3d::vulkan::gpu::{FrameTarget, GpuBuffer, GpuImage, SharedGpu};
pub(super) use crate::engine3d::vulkan::gpu::{
    GraphicsPipelineDesc, alloc_set, alpha_blend_attachment, binding, create_graphics_pipeline,
    pipeline_layout, pipeline_layout_stages, sampler, set_layout, shader, write_acceleration,
    write_combined, write_storage, write_storage_image, write_uniform,
};

pub mod commands;
pub mod forward;
pub mod gbuffer;
pub mod layouts;
pub mod particles;
pub mod pipelines;
pub mod point_shadow;
pub mod present;
pub mod reflections;
pub mod rt;
pub mod shadow;
pub mod targets;
pub mod thumbnail;
pub mod volumetric;

mod renderer;
mod support;
#[cfg(test)]
mod tests;
mod types;

pub(super) use self::commands::*;
pub(super) use self::gbuffer::{GbufferMask, GbufferPipeSet};
pub(super) use self::pipelines::*;
pub(super) use self::targets::*;
pub use self::thumbnail::ThumbnailOutcome;

pub use self::renderer::{DescriptorSets, FrameRenderer, Pipes};
pub(crate) use self::renderer::{
    encode_linear_rgba8_to_srgb_in_place, encode_linear_rgba8_to_srgb_keep_alpha,
};
pub(super) use self::support::*;
pub(super) use self::types::{BlasCacheEntry, BlasGeometry};
pub use self::types::{
    FrameInput, GizmoBatch, MeshBatch, ParticleBatch, ParticleCamera, PointLightGpu,
    PointLightsUniform, ProbeCapture, RtBatch, ShadowDraw, SkinnedBatch, SkinnedShadowDraw,
};
