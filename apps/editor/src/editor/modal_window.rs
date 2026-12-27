//! Ventana nativa winit independiente para las modales del editor.
//!
//! Comparte el `SharedGpu` del editor (mismo device) y crea su propia superficie.
//! Cada modal se dibuja en su propia ventana, fuera del viewport del motor; el
//! contenido vive en los módulos `ui::*_modal` y esta ventana solo aporta el
//! ciclo de vida y el render.
//! No hay modales internas: todo diálogo usa una de estas ventanas.

mod kinds;
mod layout;
mod window;
mod work_area;

pub(crate) use kinds::{ConfirmSource, FormDialog, NativeModal};
pub(crate) use layout::tooltip_slot_kind;
pub(crate) use window::ModalWindow;

#[cfg(test)]
mod tests;
