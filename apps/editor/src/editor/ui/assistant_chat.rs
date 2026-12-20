//! RAI-AGENT mascot, chat speech bubble and settings popup.
//!
//! The assistant floats over the editor as a pet: only the mascot is visible
//! until it is clicked, then a tailed speech bubble opens next to it. A small
//! round gear on the mascot artwork's bottom-right edge opens the settings popup
//! (model, OpenCode Go connection, login and server lifecycle). This mirrors
//! the old Electron overlay (mascot + speech bubble + thinking dots) with the
//! editor theme. The bubble and popup are [`egui::Area`]s, not modal windows,
//! so they float over the editor and follow the draggable mascot. Conversation
//! state, the backend boundary and the command catalog live in
//! `crate::editor::assistant`.

mod bubble;
mod pet;
mod settings;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use self::pet::show;
