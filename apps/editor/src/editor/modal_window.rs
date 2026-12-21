//! Ventana nativa winit independiente para las modales del editor.
//!
//! Comparte el `SharedGpu` del editor (mismo device) y crea su propia superficie.
//! Cada modal se dibuja en su propia ventana, fuera del viewport del motor; el
//! contenido vive en los módulos `ui::*_modal` y esta ventana solo aporta el
//! ciclo de vida y el render. El editor de emisores no usa esta ventana: es una
//! modal egui dentro del viewport principal (ver `ui::particles_config_modal`).

mod kinds;
mod layout;
mod window;

pub(crate) use kinds::NativeModal;
pub(crate) use layout::tooltip_slot_kind;
pub(crate) use window::ModalWindow;

#[cfg(test)]
mod tests;
