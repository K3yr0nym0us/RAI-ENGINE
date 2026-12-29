//! Contenido de la ventana nativa del generador de mundo.
//!
//! Configuración de terreno (tamaño, elementos y biomas), distribución de
//! blueprints por modelo y acciones de generación. Los comandos `world_gen_*`
//! los envía el propio editor.

mod blueprints;
mod common;
mod footstep_editor;
mod scatter_editor;
mod shape;
mod terrain;
mod textures;
mod window;

pub(crate) use footstep_editor::{footstep_editor_title, show_footstep_editor};
pub(crate) use scatter_editor::{scatter_editor_title, show_scatter_editor};
pub(crate) use textures::{
    apply_biome_texture_choice, biome_texture_name_for_host, remove_scatter_model,
    show_texture_preview_in_window,
};
pub(crate) use window::show_in_window;
