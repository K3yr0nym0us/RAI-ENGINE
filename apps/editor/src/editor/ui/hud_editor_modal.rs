//! Contenido de la ventana nativa del editor de HUD.
//!
//! Nombre del HUD editable y zona única de alta de elementos (la ventana
//! grande ya no lista los elementos creados: estos se configuran desde la
//! mini-modal al clic derecho o tras el alta). Submodales para elegir
//! fuente/imagen o confirmar borrados. La vista usa el catálogo compartido
//! de componentes UI.

mod creation;
mod labels;
mod mini_editor;
mod property_rows;
#[cfg(test)]
mod tests;
mod window;

pub(crate) use labels::element_mini_title;
pub(crate) use window::{show_element_mini_in_window, show_in_window};
