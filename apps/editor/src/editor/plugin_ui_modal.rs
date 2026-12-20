//! State for a host-managed plugin UI modal (ui-modal capability).
//!
//! The loaded plugin library is kept alive for the whole modal lifetime: the
//! plugin owns the modal state, so unloading/reloading between events would
//! wipe it and leak/free the library on every interaction.

use std::collections::HashMap;
use std::path::Path;

use rai_plugin_host::LoadedUiModalPlugin;
use serde_json::{Value, json};

/// Default inner width for plugin modals when the descriptor does not ask for
/// one (matches the native window default in `modal_window.rs`).
pub const DEFAULT_CONTENT_WIDTH: f32 = 520.0;
/// Minimum inner width accepted from a descriptor/response.
pub const MIN_CONTENT_WIDTH: f32 = 320.0;
/// Maximum inner width accepted from a descriptor/response.
pub const MAX_CONTENT_WIDTH: f32 = 1600.0;

/// Persistent draft for a `number_input` node so typing survives frames until
/// the stepper commits on blur/Enter.
#[derive(Debug, Clone)]
pub struct NumberFieldState {
    pub value: f64,
    pub text: String,
}

pub struct PluginUiModalState {
    /// Whether the modal should be open.
    pub open: bool,
    /// Plugin id owning the active modal.
    pub plugin_id: String,
    /// Plugin display name (for window title fallback).
    pub plugin_name: String,
    /// Library path used to load/call the plugin.
    pub library_path: String,
    /// Modal id inside the plugin.
    pub modal_id: String,
    /// Window title.
    pub title: String,
    /// Last JSON view returned by the plugin.
    pub body_json: String,
    /// Last error shown to the user.
    pub error: Option<String>,
    /// Preferred inner window width.
    pub content_width: f32,
    /// Measured content height for dynamic sizing.
    pub content_height: f32,
    /// Whether the modal descriptor requests a resizable window.
    pub resizable: bool,
    /// Persistent drafts for numeric steppers, keyed by node path.
    pub number_drafts: HashMap<String, NumberFieldState>,
    /// Loaded plugin (state + function table); dropped when the modal closes.
    plugin: Option<LoadedUiModalPlugin>,
}

impl Default for PluginUiModalState {
    fn default() -> Self {
        Self {
            open: false,
            plugin_id: String::new(),
            plugin_name: String::new(),
            library_path: String::new(),
            modal_id: String::new(),
            title: String::new(),
            body_json: String::new(),
            error: None,
            content_width: DEFAULT_CONTENT_WIDTH,
            content_height: 120.0,
            resizable: false,
            number_drafts: HashMap::new(),
            plugin: None,
        }
    }
}

impl PluginUiModalState {
    /// Drops every field, including the loaded plugin library.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Notifies the plugin (best effort) and closes the modal.
    pub fn close(&mut self) {
        if let Some(plugin) = self.plugin.take() {
            let _ = plugin.event(&self.modal_id, "close", "{}");
        }
        self.reset();
    }

    /// Loads the plugin and opens its first (or selected) modal.
    ///
    /// # Errors
    /// Returns a readable error for missing symbols, ABI mismatches, a plugin
    /// without the UI-modal capability, an unknown modal id or a failed initial
    /// event.
    pub fn open_modal(library_path: &Path, requested_modal: Option<&str>) -> Result<Self, String> {
        let plugin = LoadedUiModalPlugin::load(library_path)?;
        let modals = plugin.modals();
        let modal = match requested_modal {
            Some(requested) => modals
                .iter()
                .find(|modal| modal.id == requested)
                .ok_or_else(|| {
                    format!("plugin {} has no modal named {requested}", plugin.plugin_id)
                })?,
            None => modals
                .first()
                .ok_or_else(|| format!("plugin {} declares no modals", plugin.plugin_id))?,
        };
        let initial = match plugin.event(&modal.id, "open", "{}") {
            Ok(response) => response,
            Err(_) => plugin.event(&modal.id, "render", "{}")?,
        };
        let mut state = Self {
            open: true,
            plugin_id: plugin.plugin_id.clone(),
            plugin_name: plugin.plugin_name.clone(),
            library_path: library_path.to_string_lossy().into_owned(),
            modal_id: modal.id.clone(),
            title: modal.title.clone(),
            body_json: String::new(),
            error: None,
            content_width: if modal.width == 0 {
                DEFAULT_CONTENT_WIDTH
            } else {
                (modal.width as f32).clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH)
            },
            content_height: (modal.height as f32).max(120.0),
            resizable: modal.resizable,
            number_drafts: HashMap::new(),
            plugin: Some(plugin),
        };
        state.apply_response(&initial);
        Ok(state)
    }

    /// Sends an event to the active plugin modal.
    ///
    /// # Errors
    /// Returns a readable error when no plugin is loaded or the plugin reports
    /// an error.
    pub fn send_event(&mut self, event: &str, payload_json: &str) -> Result<String, String> {
        let plugin = self
            .plugin
            .as_ref()
            .ok_or_else(|| "plugin modal is not loaded".to_string())?;
        plugin.event(&self.modal_id, event, payload_json)
    }

    /// Sends an interaction action and applies the plugin's updated view.
    pub fn send_action(&mut self, payload: &Value) {
        match self.send_event("action", &payload.to_string()) {
            Ok(response) => self.apply_response(&response),
            Err(error) => self.error = Some(error),
        }
    }

    /// Applies a JSON view response from the plugin.
    pub fn apply_response(&mut self, raw: &str) {
        let parsed: Value = match serde_json::from_str(raw) {
            Ok(parsed) => parsed,
            Err(_) => {
                self.error = Some("plugin returned invalid modal JSON".to_string());
                return;
            }
        };
        // Legacy body-only response: a top-level array.
        if parsed.is_array() {
            self.body_json = raw.to_string();
            self.error = None;
            return;
        }
        let Some(object) = parsed.as_object() else {
            self.error = Some("plugin returned an invalid modal response".to_string());
            return;
        };
        if object.get("close").and_then(Value::as_bool) == Some(true) {
            self.reset();
            return;
        }
        if let Some(title) = object.get("title").and_then(Value::as_str) {
            self.title = title.to_string();
        }
        if let Some(width) = object.get("width").and_then(Value::as_f64)
            && width.is_finite()
        {
            self.content_width = (width as f32).clamp(MIN_CONTENT_WIDTH, MAX_CONTENT_WIDTH);
        }
        if let Some(error) = object.get("error").and_then(Value::as_str) {
            self.error = Some(error.to_string());
        } else if object.get("error").is_some_and(Value::is_null) || !object.contains_key("error") {
            self.error = None;
        }
        if object.contains_key("body") {
            self.body_json = raw.to_string();
        }
    }
}

/// Loads the plugin, opens its first modal and returns initial state.
///
/// # Errors
/// Returns a readable error when the plugin cannot be loaded or has no modals.
pub fn open_first_modal(library_path: &Path) -> Result<PluginUiModalState, String> {
    PluginUiModalState::open_modal(library_path, None)
}

/// Builds the JSON payload sent to the plugin for an interaction action.
#[must_use]
pub fn action_payload(action: &str, id: &str, value: Option<Value>) -> Value {
    match value {
        Some(value) => json!({ "action": action, "id": id, "value": value }),
        None => json!({ "action": action, "id": id }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_response_updates_title_width_and_body() {
        let mut state = PluginUiModalState {
            open: true,
            ..Default::default()
        };
        state.apply_response(
            r#"{"title":"New title","width":900,"body":[{"type":"text","text":"Hi"}]}"#,
        );
        assert_eq!(state.title, "New title");
        assert_eq!(state.content_width, 900.0);
        assert!(state.body_json.contains("\"body\""));
        assert!(state.error.is_none());
    }

    #[test]
    fn apply_response_closes_and_clears_state() {
        let mut state = PluginUiModalState {
            open: true,
            modal_id: "main".to_string(),
            ..Default::default()
        };
        state.apply_response(r#"{"close":true}"#);
        assert!(!state.open);
        assert!(state.modal_id.is_empty());
    }

    #[test]
    fn apply_response_clamps_width_and_reports_errors() {
        let mut state = PluginUiModalState::default();
        state.apply_response(r#"{"width":99999,"error":"boom"}"#);
        assert_eq!(state.content_width, MAX_CONTENT_WIDTH);
        assert_eq!(state.error.as_deref(), Some("boom"));
        state.apply_response(r#"{"body":[]}"#);
        assert!(state.error.is_none());
    }

    #[test]
    fn apply_response_accepts_legacy_array_body() {
        let mut state = PluginUiModalState {
            error: Some("old".to_string()),
            ..Default::default()
        };
        state.apply_response(r#"[{"type":"text","text":"Hi"}]"#);
        assert_eq!(state.body_json, r#"[{"type":"text","text":"Hi"}]"#);
        assert!(state.error.is_none());
    }

    #[test]
    fn apply_response_reports_malformed_json() {
        let mut state = PluginUiModalState::default();
        state.apply_response("not json");
        assert!(state.error.is_some());
    }

    #[test]
    fn action_payload_includes_value_only_for_changes() {
        assert_eq!(
            action_payload("click", "save", None),
            json!({"action":"click","id":"save"})
        );
        assert_eq!(
            action_payload("change", "enabled", Some(json!(true))),
            json!({"action":"change","id":"enabled","value":true})
        );
    }
}
