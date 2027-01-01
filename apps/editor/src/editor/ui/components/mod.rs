//! Catálogo de UI del editor egui.
//!
//! **Lee este módulo antes de pintar una vista nueva.** El look del editor no
//! sale de `egui::Button` / `Slider` / `Checkbox` / `CollapsingHeader` / `ui.heading`:
//! sale de estas funciones y de `crate::editor::theme`.
//!
//! Import recomendado:
//! ```ignore
//! use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
//! use crate::editor::theme;
//! use egui_phosphor::regular as icons;
//! ```
//!
//! # Qué usar
//!
//! | Necesitas | Usa | Nunca |
//! |-----------|-----|--------|
//! | Botón de modal (crear, aplicar, cancelar, borrar) | [`modal_button`] / [`modal_button_bold`] + [`ModalButtonStyle`] | `egui::Button`, `ui.button` |
//! | Botón ancho de sidebar | [`wide_button_click_sized`] | `egui::Button` |
//! | Botón ancho sólido (relleno) | [`wide_button_solid_sized`] / [`wide_button_solid_bold_sized`] | `egui::Button` relleno a mano |
//! | Botón de icono 30×30 | [`small_icon_button_click`] | `egui::Button` |
//! | Botón de icono sólido | [`solid_icon_button_click`] | `egui::Button` relleno a mano |
//! | Icono de fila (escenas, assets) | [`icon_action`] / [`icon_action_response`] si el tooltip deshabilitado manda; [`icon_action_with_glyph_size`] si el glifo debe ir a la par del texto sin encoger la caja | `egui::Button` |
//! | Pastilla / tier (Low/Med/High) | [`pill_button_click`] / [`tier_row_choice`] | `RadioButton`, `SelectableLabel` |
//! | Interruptor on/off | [`switch_value`] / [`switch_value_sized`] | `egui::Checkbox` |
//! | Casilla con etiqueta | [`check_value`] / [`check_value_hints`] (tooltips separados caja/texto) | `egui::Checkbox` |
//! | Toggle cuadrado con icono | [`icon_toggle_value`] | `egui::Button` |
//! | Slider | [`range_slider`] / [`range_slider_no_tooltip`] + [`range_end_labels`] | `egui::Slider` |
//! | Comparador antes/después de imágenes | [`split_image_compare`] (divisor vertical arrastrable, estado `fraction` del llamador) | Dos `Image` lado a lado pintadas a mano |
//! | Combo de texto / FPS / rutas | [`combo_text`] / [`combo_u32_labeled`] / [`combo_string`] | `egui::ComboBox` suelto |
//! | Campo de texto | [`text_field`] / [`text_field_sized`] | `TextEdit` crudo |
//! | Caja de texto de varias líneas | [`text_area`] | `TextEdit::multiline` crudo |
//! | Campo numérico (draft) | [`number_input`] + [`NumberDraft`] | `DragValue`, `Slider` |
//! | Campo numérico con stepper (draft) | [`number_input_stepper`] / [`number_input_stepper_text`] (texto plano) | `DragValue`, `TextEdit` pelado |
//! | Grupo de eje (input-group) | [`axis_number_input`] | etiqueta + stepper pintados a mano |
//! | Select (valor + lista + cambio) | [`select_index`] | `egui::ComboBox` ad hoc en la vista |
//! | Select/combo de una línea truncada (filas densas de ancho fijo) | [`select_index_truncated`] / [`combo_string_truncated`] | variantes sin truncar (el texto envuelve y desborda la fila) |
//! | Título / cuerpo de modal | [`modal_title`] / [`body_text`] | `ui.heading`, `ui.colored_label` |
//! | Texto de error / aviso | [`danger_text`] | `ui.colored_label` |
//! | Caption / nota / hint | [`caption`] / [`note`] / [`hint`] / [`tiny`] / [`label_value`] | `RichText` ad-hoc |
//! | Marco de modal nativa | [`modal_panel`] | `Frame` con colores inventados |
//! | Pestaña de modal | [`modal_tab`] | `egui::Button` subrayado a mano |
//! | Acordeón de sidebar | [`accordion_item`] + [`accordion_header`] | `CollapsingHeader` |
//! | Fila de lista (nombre + acciones de icono) | [`list_row`] | `Frame` con borde a mano |
//! | Fila de tarjetas de distinta altura | [`top_row`] | `ui.horizontal` (escalera) |
//! | Tarjeta de herramienta | [`tool_card_click`] | `egui::Button` grande |
//! | Aviso sobre el viewport | [`viewport_notification`] | una ventana flotante de egui |
//! | Carga del motor (logo giratorio + texto en ola) | [`loading_indicator`] | `egui::Spinner` + texto |
//! | Aviso flotante animado | [`floating_toast`] + [`ToastKind`] | `ui.label` de estado |
//! | Toast de tarea en segundo plano (cabecera, mensaje y barra de progreso) | [`task_toast`] + [`TaskToast`] / [`TaskToastStatus`] | tarjeta o barra pintada a mano en la vista |
//! | Idioma | [`language_combo`] | botón o `ComboBox` genérico |
//! | Cubo isométrico con 12 aristas clicables (redondeo) | [`cube_edge_diagram`] | Diagrama pintado a mano en la vista |
//! | Miniatura de textura seleccionable | [`texture_tile`] | `ImageButton` |
//! | Línea de tiempo de keyframes por pieza (3D) | [`piece_timeline_sized`] + [`piece_timeline_height`] | painter de claves en la vista |
//! | Tarjeta de biblioteca (modelos, texturas) | [`asset_card`] | tarjeta pintada en la vista |
//! | Tarjeta que es solo una imagen con controles encima | [`image_card`] + [`image_card_action`] / [`image_card_row`] / [`overlay_icon_button`] / [`overlay_label`] / [`overlay_figure`] | controles pintados sobre una imagen en la vista |
//! | Color | `crate::editor::theme::*` | `Color32::from_rgb` nuevo |
//! | Icono | `egui_phosphor::regular` | emoji, FontAwesome, `egui::include_image` |
//!
//! # Dónde vive cada cosa
//!
//! - Controles: `editor/ui/widgets.rs` (reexportados aquí).
//! - Acordeón: `editor/ui/accordion.rs`.
//! - Draft numérico: `editor/ui/number_draft.rs`.
//! - Paleta: `editor/theme.rs`.
//! - Modal nativa (ventana winit): `editor/modal_window.rs` + `NativeModal`.
//! - Las modales internas están **prohibidas** (`egui::Modal`, `egui::Window`
//!   o `Area` como diálogo): confirmaciones y formularios pequeños van en
//!   `editor/ui/dialogs/`, cada uno en su ventana nativa.
//!
//! # Layout permitido de egui
//!
//! `horizontal`, `vertical`, `ScrollArea`, `Grid`, `CentralPanel`, `Ui::add_space`,
//! `separator` y painter para gizmos únicos. El widget visual no.
//! La composición espacial (qué caja va dónde, con qué ritmo y qué acción
//! manda) sigue la skill `egui-spatial-layout-design`
//! (`.opencode/skills/egui-spatial-layout-design/SKILL.md`): clasificar la
//! superficie, copiar el esqueleto de una vista de referencia del §0 y
//! autoauditar el diff (§10) antes de entregar. Esa skill manda sobre
//! cualquier ejemplo genérico de egui que use `ui.button`, `ui.heading`
//! o `DragValue`.

// Reexportes del catálogo: el uso vive en las vistas, no en este módulo.
#![allow(unused_imports)]

pub use super::number_draft::{NumberDraft, format_number};
pub use super::widgets::*;

pub use super::accordion::{header as accordion_header, item as accordion_item};
