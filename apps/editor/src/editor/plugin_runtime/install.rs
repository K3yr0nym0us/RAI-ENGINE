use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};

use super::super::user_event::UserEvent;
use super::ASSISTANT_ID;
use super::paths::{
    assistant_bin_dir, bundled_opencode_exe, prepare_workspace, resolved_opencode_exe,
    workspace_dir,
};
use super::server::{RUNTIME, llm_snapshot_value};
use super::state::{host, read_state, write_state};
use rai_plugin_host::{TEXTURE_UPSCALE_ID, WORLDGEN_ID};

// ---------------------------------------------------------------------------
// Progreso / resultados al hilo de la UI
// ---------------------------------------------------------------------------

fn progress(
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
    plugin_id: &str,
    phase: &str,
    percent: u32,
    received: u64,
    total: u64,
) {
    let _ = proxy.send_event(UserEvent::PluginProgress(json!({
        "pluginId": plugin_id,
        "phase": phase,
        "overallPercent": percent,
        "bytesOverallReceived": received,
        "bytesOverallTotal": total,
    })));
}

fn finish(proxy: &winit::event_loop::EventLoopProxy<UserEvent>, action: &str, result: Value) {
    let _ = proxy.send_event(UserEvent::PluginFinished(json!({
        "action": action,
        "result": result,
    })));
}

/// Aplica un resultado de instalación/acción al estado de la UI (en el hilo principal).
pub fn apply_finished(app: &mut super::super::app::EditorApp, payload: &Value) {
    let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
    let result = payload.get("result").cloned().unwrap_or(Value::Null);
    super::super::plugins::apply_result(app, 0, action, &result);
}

pub fn apply_progress(app: &mut super::super::app::EditorApp, payload: &Value) {
    app.plugins_modal.progress = Some(super::super::plugins::DownloadProgress::from_value(payload));
}

// ---------------------------------------------------------------------------
// Descarga e instalación
// ---------------------------------------------------------------------------

fn install_worldgen(
    cancel: Arc<AtomicBool>,
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let release = rai_plugin_host::worldgen_release();
    rai_plugin_host::install_release(&host(), &release, &cancel, |update| {
        progress(
            &proxy,
            update.plugin_id,
            update.phase,
            update.percent,
            update.received,
            update.total,
        );
    })
    .map(|_| ())
}

fn install_texture_upscale(
    cancel: Arc<AtomicBool>,
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let release = rai_plugin_host::texture_upscale_release();
    rai_plugin_host::install_release(&host(), &release, &cancel, |update| {
        progress(
            &proxy,
            update.plugin_id,
            update.phase,
            update.percent,
            update.received,
            update.total,
        );
    })
    .map(|_| ())
}

/// Prepares the assistant workspace and records the resolved runtime in
/// state.json. There is no download here (or anywhere at runtime): the
/// binary is either bundled next to the editor or the per-user data copy.
/// Errors when neither exists.
fn install_assistant() -> Result<(), String> {
    let exe = resolved_opencode_exe().ok_or_else(|| {
        "OpenCode runtime not found next to the editor or in the user data directory".to_string()
    })?;
    activate_assistant(&exe)
}

/// Shared by install_assistant and start_server: creates the bin dir
/// (spawn working directory), prepares the workspace and writes the state
/// record (bundled=true marks the packaged copy, never uninstallable).
pub(super) fn activate_assistant(exe: &Path) -> Result<(), String> {
    fs::create_dir_all(assistant_bin_dir()).map_err(|error| error.to_string())?;
    prepare_workspace()?;

    // Preferencias de otros proveedores.
    let prefs = super::preferences(ASSISTANT_ID);
    if prefs
        .get("selectedModel")
        .and_then(Value::as_str)
        .is_some_and(|model| !model.starts_with("opencode"))
    {
        super::update_preferences(ASSISTANT_ID, json!({ "selectedModel": null }));
    }

    let bundled = exe == bundled_opencode_exe();
    let mut state = read_state();
    let installed = state
        .as_object_mut()
        .expect("estado es objeto")
        .entry("installed")
        .or_insert_with(|| json!({}));
    installed
        .as_object_mut()
        .expect("installed es objeto")
        .insert(
            ASSISTANT_ID.to_string(),
            json!({
                "version": "2.0.0",
                "opencodePath": exe.to_string_lossy(),
                "workspaceDir": workspace_dir().to_string_lossy(),
                "installedAt": rai_plugin_host::state::now_epoch(),
                "bundled": bundled,
            }),
        );
    let enabled = state
        .as_object_mut()
        .expect("estado es objeto")
        .entry("enabled")
        .or_insert_with(|| json!([]));
    if let Some(list) = enabled.as_array_mut()
        && !list.iter().any(|id| id.as_str() == Some(ASSISTANT_ID))
    {
        list.push(json!(ASSISTANT_ID));
    }
    write_state(&state)
}

/// Runs an HTTP action on a worker thread and publishes its result in the UI
/// thread (`UserEvent::PluginFinished` with the same action name).
pub fn run_action_async<F>(app: &mut super::super::app::EditorApp, action: &str, task: F)
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    let Some(proxy) = app.proxy.clone() else {
        return;
    };
    let action_name = action.to_string();
    let spawned = std::thread::Builder::new()
        .name(format!("plugin-{action_name}"))
        .spawn(move || {
            crate::editor::diagnostics::breadcrumb(
                "plugins",
                format!("worker {action_name} started"),
            );
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task()));
            let result = match outcome {
                Ok(Ok(value)) => value,
                Ok(Err(error)) => json!({ "ok": false, "error": error }),
                Err(_) => {
                    crate::editor::diagnostics::breadcrumb(
                        "plugins",
                        format!("worker {action_name} panic caught"),
                    );
                    json!({
                        "ok": false,
                        "error": format!("Action {action_name} failed internally; see the crash log"),
                    })
                }
            };
            finish(&proxy, &action_name, result);
        });
    if let Err(error) = spawned {
        crate::editor::diagnostics::breadcrumb(
            "plugins",
            format!("worker {action_name} spawn failed: {error}"),
        );
    }
}

/// Instala o desinstala un plugin en un hilo, publicando progreso y resultado.
pub fn install_async(app: &mut super::super::app::EditorApp, plugin_id: &str, uninstall: bool) {
    let Some(proxy) = app.proxy.clone() else {
        return;
    };
    let id = plugin_id.to_string();
    let cancel = RUNTIME.lock().expect("runtime").cancel.clone();
    cancel.store(false, Ordering::Relaxed);
    let action = if uninstall { "uninstall" } else { "install" };
    std::thread::Builder::new()
        .name(format!("plugin-{action}"))
        .spawn(move || {
            let outcome = if uninstall {
                uninstall_plugin(&id).map(|_| json!({}))
            } else {
                match id.as_str() {
                    WORLDGEN_ID => install_worldgen(cancel, proxy.clone()).map(|_| json!({})),
                    TEXTURE_UPSCALE_ID => {
                        install_texture_upscale(cancel, proxy.clone()).map(|_| json!({}))
                    }
                    ASSISTANT_ID => install_assistant().map(|_| json!({})),
                    _ => Err("Unknown plugin".to_string()),
                }
            };
            let result = match outcome {
                Ok(_) => json!({
                    "ok": true,
                    "plugins": read_state(),
                    "llm": llm_snapshot_value(),
                }),
                Err(error) if error == "__CANCELLED__" => json!({ "ok": false, "cancelled": true }),
                Err(error) => json!({ "ok": false, "error": error }),
            };
            finish(&proxy, action, result);
        })
        .expect("hilo de instalación");
}

fn uninstall_plugin(id: &str) -> Result<(), String> {
    // The bundled copy ships with the editor and must never be deleted;
    // only the per-user data copy can be uninstalled.
    if id == ASSISTANT_ID && super::assistant_bundled() {
        return Err("OpenCode is bundled with the editor and cannot be uninstalled".to_string());
    }
    host().uninstall(id)
}

pub fn cancel_install() {
    if let Ok(runtime) = RUNTIME.lock() {
        runtime.cancel.store(true, Ordering::Relaxed);
    }
}
