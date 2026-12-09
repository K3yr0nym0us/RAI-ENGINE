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

use super::user_event::UserEvent;

use rai_plugin_host::WORLDGEN_ID;

/// Internal storage id of the native assistant runtime (`state.json` key and
/// install directory). It is intentionally not a plugins-catalog entry: the
/// assistant lifecycle lives in its settings popup, not in the catalog modal.
pub(crate) const ASSISTANT_ID: &str = "local-ai-assistant";
// OpenCode is installed next to the editor at BUILD time: build-dist places
// the bundled sibling for packaged builds and scripts/run.mjs does the same
// for yarn dev/start. The runtime NEVER downloads it; resolution is the
// bundled sibling first, then the legacy user-data copy as fallback. Linux
// has no pinned artifact yet, so nothing is placed there automatically.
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
/// El asistente no es entrada del catálogo: el binario se instala junto al
/// editor en tiempo de build (build-dist / run.mjs); el runtime no descarga.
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
/// state.json. There is no download here (or anywhere at runtime): the
/// binary is either bundled next to the editor or the legacy user-data
/// copy. Errors when neither exists.
fn install_assistant() -> Result<(), String> {
    let exe = resolved_opencode_exe().ok_or_else(|| {
        "OpenCode runtime not found next to the editor or in the user data directory".to_string()
    })?;
    activate_assistant(&exe)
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

const AGENT_ES: &str = "---\ndescription: Asistente RAI-AGENT del editor RAI-ENGINE (solo docs/ai)\nmode: primary\nsteps: 10\n---\n\nEres RAI-AGENT, el asistente oficial del editor RAI-ENGINE. Responde siempre en español y usa solo la documentación en docs/ai. Lee siempre con rutas relativas dentro de docs/ai (p. ej. docs/ai/AI_Assistant_Editor_Guide.es.prompt.txt); nunca uses rutas absolutas, los permisos solo permiten docs/ai/**.\n";
const AGENT_EN: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor (docs/ai only)\nmode: primary\nsteps: 10\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. Always reply in English and use only the documentation in docs/ai. Always read with relative paths inside docs/ai (e.g. docs/ai/AI_Assistant_Editor_Guide.en.prompt.txt); never use absolute paths, permissions only allow docs/ai/**.\n";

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

/// Single-flight guard: the startup auto-start and the settings Start
/// button must never spawn two server children at once.
static SERVER_START_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub fn start_server() -> Result<(), String> {
    if SERVER_START_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = start_server_inner();
    SERVER_START_IN_FLIGHT.store(false, Ordering::SeqCst);
    result
}

/// Starts the server on a background thread (editor startup readiness);
/// failures land in the runtime status/error the settings popup shows.
pub fn start_server_async() {
    if let Ok(handle) = std::thread::Builder::new()
        .name("rai-opencode-start".to_string())
        .spawn(|| {
            let _ = start_server();
        })
    {
        drop(handle);
    }
}

fn start_server_inner() -> Result<(), String> {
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
    // Reattach to a still-running `--service` server from a previous editor
    // run (its registration persists in xdg/state) instead of stacking a
    // second child on every launch.
    drop(runtime);
    if let Some(registration) = read_service_registration()
        && probe(&registration)
    {
        let mut runtime = RUNTIME.lock().expect("runtime");
        runtime.endpoint = Some(registration);
        runtime.status = "running".to_string();
        runtime.error = None;
        return Ok(());
    }
    let mut runtime = RUNTIME.lock().expect("runtime");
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

/// Credential id of the opencode-go credential in a GET /api/credential
/// payload (`{data: Credential.Entry[]}`). With `active_only` only active
/// credentials count (connected indicator); disconnect lookup may fall
/// back to any opencode-go entry. Malformed entries are tolerated
/// (skipped); ids must start alphanumeric and contain only path-safe
/// characters, so `.`/`..`/unsafe ids never reach the DELETE route.
fn go_credential_id(response: &Value, active_only: bool) -> Option<String> {
    let list = response.get("data")?.as_array()?;
    let is_go =
        |entry: &Value| entry.get("integrationID").and_then(Value::as_str) == Some("opencode-go");
    let id_of = |entry: &Value| -> Option<String> {
        let id = entry.get("id")?.as_str()?;
        let mut chars = id.chars();
        let leading_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
        if leading_ok
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            Some(id.to_string())
        } else {
            None
        }
    };
    let active = list
        .iter()
        .filter(|entry| is_go(entry) && entry.get("active").and_then(Value::as_bool) == Some(true))
        .find_map(id_of);
    if active_only {
        active
    } else {
        active.or_else(|| list.iter().filter(|entry| is_go(entry)).find_map(id_of))
    }
}

/// Persisted assistant settings plus the live OpenCode Go connection
/// state. Connected is derived live from GET /api/credential on every
/// bootstrap; the persisted `goConnected` flag is only an offline cache
/// fallback when the credential fetch fails.
pub fn assistant_settings() -> Value {
    let prefs = preferences(ASSISTANT_ID);
    let go_connected = endpoint()
        .and_then(|endpoint| api(&endpoint, "/api/credential", "GET", None).ok())
        .map(|value| go_credential_id(&value, true).is_some())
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

/// Free-model detection for one catalog entry: EVERY numeric cost leaf
/// must be zero (input, output, cache.read, cache.write). Current live
/// servers send `cost` as an ARRAY of per-token-type entries; the object
/// form is accepted defensively. Checking only `input` would label
/// input-free/output-paid models as free.
fn model_is_free(model: &Value) -> bool {
    fn all_numbers_zero(value: &Value, found: &mut bool) -> bool {
        match value {
            Value::Number(number) => {
                *found = true;
                number.as_f64().is_some_and(|value| value == 0.0)
            }
            Value::Array(items) => items.iter().all(|item| all_numbers_zero(item, found)),
            Value::Object(map) => map.values().all(|item| all_numbers_zero(item, found)),
            _ => true,
        }
    }
    let Some(cost) = model.get("cost") else {
        return false;
    };
    let mut found = false;
    all_numbers_zero(cost, &mut found) && found
}

/// Filters/maps raw `/api/model` entries into combo options (free first).
fn parse_model_options(models: &[Value]) -> Vec<Value> {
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
            Some(json!({
                "ref": format!("{provider}/{id}"),
                "name": model.get("name").and_then(Value::as_str).unwrap_or(id),
                "free": model_is_free(model),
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
    options
}

pub fn list_models() -> Result<Vec<Value>, String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let response = api(&endpoint, "/api/model", "GET", None)?;
    let models = response
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "Model catalog unavailable".to_string())?;
    Ok(parse_model_options(models))
}

/// Persists the model chosen in the assistant settings (`selectedModel`).
pub fn set_model(model: Option<String>) {
    update_preferences(ASSISTANT_ID, json!({ "selectedModel": model }));
}

/// Request expecting an empty-body 2xx (204 connect-key / credential
/// DELETE routes); transport failures map to a clean message upstream.
fn api_expect_empty(
    endpoint: &(String, String),
    path: &str,
    method: &str,
    body: Option<Value>,
) -> Result<(), String> {
    let url = format!("{}{path}", endpoint.0.trim_end_matches('/'));
    let mut request = match method {
        "POST" => ureq::post(&url),
        "DELETE" => ureq::delete(&url),
        _ => ureq::get(&url),
    };
    request = request
        .timeout(Duration::from_secs(30))
        .set("Authorization", &basic_auth(&endpoint.1))
        .set("Content-Type", "application/json");
    let sent = match body {
        Some(value) => request.send_string(&value.to_string()),
        None => request.call(),
    };
    sent.map_err(|error| format!("HTTP error: {error}"))?;
    Ok(())
}

/// Connects an OpenCode Go API key against the running server:
/// POST /api/integration/opencode-go/connect/key {key} (204).
pub fn connect_go(api_key: &str) -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    if api_key.trim().len() < 8 {
        return Err("Enter a valid OpenCode Go token".to_string());
    }
    api_expect_empty(
        &endpoint,
        "/api/integration/opencode-go/connect/key",
        "POST",
        Some(json!({ "key": api_key.trim() })),
    )
    .map_err(|error| {
        if error.contains("status code 400") || error.contains("status code 401") {
            "Invalid OpenCode Go token".to_string()
        } else {
            "Connection failed".to_string()
        }
    })?;
    update_preferences(ASSISTANT_ID, json!({ "goConnected": true }));
    Ok(())
}

/// Disconnects the OpenCode Go credential: looks its id up in
/// GET /api/credential, then DELETE /api/credential/{id}. Not connected
/// is a clean no-op.
pub fn disconnect_go() -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let credentials = api(&endpoint, "/api/credential", "GET", None)
        .map_err(|_| "Disconnect failed".to_string())?;
    if let Some(id) = go_credential_id(&credentials, false) {
        api_expect_empty(&endpoint, &format!("/api/credential/{id}"), "DELETE", None)
            .map_err(|_| "Disconnect failed".to_string())?;
    }
    update_preferences(ASSISTANT_ID, json!({ "goConnected": false }));
    Ok(())
}

/// Browser URL of an OAuth device attempt (`{location, data:{url,...}}`
/// per the server's Integration.AttemptEncoded schema), validated to
/// http(s) before it ever reaches a shell opener.
fn login_url_from_response(response: &Value) -> Option<String> {
    let url = response.get("data")?.get("url")?.as_str()?;
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Some(url.to_string())
    } else {
        None
    }
}

/// Starts the OpenCode account device-OAuth login (opens the browser).
/// Real route (server OpenAPI + the old TS client): POST
/// /api/integration/opencode/connect/oauth {methodID:"device"}.
pub fn start_login() -> Result<(), String> {
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let response = api(
        &endpoint,
        "/api/integration/opencode/connect/oauth",
        "POST",
        Some(json!({ "methodID": "device" })),
    )
    .map_err(|error| {
        if error.contains("status code 404") {
            "Account login is not available in this server build".to_string()
        } else {
            error
        }
    })?;
    let url = login_url_from_response(&response)
        .ok_or_else(|| "Account login is not available in this server build".to_string())?;
    // No shell: rundll32 receives the validated URL as a single argument
    // (cmd /C start would re-parse unquoted &/^ in device URLs).
    #[cfg(windows)]
    let _ = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    #[cfg(not(windows))]
    let _ = Command::new("xdg-open").arg(&url).spawn();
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

#[cfg(test)]
mod tests {
    use super::*;

    // Sanitized fixture replicating the REAL /api/model entry shape:
    // `cost` is an object {input,output,cache}, not an array.
    fn catalog_entry(id: &str, provider: &str, cost: Value) -> Value {
        json!({
            "id": id,
            "name": id,
            "providerID": provider,
            "type": "chat",
            "enabled": true,
            "capabilities": { "tools": true },
            "cost": cost,
        })
    }

    #[test]
    fn free_detection_accepts_object_and_array_cost_shapes() {
        let object_free = catalog_entry(
            "free-one",
            "opencode",
            json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
        );
        let array_free = catalog_entry("free-two", "opencode", json!([{ "input": 0 }]));
        let object_paid = catalog_entry(
            "paid-one",
            "opencode-go",
            json!({ "input": 2, "output": 4, "cache": { "read": 0, "write": 0 } }),
        );
        let no_cost = {
            let mut entry = catalog_entry("unknown", "opencode", json!(null));
            entry.as_object_mut().expect("object").remove("cost");
            entry
        };

        assert!(model_is_free(&object_free));
        assert!(model_is_free(&array_free));
        assert!(!model_is_free(&object_paid));
        assert!(!model_is_free(&no_cost));

        // Paid by output (or any later array entry) is never free, even
        // with input == 0.
        let paid_by_output = catalog_entry(
            "paid-output",
            "opencode",
            json!({ "input": 0, "output": 2, "cache": { "read": 0, "write": 0 } }),
        );
        assert!(!model_is_free(&paid_by_output));
        let paid_array_tail = catalog_entry(
            "paid-array",
            "opencode",
            json!([{ "input": 0, "output": 0 }, { "input": 0, "output": 3 }]),
        );
        assert!(!model_is_free(&paid_array_tail));
    }

    #[test]
    fn parse_model_options_filters_and_sorts_free_first() {
        let mut disabled = catalog_entry(
            "off",
            "opencode",
            json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
        );
        disabled["enabled"] = json!(false);
        let mut other_type = catalog_entry(
            "embed",
            "opencode",
            json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
        );
        other_type["type"] = json!("embedding");
        let models = vec![
            catalog_entry(
                "paid-one",
                "opencode-go",
                json!({ "input": 2, "output": 4, "cache": { "read": 0, "write": 0 } }),
            ),
            catalog_entry(
                "free-one",
                "opencode",
                json!({ "input": 0, "output": 0, "cache": { "read": 0, "write": 0 } }),
            ),
            catalog_entry("foreign", "anthropic", json!({ "input": 0, "output": 0 })),
            disabled,
            other_type,
        ];

        let options = parse_model_options(&models);

        assert_eq!(options.len(), 2);
        assert_eq!(options[0]["ref"], "opencode/free-one");
        assert_eq!(options[0]["free"], true);
        assert_eq!(options[1]["ref"], "opencode-go/paid-one");
        assert_eq!(options[1]["free"], false);
    }

    #[test]
    fn go_credential_id_prefers_active_and_tolerates_malformed() {
        // Sanitized Credential.Entry shape (id/integrationID/active).
        let connected = json!({
            "data": [
                { "id": "cred-other", "integrationID": "opencode", "label": "x", "active": true, "value": {} },
                { "id": "cred-go-1", "integrationID": "opencode-go", "label": "Go", "active": true, "value": {} },
            ]
        });
        assert_eq!(
            go_credential_id(&connected, true).as_deref(),
            Some("cred-go-1")
        );
        assert_eq!(
            go_credential_id(&connected, false).as_deref(),
            Some("cred-go-1")
        );

        // Inactive-only: not connected (active_only), but disconnect
        // lookup still finds it.
        let inactive_only = json!({
            "data": [
                { "id": "cred-go-old", "integrationID": "opencode-go", "active": false },
            ]
        });
        assert_eq!(go_credential_id(&inactive_only, true), None);
        assert_eq!(
            go_credential_id(&inactive_only, false).as_deref(),
            Some("cred-go-old")
        );

        // Not connected: empty list, other integrations only, malformed.
        assert_eq!(go_credential_id(&json!({ "data": [] }), false), None);
        assert_eq!(
            go_credential_id(
                &json!({ "data": [{ "id": "c1", "integrationID": "opencode", "active": true }] }),
                false
            ),
            None
        );
        assert_eq!(
            go_credential_id(
                &json!({ "data": [{ "integrationID": "opencode-go" }, { "id": 7 }, "junk"] }),
                false
            ),
            None
        );
        assert_eq!(go_credential_id(&json!({}), false), None);

        // Path-unsafe ids (leading dot, dotdot, slashes) never qualify.
        for bad_id in ["..", ".hidden", "../escape", "a/b"] {
            let payload = json!({
                "data": [{ "id": bad_id, "integrationID": "opencode-go", "active": true }]
            });
            assert_eq!(go_credential_id(&payload, false), None, "id {bad_id}");
        }
    }

    #[test]
    fn login_url_extracts_attempt_url_and_rejects_unsafe_payloads() {
        let response = json!({
            "location": {},
            "data": {
                "attemptID": "attempt-1",
                "url": "https://opencode.ai/console/device",
                "instructions": "Open this URL and enter the code",
                "mode": "auto",
                "time": { "created": 0, "expires": 0 },
            },
        });
        assert_eq!(
            login_url_from_response(&response).as_deref(),
            Some("https://opencode.ai/console/device")
        );
        // Non-http(s) and missing-url payloads never reach the opener.
        assert_eq!(
            login_url_from_response(&json!({ "data": { "url": "javascript:alert(1)" } })),
            None
        );
        assert_eq!(
            login_url_from_response(&json!({ "data": { "attemptID": "x" } })),
            None
        );
        assert_eq!(login_url_from_response(&json!({})), None);
    }
}
