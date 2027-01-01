//! Implementación de los controles visuales del editor.
//!
//! **No copies estos estilos a mano ni uses `egui::Button` / `Slider` / `Checkbox`.**
//! El índice de qué función usar está en `crate::components`.
//! Los botones anchos se pintan a mano para centrar icono + texto, como Bootstrap
//! `.btn` (egui alinea a la izquierda cuando el botón se estira).
//!
//! Cada componente vive en su propio subarchivo; este módulo solo declara y
//! reexporta para conservar la API `crate::widgets::*`.

pub mod asset_card;
pub mod button;
pub mod color;
pub mod combo;
pub mod cube_edge_diagram;
pub mod icon_action;
pub mod image_card;
pub mod image_compare;
pub mod language;
pub mod layout;
pub mod list_row;
pub mod loading_indicator;
pub mod menu;
pub mod modal_button;
pub mod modal_frame;
pub mod modal_tab;
pub mod notification;
pub mod number_input;
pub mod piece_timeline;
pub mod project_tile;
pub mod range_slider;
pub mod select;
pub mod task_toast;
pub mod text;
pub mod text_area;
pub mod text_field;
pub mod texture_tile;
pub mod toggle;
pub mod tool_card;

pub use asset_card::*;
pub use button::*;
pub use color::*;
pub use combo::*;
pub use cube_edge_diagram::*;
pub use icon_action::*;
pub use image_card::*;
pub use image_compare::split_image_compare;
pub use language::*;
pub use layout::*;
pub use list_row::*;
pub use loading_indicator::*;
pub use menu::*;
pub use modal_button::*;
pub use modal_frame::*;
pub use modal_tab::*;
pub use notification::*;
pub use number_input::*;
pub use piece_timeline::*;
pub use project_tile::*;
pub use range_slider::*;
pub use select::*;
pub use task_toast::*;
pub use text::*;
pub use text_area::*;
pub use text_field::*;
pub use texture_tile::*;
pub use toggle::*;
pub use tool_card::*;
