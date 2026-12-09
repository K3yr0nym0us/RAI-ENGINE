//! Gestión de plugins 100 % Rust: estado en disco, descargas, instalación y
//! servidor OpenCode.
//!
//! Las operaciones largas se ejecutan en un hilo y publican su avance y result
//! through `UserEvent::PluginProgress` / `UserEvent::PluginFinished`.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use base64::Engine as _;
use serde_json::{Value, json};

#[cfg(windows)]
use std::io::{Read, Write};

use super::user_event::UserEvent;

use rai_plugin_host::WORLDGEN_ID;

/// Internal storage id of the native assistant runtime (`state.json` key and
/// install directory). It is intentionally not a plugins-catalog entry: the
/// assistant lifecycle lives in its settings popup, not in the catalog modal.
pub(crate) const ASSISTANT_ID: &str = "local-ai-assistant";
// OpenCode ships inside the packaged editor: `scripts/build-dist.ps1` fetches
// the Windows artifact at packaging time (size-verified) and places
// `opencode.exe` next to `rai_engine_editor.exe`; packaged builds never
// download at runtime. Dev builds without any resolved binary auto-provision
// on settings open (Windows only, see `provision_assistant`): they download
// the same pinned ZIP into the user-data install dir. Linux has no pinned
// artifact yet, so auto-provision leaves a platform message instead.
#[cfg(windows)]
const OPENCODE_EXE_NAME: &str = "opencode.exe";
#[cfg(not(windows))]
const OPENCODE_EXE_NAME: &str = "opencode";

#[derive(Default)]
struct RuntimeState {
    child: Option<Child>,
    endpoint: Option<(String, String)>,
    status: String,
    error: Option<String>,
    block_new_server: bool,
    cancel: Arc<AtomicBool>,
}

static RUNTIME: LazyLock<Mutex<RuntimeState>> = LazyLock::new(|| {
    Mutex::new(RuntimeState {
        status: "idle".to_string(),
        ..RuntimeState::default()
    })
});

// ---------------------------------------------------------------------------
// Rutas
// ---------------------------------------------------------------------------

/// Directorio de datos de usuario compartido con el launcher y el editor.
pub fn user_data_dir() -> PathBuf {
    rai_engine_core::platform::user_data_dir()
}

pub fn plugins_dir() -> PathBuf {
    user_data_dir().join("plugins")
}

pub fn plugin_dir(id: &str) -> PathBuf {
    plugins_dir().join(id)
}

fn assistant_bin_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("bin")
}

/// Directory holding the editor executable. In the packaged layout this is
/// also where `build-dist` places the bundled OpenCode binary and `docs/ai`.
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Bundled binary shipped next to the editor executable (packaged builds).
fn bundled_opencode_exe() -> PathBuf {
    exe_dir().join(OPENCODE_EXE_NAME)
}

/// Legacy per-user copy downloaded by dev builds before bundling
/// (`{userData}/plugins/local-ai-assistant/bin`).
fn user_opencode_exe() -> PathBuf {
    assistant_bin_dir().join(OPENCODE_EXE_NAME)
}

/// Resolution order: bundled binary next to the editor, then the legacy
/// user-data copy. `None` means no runtime is available (plain dev build).
fn resolved_opencode_exe() -> Option<PathBuf> {
    let bundled = bundled_opencode_exe();
    if bundled.is_file() {
        return Some(bundled);
    }
    let user = user_opencode_exe();
    user.is_file().then_some(user)
}

fn opencode_exe() -> PathBuf {
    resolved_opencode_exe().unwrap_or_else(user_opencode_exe)
}

fn workspace_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("workspace")
}

fn xdg_dir(name: &str) -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("xdg").join(name)
}

fn service_json() -> PathBuf {
    xdg_dir("state").join("opencode").join("service.json")
}

fn docs_ai_source() -> Option<PathBuf> {
    // Packaged builds bundle `docs/ai` next to the editor executable (see
    // `build-dist`); dev builds resolve it from the repo checkout.
    let packaged = exe_dir().join("docs/ai");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ai");
    [packaged, repo, PathBuf::from("docs/ai")]
        .into_iter()
        .find(|dir| dir.is_dir())
}

// ---------------------------------------------------------------------------
// Estado en disco
// ---------------------------------------------------------------------------

fn host() -> rai_plugin_host::PluginHost {
    rai_plugin_host::PluginHost::new(user_data_dir())
}

pub fn read_state() -> Value {
    host().read_state()
}

pub fn write_state(state: &Value) -> Result<(), String> {
    host().write_state(state)
}

pub fn worldgen_library_path() -> Option<String> {
    host()
        .library_path(WORLDGEN_ID)
        .map(|path| path.to_string_lossy().into_owned())
}

/// Indica si el catálogo puede ofrecer instalación on-demand en esta plataforma.
/// El asistente no es entrada del catálogo: viene empaquetado con el editor
/// y, en builds dev de Windows sin binario, se auto-aprovisiona al abrir el
/// popup de ajustes (ver `provision_assistant`).
pub fn plugin_install_available(plugin_id: &str) -> bool {
    match plugin_id {
        WORLDGEN_ID => rai_plugin_host::worldgen_release().is_available(),
        _ => false,
    }
}

pub fn preferences(plugin_id: &str) -> Value {
    host().preferences(plugin_id)
}

pub fn update_preferences(plugin_id: &str, patch: Value) {
    host().update_preferences(plugin_id, patch);
}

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
pub fn apply_finished(app: &mut super::app::EditorApp, payload: &Value) {
    let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
    let result = payload.get("result").cloned().unwrap_or(Value::Null);
    if action == "assistant_provision" {
        // Settings-popup provisioning owns its busy/progress state here
        // (not plugins_modal); success refreshes the model bootstrap.
        app.plugins_modal.progress = None;
        app.assistant.settings_provisioning = false;
        app.assistant.settings_busy = false;
        let cancelled = result.get("cancelled").and_then(Value::as_bool) == Some(true);
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            app.assistant.settings_error = None;
            app.assistant.settings_bootstrap_requested = false;
            super::plugins::action(app, "assistant_bootstrap", json!({}));
        } else if !cancelled {
            app.assistant.settings_error = result
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| Some("OpenCode provisioning failed".to_string()));
        }
        return;
    }
    super::plugins::apply_result(app, 0, action, &result);
}

pub fn apply_progress(app: &mut super::app::EditorApp, payload: &Value) {
    app.plugins_modal.progress = Some(super::plugins::DownloadProgress::from_value(payload));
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

/// Prepares the assistant workspace and records the resolved runtime in
/// state.json. There is no download here: the binary is either bundled next
/// to the editor or the legacy user-data copy. Errors when neither exists.
/// (Settings-open auto-provisioning downloads on Windows dev instead; see
/// `provision_assistant`.)
fn install_assistant() -> Result<(), String> {
    let exe = resolved_opencode_exe().ok_or_else(|| {
        "OpenCode runtime not found next to the editor or in the user data directory".to_string()
    })?;
    activate_assistant(&exe)
}

// Dev auto-provisioning: pinned Windows artifact, same URL/exact size as
// scripts/build-dist.ps1 (packaged builds bundle it and never reach here).
#[cfg(windows)]
const OPENCODE_URL_WINDOWS: &str =
    "https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-x64.zip";
#[cfg(windows)]
const OPENCODE_SIZE_WINDOWS: u64 = 124_800_929;

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn download(
    url: &str,
    destination: &Path,
    plugin_id: &str,
    phase: &str,
    expected: u64,
    cancel: &Arc<AtomicBool>,
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let response = ureq::get(url)
        .call()
        .map_err(|error| format!("Download failed: {error}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(expected);
    let mut reader = response.into_reader();
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = fs::File::create(destination).map_err(|error| error.to_string())?;
    let mut buffer = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut last_report = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("__CANCELLED__".to_string());
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        received += read as u64;
        if last_report.elapsed() >= Duration::from_millis(120) {
            let percent = (received * 100).checked_div(total).unwrap_or(0).min(99) as u32;
            progress(
                proxy,
                plugin_id,
                phase,
                percent,
                received,
                total.max(expected),
            );
            last_report = Instant::now();
        }
    }
    progress(
        proxy,
        plugin_id,
        phase,
        100,
        received.max(expected),
        total.max(expected),
    );
    Ok(())
}

/// Downloads the pinned Windows ZIP into the user-data bin dir and extracts
/// `opencode.exe` from it (archive root, like build-dist). Exact-size
/// verification mirrors build-dist.ps1. Linux: no pinned artifact exists,
/// so provisioning stops with a platform message (no download invented).
#[cfg(windows)]
fn download_opencode_windows_dev(
    cancel: &Arc<AtomicBool>,
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let bin_dir = assistant_bin_dir();
    fs::create_dir_all(&bin_dir).map_err(|error| error.to_string())?;
    let zip_path = bin_dir.join("opencode.zip");
    download(
        OPENCODE_URL_WINDOWS,
        &zip_path,
        ASSISTANT_ID,
        "downloading",
        OPENCODE_SIZE_WINDOWS,
        cancel,
        proxy,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err("__CANCELLED__".to_string());
    }
    let actual = fs::metadata(&zip_path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if actual != OPENCODE_SIZE_WINDOWS {
        let _ = fs::remove_file(&zip_path);
        return Err(format!(
            "Downloaded OpenCode archive size mismatch: got {actual} bytes, expected {OPENCODE_SIZE_WINDOWS}"
        ));
    }
    progress(
        proxy,
        ASSISTANT_ID,
        "extracting",
        100,
        OPENCODE_SIZE_WINDOWS,
        OPENCODE_SIZE_WINDOWS,
    );
    // bsdtar ships with Windows 10/11 and extracts ZIP roots verbatim.
    let status = Command::new("tar")
        .args(["-xf"])
        .arg(&zip_path)
        .arg("-C")
        .arg(&bin_dir)
        .status()
        .map_err(|error| format!("Failed to run tar: {error}"))?;
    let _ = fs::remove_file(&zip_path);
    if !status.success() {
        return Err("Failed to extract the OpenCode archive".to_string());
    }
    if !user_opencode_exe().is_file() {
        return Err("opencode.exe was not extracted from the runtime archive".to_string());
    }
    Ok(())
}

#[cfg(not(windows))]
fn download_opencode_windows_dev(
    _cancel: &Arc<AtomicBool>,
    _proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    Err(
        "Automatic OpenCode download is not available on Linux yet (no pinned artifact). \
         Install OpenCode manually, place the binary next to the editor executable, and reopen settings."
            .to_string(),
    )
}

/// Dev auto-provision: download the runtime when none resolves (Windows),
/// activate the workspace, then start the server. Worker-thread only.
fn provision_assistant(
    cancel: &Arc<AtomicBool>,
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    if resolved_opencode_exe().is_none() {
        download_opencode_windows_dev(cancel, proxy)?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("__CANCELLED__".to_string());
    }
    let exe = opencode_exe();
    activate_assistant(&exe)?;
    progress(proxy, ASSISTANT_ID, "starting", 100, 0, 0);
    start_server()
}

/// Kicks off [`provision_assistant`] on a worker thread; progress and the
/// final result come back through the usual PluginProgress/PluginFinished
/// events under the `assistant_provision` action.
pub fn provision_assistant_async(app: &mut super::app::EditorApp) {
    let Some(proxy) = app.proxy.clone() else {
        return;
    };
    let cancel = RUNTIME.lock().expect("runtime").cancel.clone();
    cancel.store(false, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("rai-assistant-provision".to_string())
        .spawn(move || {
            let outcome = provision_assistant(&cancel, &proxy);
            let result = match outcome {
                Ok(()) => json!({
                    "ok": true,
                    "plugins": read_state(),
                    "llm": llm_snapshot_value(),
                }),
                Err(error) if error == "__CANCELLED__" => {
                    json!({ "ok": false, "cancelled": true })
                }
                Err(error) => json!({ "ok": false, "error": error }),
            };
            finish(&proxy, "assistant_provision", result);
        })
        .expect("hilo de provisioning");
}

/// Shared by install_assistant and start_server: creates the bin dir
/// (spawn working directory), prepares the workspace and writes the state
/// record (bundled=true marks the packaged copy, never uninstallable).
fn activate_assistant(exe: &Path) -> Result<(), String> {
    fs::create_dir_all(assistant_bin_dir()).map_err(|error| error.to_string())?;
    prepare_workspace()?;

    // Preferencias obsoletas de otros proveedores.
    let prefs = preferences(ASSISTANT_ID);
    if prefs
        .get("selectedModel")
        .and_then(Value::as_str)
        .is_some_and(|model| !model.starts_with("opencode"))
    {
        update_preferences(ASSISTANT_ID, json!({ "selectedModel": null }));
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
                "installedAt": now_iso(),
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

fn now_iso() -> String {
    // ISO-8601 UTC sin dependencias de fecha: segundos desde epoch + formateo simple.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// Runs an HTTP action on a worker thread and publishes its result in the UI
/// thread (`UserEvent::PluginFinished` with the same action name).
pub fn run_action_async<F>(app: &mut super::app::EditorApp, action: &str, task: F)
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    let Some(proxy) = app.proxy.clone() else {
        return;
    };
    let action_name = action.to_string();
    std::thread::Builder::new()
        .name(format!("plugin-{action_name}"))
        .spawn(move || {
            let result = match task() {
                Ok(value) => value,
                Err(error) => json!({ "ok": false, "error": error }),
            };
            finish(&proxy, &action_name, result);
        })
        .expect("hilo de acción de plugin");
}

/// Instala o desinstala un plugin en un hilo, publicando progreso y resultado.
pub fn install_async(app: &mut super::app::EditorApp, plugin_id: &str, uninstall: bool) {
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
    // only the legacy user-data copy can be uninstalled.
    if id == ASSISTANT_ID && assistant_bundled() {
        return Err("OpenCode is bundled with the editor and cannot be uninstalled".to_string());
    }
    host().uninstall(id)
}

pub fn cancel_install() {
    if let Ok(runtime) = RUNTIME.lock() {
        runtime.cancel.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Workspace del asistente
// ---------------------------------------------------------------------------

fn prepare_workspace() -> Result<(), String> {
    let workspace = workspace_dir();
    fs::create_dir_all(&workspace).map_err(|error| error.to_string())?;
    let files = [
        ("opencode.jsonc", PROJECT_CONFIG),
        (".opencode/agents/rai-assistant-es.md", AGENT_ES),
        (".opencode/agents/rai-assistant-en.md", AGENT_EN),
        (".opencode/plugins/rai-ui/index.ts", RAI_UI_PLUGIN),
    ];
    for (relative, content) in files {
        let path = workspace.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(
            path,
            content.replace("__LOG__", &ui_actions_log().to_string_lossy()),
        )
        .map_err(|error| error.to_string())?;
    }
    fs::write(workspace.join("ui-actions.log"), "").map_err(|error| error.to_string())?;
    if let Some(source) = docs_ai_source() {
        let target = workspace.join("docs/ai");
        if target.exists() {
            let _ = fs::remove_dir_all(&target);
        }
        copy_dir(&source, &target)?;
    }
    let global = xdg_dir("config").join("opencode/opencode.json");
    if let Some(parent) = global.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(global, GLOBAL_CONFIG).map_err(|error| error.to_string())
}

fn ui_actions_log() -> PathBuf {
    workspace_dir().join("ui-actions.log")
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(from).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

const GLOBAL_CONFIG: &str = r#"{
  "$schema": "https://opencode.ai/config.json",
  "update": "disable",
  "snapshots": false,
  "formatter": false
}
"#;

const PROJECT_CONFIG: &str = r#"{
  "$schema": "https://opencode.ai/config.json",
  "default_agent": "rai-assistant-es",
  "update": "disable",
  "snapshots": false,
  "formatter": false,
  "plugins": ["./.opencode/plugins/rai-ui"],
  "permissions": [
    { "action": "*", "resource": "*", "effect": "deny" },
    { "action": "read", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "glob", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "grep", "resource": "docs/ai/**", "effect": "allow" },
    { "action": "rai_ui_*", "resource": "*", "effect": "allow" }
  ]
}
"#;

const AGENT_ES: &str = "---\ndescription: Asistente RAI-AGENT del editor RAI-ENGINE (solo docs/ai)\nmode: primary\nsteps: 10\n---\n\nEres RAI-AGENT, el asistente oficial del editor RAI-ENGINE. Responde siempre en español y usa solo la documentación en docs/ai.\n";
const AGENT_EN: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor (docs/ai only)\nmode: primary\nsteps: 10\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. Always reply in English and use only the documentation in docs/ai.\n";

// ---------------------------------------------------------------------------
// Servidor OpenCode
// ---------------------------------------------------------------------------

fn basic_auth(password: &str) -> String {
    let credentials = format!("opencode:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

fn read_service_registration() -> Option<(String, String)> {
    let value: Value = serde_json::from_str(&fs::read_to_string(service_json()).ok()?).ok()?;
    let url = value.get("url")?.as_str()?.to_string();
    let password = value.get("password")?.as_str()?.to_string();
    Some((url, password))
}

fn probe(endpoint: &(String, String)) -> bool {
    let url = format!("{}/api/info", endpoint.0.trim_end_matches('/'));
    ureq::get(&url)
        .timeout(Duration::from_secs(2))
        .set("Authorization", &basic_auth(&endpoint.1))
        .call()
        .map(|response| response.status() < 500)
        .unwrap_or(false)
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|listener| listener.local_addr().ok())
        .map(|address| address.port())
        .unwrap_or(4096)
}

/// Server snapshot for the assistant settings popup and plugin snapshot sync.
pub fn llm_snapshot_value() -> Value {
    let (status, error, running) = {
        let runtime = RUNTIME.lock().expect("runtime");
        (
            runtime.status.clone(),
            runtime.error.clone(),
            runtime.endpoint.is_some(),
        )
    };
    let installing = false;
    json!({
        "status": if installing { "downloading" } else { status.as_str() },
        "error": error,
        "enabled": is_enabled(ASSISTANT_ID),
        "installed": is_installed(ASSISTANT_ID),
        "running": running,
    })
}

fn is_installed(id: &str) -> bool {
    // The assistant counts as installed whenever a runtime resolves, even
    // before any state record exists (fresh packaged install).
    if id == ASSISTANT_ID {
        return resolved_opencode_exe().is_some();
    }
    let state = read_state();
    let Some(record) = state
        .get("installed")
        .and_then(|installed| installed.get(id))
    else {
        return false;
    };
    if id == WORLDGEN_ID {
        return record
            .get("libraryPath")
            .and_then(Value::as_str)
            .is_some_and(|path| Path::new(path).is_file());
    }
    record
        .get("opencodePath")
        .and_then(Value::as_str)
        .is_some_and(|path| Path::new(path).is_file())
        && record
            .get("workspaceDir")
            .and_then(Value::as_str)
            .is_some_and(|path| Path::new(path).is_dir())
}

fn is_enabled(id: &str) -> bool {
    // Bundled/user runtime presence alone enables the assistant; the
    // persisted enabled list only gates catalog plugins.
    if id == ASSISTANT_ID {
        return is_installed(id);
    }
    is_installed(id)
        && (id == WORLDGEN_ID
            || read_state()
                .get("enabled")
                .and_then(Value::as_array)
                .is_some_and(|list| list.iter().any(|value| value.as_str() == Some(id))))
}

pub fn start_server() -> Result<(), String> {
    let mut runtime = RUNTIME.lock().expect("runtime");
    if let Some(endpoint) = runtime.endpoint.clone()
        && probe(&endpoint)
    {
        runtime.status = "running".to_string();
        return Ok(());
    }
    if runtime.block_new_server {
        return Err(runtime
            .error
            .clone()
            .unwrap_or_else(|| "OpenCode server did not exit in time".to_string()));
    }
    let exe = opencode_exe();
    if !exe.is_file() {
        return Err(
            "OpenCode runtime not found next to the editor or in the user data directory"
                .to_string(),
        );
    }
    // Fresh packaged installs have no workspace/state yet: prepare them now
    // (idempotent) instead of requiring a separate install step.
    activate_assistant(&exe)?;
    let port = free_port();
    let child = Command::new(&exe)
        .args([
            "serve",
            "--service",
            "--hostname",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ])
        .current_dir(assistant_bin_dir())
        .env("XDG_CONFIG_HOME", xdg_dir("config"))
        .env("XDG_DATA_HOME", xdg_dir("data"))
        .env("XDG_CACHE_HOME", xdg_dir("cache"))
        .env("XDG_STATE_HOME", xdg_dir("state"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    runtime.child = Some(child);
    runtime.status = "starting".to_string();
    runtime.error = None;
    drop(runtime);

    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        if let Some(registration) = read_service_registration()
            && probe(&registration)
        {
            let mut runtime = RUNTIME.lock().expect("runtime");
            runtime.endpoint = Some(registration);
            runtime.status = "running".to_string();
            runtime.error = None;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = stop_server();
    let mut runtime = RUNTIME.lock().expect("runtime");
    runtime.status = "error".to_string();
    runtime.error = Some("OpenCode server did not become reachable in time".to_string());
    Err("OpenCode server did not become reachable in time".to_string())
}

pub fn stop_server() -> Result<(), String> {
    let mut runtime = RUNTIME.lock().expect("runtime");
    if let Some(mut child) = runtime.child.take() {
        #[cfg(windows)]
        {
            let system_root =
                std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
            let taskkill = Path::new(&system_root).join("System32/taskkill.exe");
            let _ = Command::new(taskkill)
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
    runtime.endpoint = None;
    runtime.status = "idle".to_string();
    runtime.error = None;
    Ok(())
}

pub fn server_running() -> bool {
    // Conservative on a poisoned mutex: a UI click must never panic here.
    RUNTIME
        .lock()
        .map(|runtime| runtime.status == "running" || runtime.status == "starting")
        .unwrap_or(false)
}

fn api(
    endpoint: &(String, String),
    path: &str,
    method: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let url = format!("{}{path}", endpoint.0.trim_end_matches('/'));
    let mut request = match method {
        "POST" => ureq::post(&url),
        _ => ureq::get(&url),
    };
    request = request
        .timeout(Duration::from_secs(30))
        .set("Authorization", &basic_auth(&endpoint.1))
        .set("Content-Type", "application/json");
    let response = match body {
        Some(value) => request.send_string(&value.to_string()),
        None => request.call(),
    }
    .map_err(|error| format!("HTTP error: {error}"))?;
    let text = response.into_string().map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|_| "Invalid JSON response".to_string())
}

fn endpoint() -> Option<(String, String)> {
    RUNTIME.lock().expect("runtime").endpoint.clone()
}

// ---------------------------------------------------------------------------
// Chat nativo de RAI-AGENT
// ---------------------------------------------------------------------------

/// HTTP contra el servidor OpenCode en marcha (endpoint + Basic auth).
///
/// Las rutas y cuerpos del chat viven en `assistant::OpenCodeBackend`; este
/// módulo sigue siendo el dueño del transporte y de la vida del servidor.
pub(crate) fn assistant_api(
    path: &str,
    method: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    api(&endpoint, path, method, body)
}

/// Directorio sandbox del asistente: `location.directory` de las sesiones.
pub(crate) fn assistant_workspace_dir() -> PathBuf {
    workspace_dir()
}

/// Model chosen in the assistant settings popup, if any.
pub(crate) fn assistant_selected_model() -> Option<String> {
    preferences(ASSISTANT_ID)
        .get("selectedModel")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Whether the user explicitly picked "Automatic (first free model)": the
/// `selectedModel` preference is present but null/empty (the settings combo
/// persists null for Automatic). Absent means never configured in settings.
pub(crate) fn assistant_automatic_model() -> bool {
    match preferences(ASSISTANT_ID).get("selectedModel") {
        Some(Value::Null) => true,
        Some(Value::String(value)) => value.is_empty(),
        _ => false,
    }
}

/// Whether an OpenCode runtime resolves (bundled next to the editor first,
/// then the legacy user-data copy). This is the settings popup's
/// "runtime available" signal; no install step exists anymore.
pub fn assistant_installed() -> bool {
    is_installed(ASSISTANT_ID)
}

/// Whether the resolved runtime is the copy bundled with the packaged
/// editor. Bundled copies are never uninstalled from the editor.
pub fn assistant_bundled() -> bool {
    bundled_opencode_exe().is_file()
}

/// Persisted assistant settings plus the live OpenCode Go connection state.
pub fn assistant_settings() -> Value {
    let prefs = preferences(ASSISTANT_ID);
    let go_connected = endpoint()
        .and_then(|endpoint| api(&endpoint, "/api/go", "GET", None).ok())
        .and_then(|value| value.get("connected").and_then(Value::as_bool))
        .unwrap_or_else(|| {
            prefs
                .get("goConnected")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        });
    json!({
        "selectedModel": prefs.get("selectedModel").cloned().unwrap_or(Value::Null),
        "goConnected": go_connected,
        "opencodeConnected": false,
    })
}

pub fn list_models() -> Result<Vec<Value>, String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let response = api(&endpoint, "/api/model", "GET", None)?;
    let models = response
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "Model catalog unavailable".to_string())?;
    let mut options: Vec<Value> = models
        .iter()
        .filter(|model| model.get("enabled").and_then(Value::as_bool) != Some(false))
        .filter(|model| model.get("type").and_then(Value::as_str) == Some("chat"))
        .filter(|model| {
            model
                .get("capabilities")
                .and_then(|capabilities| capabilities.get("tools"))
                .and_then(Value::as_bool)
                == Some(true)
        })
        .filter_map(|model| {
            let provider = model.get("providerID")?.as_str()?;
            if provider != "opencode" && provider != "opencode-go" {
                return None;
            }
            let id = model.get("id")?.as_str()?;
            let free = model
                .get("cost")
                .and_then(Value::as_array)
                .and_then(|cost| cost.first())
                .and_then(|entry| entry.get("input"))
                .and_then(Value::as_f64)
                .is_some_and(|value| value == 0.0);
            Some(json!({
                "ref": format!("{provider}/{id}"),
                "name": model.get("name").and_then(Value::as_str).unwrap_or(id),
                "free": free,
            }))
        })
        .collect();
    options.sort_by(|a, b| {
        let free_a = a.get("free").and_then(Value::as_bool).unwrap_or(false);
        let free_b = b.get("free").and_then(Value::as_bool).unwrap_or(false);
        free_b.cmp(&free_a).then_with(|| {
            a.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .cmp(b.get("name").and_then(Value::as_str).unwrap_or(""))
        })
    });
    Ok(options)
}

/// Persists the model chosen in the assistant settings (`selectedModel`).
pub fn set_model(model: Option<String>) {
    update_preferences(ASSISTANT_ID, json!({ "selectedModel": model }));
}

/// Connects an OpenCode Go API key against the running server.
pub fn connect_go(api_key: &str) -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    if api_key.trim().len() < 8 {
        return Err("Enter a valid OpenCode Go token".to_string());
    }
    let response = api(
        &endpoint,
        "/api/go/connect",
        "POST",
        Some(json!({ "apiKey": api_key.trim() })),
    )?;
    let ok = response.get("ok").and_then(Value::as_bool).unwrap_or(true);
    update_preferences(ASSISTANT_ID, json!({ "goConnected": ok }));
    if ok {
        Ok(())
    } else {
        Err(response
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Connection failed")
            .to_string())
    }
}

/// Disconnects the OpenCode Go credential from the running server.
pub fn disconnect_go() -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    api(&endpoint, "/api/go/disconnect", "POST", Some(json!({})))?;
    update_preferences(ASSISTANT_ID, json!({ "goConnected": false }));
    Ok(())
}

/// Starts the OpenCode account login flow (opens the browser).
pub fn start_login() -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let response = api(&endpoint, "/api/account/login", "POST", Some(json!({})))?;
    if let Some(url) = response.get("url").and_then(Value::as_str) {
        #[cfg(windows)]
        let _ = Command::new("cmd")
            .args(["/C", "start", "", url])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        #[cfg(not(windows))]
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
    Ok(())
}

const RAI_UI_PLUGIN: &str = r#"import { appendFile } from 'node:fs/promises'
import { Plugin } from '@opencode/plugin'

const LOG_FILE = '__LOG__'

async function record(entry) {
  await appendFile(LOG_FILE, JSON.stringify({ at: new Date().toISOString(), ...entry }) + '\n', 'utf8')
  return 'OK'
}

export default Plugin.define({
  id: 'rai-ui',
  async setup(ctx) {
    await ctx.tool.transform((editor) => {
      editor.namespace({ name: 'rai_ui', description: 'Acciones de UI del editor RAI-ENGINE' })
      editor.add({
        name: 'open_accordion',
        description: 'Abre un acordeón del panel izquierdo del editor RAI-ENGINE',
        input: { type: 'object', properties: { accordionKey: { type: 'string' } }, required: ['accordionKey'] },
        options: { namespace: 'rai_ui', codemode: false },
        execute: async (input) => ({ content: await record({ tool: 'open_accordion', accordionKey: input.accordionKey }) }),
      })
      editor.add({
        name: 'highlight',
        description: 'Resalta un control de la UI del editor RAI-ENGINE',
        input: { type: 'object', properties: { targetId: { type: 'string' } }, required: ['targetId'] },
        options: { namespace: 'rai_ui', codemode: false },
        execute: async (input) => ({ content: await record({ tool: 'highlight', targetId: input.targetId }) }),
      })
    })
  },
})
"#;
