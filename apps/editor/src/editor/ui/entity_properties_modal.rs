//! Ventana nativa de propiedades de entidad.
//!
//! Toolbar, sección de física, selector de vista (transform / animaciones /
//! scripting / huesos / proyectil) y sus ventanas de diálogo. Los comandos
//! enviados al motor se construyen aquí.

mod animations;
mod common;
mod model_picker;
mod nested;
mod projectile;
mod scripting_tooltips;
mod tab_views;
mod texture_picker;
mod window;

#[cfg(test)]
mod tests;

pub(crate) use model_picker::model_picker_window;
pub(crate) use nested::{nested_editor_title, run_confirm_action, show_nested_editor};
pub(crate) use scripting_tooltips::{delete_tooltip, tooltip_name};
pub(crate) use window::show_in_window;
