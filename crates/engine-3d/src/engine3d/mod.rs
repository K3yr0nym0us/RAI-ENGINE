//! Módulos del motor 3D.
//!
//! Los `#[path]` agrupan los módulos por carpeta (`config_3d/`, `engine/`,
//! `config_compat/`) sin duplicar ficheros de módulo.

pub mod assets;
pub mod background;
pub mod bvh;
pub mod ecs;
pub mod engine_command;
pub mod entity_save_meta;
pub mod export;
pub mod gizmo;
pub mod hud_image_asset;
pub mod ipc;
pub mod merge;
pub mod mesh;
pub mod particles;
pub mod platform;
pub mod probe_registry;
pub mod save_entity_3d;
pub mod screen_hud_image;
pub mod scripting;
pub mod texture;
pub mod vulkan;
pub mod water;

#[path = "config_3d/mod.rs"]
pub mod config_3d;
pub use config_3d::character_anchor::PLAY_CHARACTER_CAMERA_CLIP_RADIUS;
pub use config_3d::directional_light::{SHADOW_DARKNESS_MAX, SHADOW_DARKNESS_MIN};
pub use config_3d::model_lod::{
    DEFAULT_MODEL_LOD_ENABLED, DEFAULT_MODEL_LOD1_DISTANCE_M, DEFAULT_MODEL_LOD2_DISTANCE_M,
    billboard_distance,
};
pub use config_3d::world_bounds::{
    MAX_WORLD_FACE_3D, MAX_WORLD_RADIUS_3D, MIN_WORLD_FACE_3D, MIN_WORLD_RADIUS_3D,
};
pub use config_3d::world_bounds::{MAX_WORLD_HEIGHT_3D, MIN_WORLD_HEIGHT_3D};
pub use entity_save_meta::is_demo_entity_path;
pub mod config_base;
#[path = "config_compat/mod.rs"]
pub mod config_compat;
pub mod config_shared;
#[path = "engine/mod.rs"]
pub mod engine;
#[cfg(test)]
#[path = "shadow_audit_tests.rs"]
pub mod shadow_audit_tests;

pub mod host;
pub mod touch_controls;

#[cfg(target_os = "android")]
pub mod android_bootstrap;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    host::run_android(app);
}
