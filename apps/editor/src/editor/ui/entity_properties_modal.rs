//! Ventana nativa de propiedades de entidad.
//!
//! Toolbar, sección de física, selector de vista (transform / animaciones /
//! scripting / huesos / proyectil) y diálogo de confirmación. Los comandos
//! enviados al motor se construyen aquí.

mod animations;
mod common;
mod model_picker;
mod nested;
mod projectile;
mod scripting_tooltips;
mod tab_views;
mod window;

#[cfg(test)]
mod tests;

pub(crate) use model_picker::model_picker_window;
pub(crate) use window::show_in_window;
