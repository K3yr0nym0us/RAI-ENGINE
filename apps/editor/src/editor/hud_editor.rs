//! Estado del editor de HUD (pantallas Player UI) en ventana nativa.
//!
//! Los elementos se leen del evento `player_ui_text_boxes_list` del motor y
//! todas las acciones se env�an como comandos del motor desde Rust.

mod commands;
mod parse;
#[cfg(test)]
mod tests;
mod types;

#[cfg(test)]
use commands::hud_element_props_command;
pub use commands::{
    HudEscapeAction, HudEscapeContext, add_from_asset, begin_edit, close_window, create_screen,
    delete_screen, end_edit, hud_edit_active, hud_escape_action, new_text_screen,
    object_draw_hint_text, open_add_text_with_font, rename, resolve_creation, set_props, set_style,
    toggle_draw,
};
pub use types::{
    HudEditorState, HudElement, HudElementKind, HudElements, HudElementsByScreen, HudNested,
    active_player_hud_elements, resolve_active_player_hud_elements, store_hud_elements,
};
