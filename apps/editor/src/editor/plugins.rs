//! Estado de la ventana nativa del catálogo de plugins.
//!
//! El catálogo y la UI viven en Rust; las operaciones de instalación y conexión
//! se ejecutan en `plugin_runtime`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::plugin_runtime as runtime;
pub use rai_plugin_api::{CATALOG, PluginCatalogEntry};

#[derive(Debug, Clone, Default)]
pub struct PluginsState {
    pub installed: BTreeMap<String, Value>,
    // The catalog card has no Enabled switch (Run/Uninstall only), so the
    // `enabled` list is not mirrored here; the `set_enabled` backend action
    // maintains it in state.json.
}

impl PluginsState {
    pub fn from_value(value: &Value) -> Self {
        let installed = value
            .get("installed")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Self { installed }
    }

    pub fn is_installed(&self, id: &str) -> bool {
        self.installed.contains_key(id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct LlmStatus {
    #[allow(dead_code)]
    pub status: String,
    pub error: Option<String>,
    #[allow(dead_code)]
    pub enabled: bool,
    #[allow(dead_code)]
    pub installed: bool,
}

impl LlmStatus {
    pub fn from_value(value: &Value) -> Self {
        Self {
            status: value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("idle")
                .to_string(),
            error: value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string),
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            installed: value
                .get("installed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DownloadProgress {
    pub plugin_id: String,
    pub phase: String,
    pub overall_percent: u32,
    pub bytes_received: u64,
    pub bytes_total: u64,
}

impl DownloadProgress {
    pub fn from_value(value: &Value) -> Self {
        Self {
            plugin_id: value
                .get("pluginId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            phase: value
                .get("phase")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            overall_percent: value
                .get("overallPercent")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                .round()
                .max(0.0) as u32,
            bytes_received: value
                .get("bytesOverallReceived")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            bytes_total: value
                .get("bytesOverallTotal")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }
    }
}

#[derive(Clone, Default)]
pub struct PluginsModalState {
    pub open: bool,
    pub plugins: PluginsState,
    pub llm: LlmStatus,
    pub progress: Option<DownloadProgress>,
    pub busy_id: Option<String>,
    pub cancelling: bool,
    pub error: Option<String>,
}

/// Lee el estado de plugins y del servidor directamente desde Rust.
pub fn request_snapshot(app: &mut EditorApp) {
    app.plugins_modal.plugins = PluginsState::from_value(&runtime::read_state());
    app.plugins_modal.llm = LlmStatus::from_value(&runtime::llm_snapshot_value());
}

/// Ejecuta una acción del modal 100 % en Rust (o en hilos propios del editor).
pub fn action(app: &mut EditorApp, action: &str, args: Value) {
    crate::editor::diagnostics::breadcrumb("plugins", format!("action {action}"));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        action_inner(app, action, args);
    }));
    if outcome.is_err() {
        crate::editor::diagnostics::breadcrumb("plugins", format!("action {action} panic caught"));
        app.push_log(
            format!("[Plugins] internal error in action {action}; see the crash log"),
            true,
        );
    }
}

fn action_inner(app: &mut EditorApp, action: &str, args: Value) {
    app.push_log(format!("[Plugins] acción {action}"), false);
    match action {
        "snapshot" => request_snapshot(app),
        "install" => {
            let id = args
                .get("plugin_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            runtime::install_async(app, &id, false);
        }
        "uninstall" => {
            let id = args
                .get("plugin_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            runtime::install_async(app, &id, true);
        }
        "cancel" => {
            runtime::cancel_install();
            app.plugins_modal.cancelling = true;
        }
        "set_enabled" => {
            let id = args
                .get("plugin_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let enabled = args
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut state = runtime::read_state();
            if let Some(list) = state.get_mut("enabled").and_then(Value::as_array_mut) {
                if enabled {
                    if !list.iter().any(|value| value.as_str() == Some(id.as_str())) {
                        list.push(json!(id));
                    }
                } else {
                    list.retain(|value| value.as_str() != Some(id.as_str()));
                }
            }
            let _ = runtime::write_state(&state);
            apply_result(
                app,
                0,
                "set_enabled",
                &json!({
                    "plugins": runtime::read_state(),
                    "llm": runtime::llm_snapshot_value(),
                    "ok": true,
                }),
            );
        }
        // Assistant settings (bubble gear popup): HTTP work runs on workers.
        "assistant_bootstrap" => {
            app.assistant.settings_busy = true;
            runtime::run_action_async(app, "assistant_bootstrap", || {
                let settings = runtime::assistant_settings();
                match runtime::list_models() {
                    Ok(models) => Ok(json!({ "ok": true, "settings": settings, "models": models })),
                    Err(error) => Ok(json!({ "ok": false, "settings": settings, "error": error })),
                }
            });
        }
        "set_model" => {
            let model = args
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default();
            runtime::set_model(if model.is_empty() {
                None
            } else {
                Some(model.to_string())
            });
            app.assistant.settings_selected_model = if model.is_empty() {
                None
            } else {
                Some(model.to_string())
            };
        }
        "connect_go" => {
            app.assistant.settings_busy = true;
            let key = args
                .get("api_key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            runtime::run_action_async(app, "connect_go", move || {
                runtime::connect_go(&key).map(|_| json!({ "ok": true }))
            });
        }
        "disconnect_go" => {
            app.assistant.settings_busy = true;
            runtime::run_action_async(app, "disconnect_go", || {
                runtime::disconnect_go().map(|_| json!({ "ok": true }))
            });
        }
        "start_login" => {
            app.assistant.settings_busy = true;
            runtime::run_action_async(app, "start_login", || {
                runtime::start_login().map(|_| json!({ "ok": true }))
            });
        }
        "assistant_connection" => {
            app.assistant.settings_connection_refreshing = true;
            runtime::run_action_async(app, "assistant_connection", || {
                Ok(json!({ "ok": true, "settings": runtime::assistant_settings() }))
            });
        }
        "open_opencode_install" => {
            if let Err(error) = runtime::open_opencode_install_page() {
                app.push_log(format!("[RAI-AGENT] {error}"), true);
            }
        }
        "permission_reply" => {
            let session_id = args
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let request_id = args
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let decision = args
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or("reject")
                .to_string();
            let grant = args
                .get("grant")
                .and_then(Value::as_str)
                .map(str::to_string);
            app.assistant.permission_busy = true;
            let replied_id = request_id.clone();
            runtime::run_action_async(app, "permission_reply", move || {
                match runtime::reply_permission(&session_id, &request_id, &decision) {
                    Ok(()) => Ok(json!({
                        "ok": true,
                        "request_id": replied_id,
                        "grant": grant,
                    })),
                    Err(error) => Ok(json!({
                        "ok": false,
                        "request_id": replied_id,
                        "error": error,
                        "grant": grant,
                    })),
                }
            });
        }
        _ => {}
    }
}

/// Aplica un resultado de una operación de plugins a la UI.
pub fn apply_result(app: &mut EditorApp, id: u64, action: &str, result: &Value) {
    crate::editor::diagnostics::breadcrumb("plugins", format!("result {action}"));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_result_inner(app, id, action, result);
    }));
    if outcome.is_err() {
        crate::editor::diagnostics::breadcrumb("plugins", format!("result {action} panic caught"));
        app.assistant.permission_busy = false;
        app.assistant.settings_busy = false;
        app.assistant.settings_connection_refreshing = false;
        app.push_log(
            format!("[Plugins] internal error applying {action}; see the crash log"),
            true,
        );
    }
}

fn apply_result_inner(app: &mut EditorApp, id: u64, action: &str, result: &Value) {
    match action {
        "assistant_bootstrap" => {
            app.assistant.apply_settings_bootstrap(result);
            return;
        }
        "assistant_connection" => {
            app.assistant.settings_connection_refreshing = false;
            if let Some(settings) = result.get("settings") {
                app.assistant.apply_connection_settings(settings);
            }
            return;
        }
        "permission_reply" => {
            let request_id = result
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if result.get("ok").and_then(Value::as_bool) == Some(true) {
                app.assistant.finish_permission_reply(request_id, None);
                if let Some(action) = result.get("grant").and_then(Value::as_str) {
                    app.assistant.grant_permission_for_task(action);
                }
            } else {
                let error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Permission reply failed")
                    .to_string();
                app.assistant
                    .finish_permission_reply(request_id, Some(error));
            }
            return;
        }
        "connect_go" | "disconnect_go" => {
            if app.assistant.finish_settings_action(result) {
                app.assistant.settings_token.clear();
                crate::editor::plugins::action(app, "assistant_bootstrap", json!({}));
            }
            return;
        }
        "start_login" => {
            if app.assistant.finish_settings_action(result) {
                app.assistant.settings_connection_checked_at = None;
            }
            return;
        }
        _ => {}
    }
    let state = &mut app.plugins_modal;
    match action {
        "snapshot" => {
            state.plugins = PluginsState::from_value(result.get("plugins").unwrap_or(&Value::Null));
            state.llm = LlmStatus::from_value(result.get("llm").unwrap_or(&Value::Null));
        }
        "install" | "uninstall" => {
            let was_assistant = state.busy_id.as_deref() == Some(runtime::ASSISTANT_ID);
            state.busy_id = None;
            state.cancelling = false;
            state.progress = None;
            if let Some(plugins) = result.get("plugins") {
                state.plugins = PluginsState::from_value(plugins);
            }
            if let Some(llm) = result.get("llm") {
                state.llm = LlmStatus::from_value(llm);
            }
            let failed = result.get("ok").and_then(Value::as_bool) != Some(true)
                && result.get("cancelled").and_then(Value::as_bool) != Some(true);
            if failed && !was_assistant {
                state.error = result
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| Some("Install failed".to_string()));
            }
            if was_assistant {
                app.assistant.settings_busy = false;
                if failed {
                    app.assistant.settings_error = result
                        .get("error")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| Some("Install failed".to_string()));
                }
            }
        }
        "set_enabled" => {
            if let Some(plugins) = result.get("plugins") {
                state.plugins = PluginsState::from_value(plugins);
            }
            if let Some(llm) = result.get("llm") {
                state.llm = LlmStatus::from_value(llm);
            }
        }
        "cancel" => {
            state.cancelling = true;
        }
        _ => {}
    }
    let _ = id;
}
