//! RAI-AGENT mascot, chat speech bubble and settings window.
//!
//! The assistant floats over the editor as a pet: only the mascot is visible
//! until it is clicked, then a tailed speech bubble opens next to it. A small
//! round gear on the mascot artwork's bottom-right edge opens the settings window
//! (OpenCode Go connection and account login). This mirrors
//! the old Electron overlay (mascot + speech bubble + thinking dots) with the
//! editor theme. The bubble is an [`egui::Area`] that follows the draggable
//! mascot; the settings are a native window (`NativeModal`). Conversation
//! state, the backend boundary and the command catalog live in
//! `crate::editor::assistant`.

mod bubble;
mod pet;
mod settings;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use self::pet::show;
pub(crate) use self::settings::{close_settings, show_settings_in_window};
