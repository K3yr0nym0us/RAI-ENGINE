//! Contenido de la ventana nativa del generador de mundo.
//!
//! Configuración de terreno (tamaño, elementos y biomas), distribución de
//! blueprints por modelo y acciones de generación. Los comandos `world_gen_*`
//! los envía el propio editor.

mod blueprints;
mod common;
mod scatter_editor;
mod shape;
mod terrain;
mod textures;
mod window;

pub(crate) use scatter_editor::{scatter_editor_title, show_scatter_editor};
pub(crate) use textures::{
    biome_texture_name_for_host, is_surface_slot, remove_biome_texture, remove_scatter_model,
    show_texture_preview_in_window,
};
pub(crate) use window::show_in_window;
