//! Vulkan crudo (Ash) del motor 3D.
//!
//! El núcleo (contexto, swapchain, buffers, imágenes, selección de formato) ya no está aquí: vive
//! en `rai_engine_vulkan` y se comparte con el motor 2D. Estos alias de módulo mantienen
//! vivas las rutas `super::gpu::…`, `super::error::…` y `super::select::…` que usan `frame.rs` y
//! `accel.rs`, así que la extracción no obligó a reescribir el renderer.
//!
//! Lo que sí se queda en el crate: `frame.rs` (raster + G-buffer + MSAA + TAA + SSR + sondas +
//! sombras) y `accel.rs` (BLAS/TLAS), que son específicos de la escena 3D.
//!
//! El `unsafe` de este módulo es FFI de Vulkan: ash expone handles cuyo orden de destrucción lo
//! marca la especificación (buffer → device → instance → entry) y esos tipos no implementan
//! `Drop`.

pub mod accel;
pub mod frame;

pub mod error {
    pub use rai_engine_vulkan::error::*;
}

pub mod gpu {
    pub use rai_engine_vulkan::gpu::*;
}

pub mod select {
    pub use rai_engine_vulkan::select::*;
}

pub use frame::{
    FrameInput, FrameRenderer, GizmoBatch, MeshBatch, ParticleBatch, ParticleCamera, ProbeCapture,
    RtBatch, SkinnedBatch, ThumbnailOutcome,
};

pub use rai_engine_vulkan::{
    FrameAcquire, FrameTarget, GpuBuffer, GpuImage, SharedGpu, VulkanError, VulkanOptions,
};
