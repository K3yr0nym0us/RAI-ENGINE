//! Estado del sistema de partículas del lado del motor (CPU).
//!
//! Este módulo no toca Vulkan: solo lleva la lista de emisores activos, su contador de
//! ping-pong propio (`sim_step`, que SOLO avanza cuando el emisor realmente ejecuta su
//! kernel de simulación ese frame) y el acarreo fraccional de la tasa de emisión. Los
//! buffers GPU por emisor viven en `vulkan::frame::particles` (`ParticlePool`).
//!
//! F1 (slice vertical): fuego. Los demás materiales llegan en F2–F4 reutilizando esta
//! misma estructura.

pub mod fluid;
pub mod params;

mod config;
pub mod light;
mod state;
mod system;

pub use config::{
    DEMO_EMITTER_ID_BASE, EmitterConfig, FOG_DEMO_LABEL_Z, FOG_DEMO_POSITION, PARTICLE_DEMO_X,
    PARTICLE_DEMO_Z_STEP, PARTICLE_DEMO_Z0, ParticleDemoSlot, demo_emitter_id, is_demo_emitter_id,
    is_demo_showcase_pose, is_demo_showcase_wire, particle_demo_slots,
};
pub use light::{
    MAX_ACTIVE_POINT_LIGHTS, MAX_SHADOWED_POINT_LIGHTS, POINT_LIGHT_NEAR, POINT_SHADOW_FACES,
    POINT_SHADOW_MAP_SIZE, PointLightSource, SelectedPointLight, cube_face_basis,
    cube_face_view_proj, select_point_lights,
};
pub use params::{
    BILLBOARD_CAMERA, BILLBOARD_STRETCHED, BILLBOARD_VELOCITY, DEFAULT_SOFTNESS_M, EmitterParams,
    FOG_SOFTNESS_M, MIN_PARTICLES, MaterialKind, PushBuild, PushDraw, PushSim,
};
pub use system::{
    DEFAULT_MAX_PARTICLES_GLOBAL, Emitter, ParticleBatch, ParticleSystem, SUN_EMITTER_ID,
};

#[cfg(test)]
mod fire_tests;
#[cfg(test)]
mod tests;
