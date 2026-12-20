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

use super::process::apply_no_window;
use super::user_event::UserEvent;

use rai_plugin_host::{TEXTURE_UPSCALE_ID, WORLDGEN_ID};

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
    /// PIDs registered for the server spawned by this session (the spawned
    /// child plus any `--service` daemon discovered under it).
    session_pids: Vec<u32>,
    session_exe: Option<PathBuf>,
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

pub fn texture_upscale_library_path() -> Option<PathBuf> {
    host().library_path(TEXTURE_UPSCALE_ID)
}

/// Whether the texture-upscale plugin is installed and enabled.
pub fn texture_upscale_ready() -> bool {
    let state = host().read_state();
    state
        .get("enabled")
        .and_then(Value::as_array)
        .is_some_and(|enabled| {
            enabled
                .iter()
                .any(|id| id.as_str() == Some(TEXTURE_UPSCALE_ID))
        })
        && texture_upscale_library_path().is_some()
}

/// Indica si el catálogo puede ofrecer instalación on-demand en esta plataforma.
/// El asistente no es entrada del catálogo: el binario se instala junto al
/// editor en tiempo de build (build-dist / run.mjs); el runtime no descarga.
pub fn plugin_install_available(plugin_id: &str) -> bool {
    match plugin_id {
        WORLDGEN_ID => rai_plugin_host::worldgen_release().is_available(),
        TEXTURE_UPSCALE_ID => rai_plugin_host::texture_upscale_release().is_available(),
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
    // Legacy per-language agents (before the single English guide) must not
    // linger in an existing workspace.
    for legacy in ["rai-assistant-es.md", "rai-assistant-en.md"] {
        let _ = fs::remove_file(workspace.join(".opencode/agents").join(legacy));
    }
    let files = [
        ("opencode.jsonc", PROJECT_CONFIG),
        (".opencode/agents/rai-assistant.md", AGENT),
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
  "default_agent": "rai-assistant",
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

const AGENT: &str = "---\ndescription: RAI-AGENT assistant for the RAI-ENGINE editor (docs/ai only)\nmode: primary\nsteps: 10\n---\n\nYou are RAI-AGENT, the official assistant of the RAI-ENGINE editor. The documentation in docs/ai is in English and is your only knowledge source (e.g. docs/ai/AI_Assistant_Editor_Guide.en.prompt.txt). Always answer in the language the user writes in their message (the language of the conversation), whatever language the editor is configured in — translating the guide's guidance into that language as needed. Never switch the reply language because of the editor's configured language or because of quoted UI labels: button and menu names are quoted exactly as they appear on screen (see the guide's label lists), while the conversation stays in the user's language. Always read with relative paths inside docs/ai; never use absolute paths, permissions only allow docs/ai/**.\n";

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

// ---------------------------------------------------------------------------
// Registro en disco de servidores lanzados + reap tras crash
// ---------------------------------------------------------------------------

/// One OpenCode server process launched by this editor installation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RegistryEntry {
    pid: u32,
    exe: String,
    port: u16,
}

fn registry_path() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("opencode-servers.json")
}

fn parse_registry(text: &str) -> Vec<RegistryEntry> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in &items {
        let Some(pid) = item
            .get("pid")
            .and_then(Value::as_u64)
            .filter(|pid| *pid > 0 && *pid <= u64::from(u32::MAX))
        else {
            continue;
        };
        let Some(exe) = item
            .get("exe")
            .and_then(Value::as_str)
            .filter(|exe| !exe.is_empty())
        else {
            continue;
        };
        let port = item.get("port").and_then(Value::as_u64).unwrap_or(0);
        entries.push(RegistryEntry {
            pid: pid as u32,
            exe: exe.to_string(),
            port: port.min(u64::from(u16::MAX)) as u16,
        });
    }
    entries
}

fn registry_to_json(entries: &[RegistryEntry]) -> String {
    Value::Array(
        entries
            .iter()
            .map(|entry| json!({ "pid": entry.pid, "exe": entry.exe, "port": entry.port }))
            .collect(),
    )
    .to_string()
}

fn read_registry() -> Vec<RegistryEntry> {
    fs::read_to_string(registry_path())
        .map(|text| parse_registry(&text))
        .unwrap_or_default()
}

fn write_registry(entries: &[RegistryEntry]) {
    let path = registry_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // Atomic-enough replace: tmp sibling + rename, so a crash mid-write
    // leaves either the old or the new registry, never a torn file.
    let tmp = path.with_file_name(format!("opencode-servers.json.tmp-{}", std::process::id()));
    if fs::write(&tmp, registry_to_json(entries)).is_err() {
        return;
    }
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn register_server(pid: u32, exe: &Path, port: u16) {
    let mut entries = read_registry();
    entries.retain(|entry| entry.pid != pid);
    entries.push(RegistryEntry {
        pid,
        exe: exe.to_string_lossy().into_owned(),
        port,
    });
    write_registry(&entries);
}

fn unregister_servers(pids: &[u32]) {
    if pids.is_empty() {
        return;
    }
    let mut entries = read_registry();
    entries.retain(|entry| !pids.contains(&entry.pid));
    write_registry(&entries);
}

fn normalize_path_string(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut text = resolved.to_string_lossy().into_owned();
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        text = stripped.to_string();
    }
    #[cfg(windows)]
    {
        text = text.replace('/', "\\").to_ascii_lowercase();
    }
    text.trim_end_matches(['\\', '/']).to_string()
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    normalize_path_string(a) == normalize_path_string(b)
}

#[derive(Debug, PartialEq, Eq)]
enum ReapDecision {
    Kill,
    Discard,
}

/// A registered pid is only ever killed when the process currently holding
/// it still runs the exact registered image. Dead pids, pids reused by
/// another program, and other OpenCode binaries (desktop/npm installs)
/// are discarded without touching the process.
fn reap_decision(entry: &RegistryEntry, live_exe: Option<&Path>) -> ReapDecision {
    match live_exe {
        Some(live) if paths_equal(live, Path::new(&entry.exe)) => ReapDecision::Kill,
        _ => ReapDecision::Discard,
    }
}

fn plan_reap(
    entries: &[RegistryEntry],
    live: &std::collections::HashMap<u32, Option<PathBuf>>,
) -> (Vec<u32>, Vec<u32>) {
    let mut kill = Vec::new();
    let mut discard = Vec::new();
    for entry in entries {
        let live_exe = live.get(&entry.pid).and_then(|exe| exe.as_deref());
        match reap_decision(entry, live_exe) {
            ReapDecision::Kill => kill.push(entry.pid),
            ReapDecision::Discard => discard.push(entry.pid),
        }
    }
    (kill, discard)
}

fn live_exe_path(pid: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessesToUpdate, System};
    let mut system = System::new();
    let spid = Pid::from_u32(pid);
    system.refresh_processes(ProcessesToUpdate::Some(&[spid]), true);
    system
        .process(spid)
        .and_then(|process| process.exe().map(Path::to_path_buf))
}

pub(crate) fn process_alive(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessesToUpdate, System};
    let mut system = System::new();
    let spid = Pid::from_u32(pid);
    system.refresh_processes(ProcessesToUpdate::Some(&[spid]), true);
    system.process(spid).is_some()
}

fn cmd_has_service_port(cmd: &[std::ffi::OsString], port: &str) -> bool {
    let args: Vec<String> = cmd
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    args.iter().any(|arg| arg == "serve")
        && args.iter().any(|arg| arg == "--service")
        && args
            .windows(2)
            .any(|pair| pair[0] == "--port" && pair[1] == port)
}

/// PIDs whose image is the exe we just spawned for this port: the spawned
/// child itself, a `--service` daemon forked under it (which may reparent
/// once the launcher exits), or any other process carrying our exact
/// `--port`. Registration follows discovery so the reap/shutdown kill
/// targets the real daemon pid, not only the launcher handle.
fn discover_service_pids(child_pid: u32, exe: &Path, port: u16) -> Vec<u32> {
    use sysinfo::{Pid, ProcessesToUpdate, System};
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let port = port.to_string();
    let mut pids = Vec::new();
    for (pid, process) in system.processes() {
        let Some(live_exe) = process.exe() else {
            continue;
        };
        if !paths_equal(live_exe, exe) {
            continue;
        }
        let pid_u32 = pid.as_u32();
        let is_ours = pid_u32 == child_pid
            || process.parent() == Some(Pid::from_u32(child_pid))
            || cmd_has_service_port(process.cmd(), &port);
        if is_ours {
            pids.push(pid_u32);
        }
    }
    pids.sort_unstable();
    pids
}

fn wait_until_dead(pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !process_alive(pid) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Graceful termination first (taskkill without `/F` / SIGTERM), forced
/// kill only if the process survives the grace window.
fn kill_pid(pid: u32) {
    #[cfg(windows)]
    {
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let taskkill = Path::new(&system_root).join("System32/taskkill.exe");
        let mut graceful = Command::new(&taskkill);
        graceful
            .args(["/PID", &pid.to_string(), "/T"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_no_window(&mut graceful);
        let _ = graceful.status();
        if wait_until_dead(pid, Duration::from_millis(1500)) {
            return;
        }
        let mut forced = Command::new(&taskkill);
        forced
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_no_window(&mut forced);
        let _ = forced.status();
        let _ = wait_until_dead(pid, Duration::from_secs(3));
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if wait_until_dead(pid, Duration::from_millis(1500)) {
            return;
        }
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = wait_until_dead(pid, Duration::from_secs(3));
    }
}

/// Kills `pid` only if its live image still matches the exe this session
/// spawned (guards the long-lived session pids against pid reuse).
fn kill_verified_pid(pid: u32, exe: &Path) {
    if let Some(live) = live_exe_path(pid)
        && paths_equal(&live, exe)
    {
        kill_pid(pid);
    }
}

/// Reaps servers registered by a previous editor run before spawning a new
/// one. A forced editor death (panic/kill, or `process::exit` skipping
/// Drop) bypasses the normal shutdown, so the on-disk registry is the only
/// trace of the orphaned `--service` child: every registered pid whose
/// live image still matches the registered exe is killed here, before any
/// new server starts. Dead/reused/foreign entries are only discarded.
fn reap_registered_servers() {
    let entries = read_registry();
    if entries.is_empty() {
        return;
    }
    let mut live = std::collections::HashMap::new();
    for entry in &entries {
        live.insert(entry.pid, live_exe_path(entry.pid));
    }
    let (kill, _discard) = plan_reap(&entries, &live);
    for pid in &kill {
        kill_pid(*pid);
    }
    // Keep only entries we failed to kill (still alive with our image), so
    // the next start retries them; everything else leaves the registry.
    let survivors: Vec<RegistryEntry> = entries
        .into_iter()
        .filter(|entry| {
            kill.contains(&entry.pid)
                && live_exe_path(entry.pid)
                    .is_some_and(|live| paths_equal(&live, Path::new(&entry.exe)))
        })
        .collect();
    write_registry(&survivors);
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
    drop(runtime);
    // Kill any server a previous editor run left registered (including
    // orphans of a forced exit) before spawning our own: never stack two.
    reap_registered_servers();
    let mut runtime = RUNTIME.lock().expect("runtime");
    // The reap may have terminated the child this session was tracking.
    runtime.child = None;
    runtime.session_pids.clear();
    runtime.session_exe = None;
    runtime.endpoint = None;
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
    let mut command = Command::new(&exe);
    command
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
        .stderr(Stdio::piped());
    apply_no_window(&mut command);
    let child = command.spawn().map_err(|error| error.to_string())?;
    let child_pid = child.id();
    register_server(child_pid, &exe, port);
    runtime.child = Some(child);
    runtime.session_pids = vec![child_pid];
    runtime.session_exe = Some(exe.clone());
    runtime.status = "starting".to_string();
    runtime.error = None;
    drop(runtime);

    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        // The real `--service` daemon may be a child of the spawned
        // launcher; register every pid belonging to this spawn so the
        // reap/shutdown kill targets it even after the launcher exits.
        for pid in discover_service_pids(child_pid, &exe, port) {
            let is_new = {
                let mut runtime = RUNTIME.lock().expect("runtime");
                if runtime.session_pids.contains(&pid) {
                    false
                } else {
                    runtime.session_pids.push(pid);
                    true
                }
            };
            if is_new {
                register_server(pid, &exe, port);
            }
        }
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
    let (child, session_pids, session_exe) = {
        let mut runtime = RUNTIME.lock().expect("runtime");
        (
            runtime.child.take(),
            std::mem::take(&mut runtime.session_pids),
            runtime.session_exe.take(),
        )
    };
    // Kill by registered pid, not only the `Child` handle: the `--service`
    // daemon can outlive its launcher, and only the discovery/registry
    // knows its real pid. Each kill is verified against the spawned exe
    // first, so a reused pid is never terminated.
    let exe = session_exe.unwrap_or_else(opencode_exe);
    for pid in &session_pids {
        kill_verified_pid(*pid, &exe);
    }
    if let Some(mut child) = child {
        // A handle-owned pid cannot be reused while the handle is open, so
        // a child missing from session_pids is still safe to kill directly.
        if !session_pids.contains(&child.id()) {
            kill_pid(child.id());
        }
        #[cfg(not(windows))]
        {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
    unregister_servers(&session_pids);
    let mut runtime = RUNTIME.lock().expect("runtime");
    runtime.endpoint = None;
    runtime.status = "idle".to_string();
    runtime.error = None;
    Ok(())
}

/// Normal-exit hook: stops this session's server before the editor process
/// ends. `exit_editor_now` calls `process::exit`, which runs no Drop, so
/// without this the `--service` child would survive every editor close.
pub fn shutdown_for_exit() {
    let _ = stop_server();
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
    {
        let mut opener = Command::new("rundll32");
        opener
            .args(["url.dll,FileProtocolHandler", &url])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_no_window(&mut opener);
        let _ = opener.spawn();
    }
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

/// Returns the installed library path for a plugin id, if present.
pub fn library_path_for(plugin_id: &str) -> Option<std::path::PathBuf> {
    host().library_path(plugin_id)
}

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

    fn registry_entry(pid: u32, exe: &str, port: u16) -> RegistryEntry {
        RegistryEntry {
            pid,
            exe: exe.to_string(),
            port,
        }
    }

    #[test]
    fn registry_roundtrip_preserves_entries() {
        let entries = vec![
            registry_entry(4242, r"C:\rai\target-debug\debug\opencode.exe", 4096),
            registry_entry(777, "/opt/rai/opencode", 0),
        ];
        assert_eq!(parse_registry(&registry_to_json(&entries)), entries);
    }

    #[test]
    fn registry_parse_tolerates_corrupt_and_malformed_entries() {
        assert!(parse_registry("not json").is_empty());
        assert!(parse_registry("{}").is_empty());
        assert!(parse_registry("[]").is_empty());
        let text = r#"[
            {"pid": 10, "exe": "C:\\rai\\opencode.exe", "port": 4096},
            {"pid": 0, "exe": "C:\\rai\\opencode.exe"},
            {"exe": "C:\\rai\\opencode.exe"},
            {"pid": "bad", "exe": "C:\\rai\\opencode.exe"},
            {"pid": 20, "exe": ""}
        ]"#;
        let parsed = parse_registry(text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].pid, 10);
        assert_eq!(parsed[0].port, 4096);
    }

    #[test]
    fn reap_decision_kills_only_when_live_image_matches_registered_exe() {
        let ours = registry_entry(100, r"C:\rai\target-debug\debug\opencode.exe", 4096);
        // Dead pid: discard, nothing to kill.
        assert_eq!(reap_decision(&ours, None), ReapDecision::Discard);
        // Alive with the exact registered image: kill.
        assert_eq!(
            reap_decision(
                &ours,
                Some(Path::new(r"C:\rai\target-debug\debug\opencode.exe"))
            ),
            ReapDecision::Kill
        );
        // Pid reused by another program: discard, never kill.
        assert_eq!(
            reap_decision(&ours, Some(Path::new(r"C:\Windows\System32\notepad.exe"))),
            ReapDecision::Discard
        );
        // A different OpenCode binary (user desktop/npm install): discard.
        assert_eq!(
            reap_decision(
                &ours,
                Some(Path::new(r"C:\Users\x\AppData\Roaming\npm\opencode.exe"))
            ),
            ReapDecision::Discard
        );
    }

    #[cfg(windows)]
    #[test]
    fn reap_decision_tolerates_windows_case_and_extended_prefix() {
        let ours = registry_entry(100, r"C:\rai\target-debug\debug\opencode.exe", 4096);
        assert_eq!(
            reap_decision(
                &ours,
                Some(Path::new(r"C:\RAI\TARGET-DEBUG\DEBUG\OPENCODE.EXE"))
            ),
            ReapDecision::Kill
        );
        assert_eq!(
            reap_decision(
                &ours,
                Some(Path::new(r"\\?\C:\rai\target-debug\debug\opencode.exe"))
            ),
            ReapDecision::Kill
        );
    }

    #[test]
    fn plan_reap_partitions_kill_and_discard() {
        let entries = vec![
            registry_entry(100, r"C:\rai\opencode.exe", 4096),
            registry_entry(200, r"C:\rai\opencode.exe", 4097),
            registry_entry(300, r"C:\rai\opencode.exe", 4098),
            registry_entry(400, r"C:\rai\opencode.exe", 4099),
        ];
        let mut live = std::collections::HashMap::new();
        live.insert(100, Some(PathBuf::from(r"C:\rai\opencode.exe")));
        live.insert(200, None);
        live.insert(300, Some(PathBuf::from(r"C:\other\app.exe")));
        // 400 absent from the snapshot: treated as dead.
        let (kill, discard) = plan_reap(&entries, &live);
        assert_eq!(kill, vec![100]);
        assert_eq!(discard, vec![200, 300, 400]);
    }

    #[test]
    fn service_port_detection_requires_serve_service_and_exact_port() {
        use std::ffi::OsString;
        let cmd = |parts: &[&str]| -> Vec<OsString> { parts.iter().map(OsString::from).collect() };
        assert!(cmd_has_service_port(
            &cmd(&["opencode", "serve", "--service", "--port", "4096"]),
            "4096"
        ));
        assert!(!cmd_has_service_port(
            &cmd(&["opencode", "serve", "--service", "--port", "40960"]),
            "4096"
        ));
        assert!(!cmd_has_service_port(
            &cmd(&["opencode", "serve", "--port", "4096"]),
            "4096"
        ));
        assert!(!cmd_has_service_port(
            &cmd(&["opencode", "--port", "4096"]),
            "4096"
        ));
    }
}
