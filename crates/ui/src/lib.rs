//! UI egui compartida: temas, widgets y subida de texturas.

pub mod accordion;
pub mod i18n;
pub mod number_draft;
pub mod overlay;
pub mod textures;
pub mod theme;
pub mod widgets;

pub mod components {
    pub use crate::accordion::{header as accordion_header, item as accordion_item};
    pub use crate::number_draft::{NumberDraft, format_number};
    pub use crate::widgets::*;
}
