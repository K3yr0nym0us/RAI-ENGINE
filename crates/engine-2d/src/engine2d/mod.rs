//! Motor 2D: host winit, ECS, fisica XY, player UI y renderer Ash.
//!
//! El binario `rai_engine_2d` entra por [`host::run`]. El modulo solo se
//! compila con la feature `engine2d`.

pub mod bundled_demo;
#[path = "config_2d/mod.rs"]
pub mod config_2d;
pub mod config_base;
pub mod config_compat;
pub mod config_shared;
pub mod ecs;
pub mod engine;
pub mod engine_command;
pub mod entity_save_meta;
pub mod gizmo;
pub mod hud_image_asset;
pub mod ipc;
pub mod mesh;
pub mod on_keep;
pub mod on_press;
pub mod screen_hud_image;
pub mod scripting;
pub mod spatial;
pub mod texture;
pub mod vulkan;

pub mod host;
