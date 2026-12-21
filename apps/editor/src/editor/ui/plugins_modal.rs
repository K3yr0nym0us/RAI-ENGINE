//! Contenido de la ventana nativa del catálogo de plugins.
//!
//! Tarjetas cuadradas de 200 px con icono 88 px, badge de versión y tamaño,
//! acciones de instalación con barra de progreso y tarjetas «Coming soon».

mod layout;
mod render;

#[cfg(test)]
mod tests;

pub(crate) use layout::*;
pub(crate) use render::show_in_window;
