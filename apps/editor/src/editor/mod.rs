//! Editor egui de RAI-ENGINE.
//!
//! Comparte crate y `SharedGpu` con los motores (Ash/Vulkan). El launcher nativo
//! es el proceso principal; el editor se ejecuta como proceso hijo.

mod app;
mod assets;
pub(crate) mod assistant;
pub(crate) mod background_tasks;
pub(crate) mod blueprint_inheritance;
mod cli;
#[cfg(test)]
mod command_audit_tests;
mod context;
pub(crate) mod control_bindings;
pub(crate) mod crash_handler;
pub(crate) mod diagnostics;
mod entity_properties;
mod git;
pub(crate) mod glb_export;
pub(crate) mod hud_editor;
mod i18n;
mod library_import;
pub(crate) mod mcp;
mod modal_window;
pub(crate) mod model_split;
pub(crate) mod model_thumbnails;
pub(crate) mod piece_animation;
pub(crate) mod plugin_runtime;
pub(crate) mod plugin_ui_modal;
pub(crate) mod plugins;
mod process;
mod project_state;
mod render;
pub(crate) mod retarget;
mod save;
mod save_open;
mod scenes;
pub(crate) mod screen_preview;
pub(crate) mod script_editors;
mod shape_edges;
mod socket_config;
pub(crate) mod texture_upscale;
mod theme;
mod ui;
mod ui_scope;
mod ui_screens;
mod user_event;
pub(crate) mod user_textures;
pub(crate) mod visual_script;
mod vulkan_debug;
mod world;
pub(crate) mod worldgen;

pub mod host;
