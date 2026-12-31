use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

#[cfg(windows)]
use super::super::process::apply_no_window;
use super::ASSISTANT_ID;
use super::child_guard::{ProcessTreeGuard, spawn_tied};
use super::child_output;
use super::install::activate_assistant;
use super::paths::{
    active_discovery_path, assistant_bin_dir, resolved_opencode_exe, service_project_file,
    workspace_dir, workspace_dir_for, xdg_dir,
};
use super::process::{
    basic_auth, discover_service_pids, free_port, kill_pid, kill_verified_pid, probe,
    read_registry_entries, read_service_registration, reap_registered_servers, register_server,
    unregister_servers,
};
use super::project_scope::ProjectScope;
use super::state::{is_enabled, is_installed};
use crate::editor::diagnostics;

#[derive(Default)]
pub(super) struct RuntimeState {
    child: Option<Child>,
    /// Kills the child and its descendants when dropped or when the editor
    /// dies, however it dies.
    guard: Option<ProcessTreeGuard>,
    /// PIDs registered for the server spawned by this session (the spawned
    /// child plus any `--service` daemon discovered under it).
    session_pids: Vec<u32>,
    session_exe: Option<PathBuf>,
    endpoint: Option<(String, String)>,
    status: String,
    error: Option<String>,
    block_new_server: bool,
    pub(super) cancel: Arc<AtomicBool>,
}

pub(super) static RUNTIME: LazyLock<Mutex<RuntimeState>> = LazyLock::new(|| {
    Mutex::new(RuntimeState {
        status: "idle".to_string(),
        ..RuntimeState::default()
    })
});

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

/// Single-flight guard: the startup auto-start and the settings Start
/// button must never spawn two server children at once.
static SERVER_START_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub(super) fn start_server() -> Result<(), String> {
    if SERVER_START_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    diagnostics::breadcrumb("opencode", "server start requested");
    let result = start_server_inner();
    if let Err(error) = &result {
        diagnostics::breadcrumb("opencode", format!("server start failed: {error}"));
    }
    SERVER_START_IN_FLIGHT.store(false, Ordering::SeqCst);
    result
}

/// Starts the server on a background thread (editor startup readiness);
/// failures land in the runtime status/error the settings popup shows.
pub fn start_server_async() {
    if let Ok(handle) = std::thread::Builder::new()
        .name("rai-opencode-start".to_string())
        .spawn(|| {
            let result = std::panic::catch_unwind(|| {
                let _ = super::start_server();
            });
            if result.is_err() {
                diagnostics::breadcrumb("opencode", "server start thread panic caught");
            }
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
    let active = super::project_scope::active_scope();
    // A server left alive by a crashed editor for the SAME project is adopted
    // so its running subagents keep reporting to the reattached main session.
    // A server from another project is reaped below and its sessions stay
    // suspended on disk until that project is reopened.
    if read_service_project().as_deref() == Some(active.key.as_str())
        && let Some(registration) = read_service_registration()
        && probe(&registration)
    {
        let port = registration
            .0
            .trim_end_matches('/')
            .rsplit(':')
            .next()
            .and_then(|value| value.parse::<u16>().ok());
        let adopted: Vec<_> = read_registry_entries()
            .into_iter()
            .filter(|entry| Some(entry.port) == port)
            .collect();
        runtime.endpoint = Some(registration);
        runtime.status = "running".to_string();
        runtime.error = None;
        runtime.session_pids = adopted.iter().map(|entry| entry.pid).collect();
        runtime.session_exe = adopted.first().map(|entry| PathBuf::from(&entry.exe));
        diagnostics::breadcrumb("opencode", "server reused for same project");
        return Ok(());
    }
    drop(runtime);
    // Kill any server a previous editor run left registered (including
    // orphans of a forced exit) before spawning our own: never stack two.
    reap_registered_servers();
    let mut runtime = RUNTIME.lock().expect("runtime");
    // The reap may have terminated the child this session was tracking.
    runtime.child = None;
    runtime.guard = None;
    runtime.session_pids.clear();
    runtime.session_exe = None;
    runtime.endpoint = None;
    let Some(exe) = resolved_opencode_exe() else {
        let message = "OpenCode is not installed. Install it on your system and reopen the editor."
            .to_string();
        runtime.status = "error".to_string();
        runtime.error = Some(message.clone());
        return Err(message);
    };
    // The workspace/config is prepared on demand (idempotent).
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
    let (mut child, guard) = spawn_tied(&mut command).map_err(|error| error.to_string())?;
    child_output::drain(&mut child);
    let child_pid = child.id();
    register_server(child_pid, &exe, port);
    runtime.child = Some(child);
    runtime.guard = Some(guard);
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
            drop(runtime);
            write_service_project(&active.key);
            diagnostics::breadcrumb("opencode", "server ready");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = super::stop_server();
    let mut runtime = RUNTIME.lock().expect("runtime");
    runtime.status = "error".to_string();
    runtime.error = Some("OpenCode server did not become reachable in time".to_string());
    Err("OpenCode server did not become reachable in time".to_string())
}

pub(super) fn stop_server() -> Result<(), String> {
    diagnostics::breadcrumb("opencode", "server stop");
    let (child, guard, session_pids, session_exe) = {
        let mut runtime = RUNTIME.lock().expect("runtime");
        (
            runtime.child.take(),
            runtime.guard.take(),
            std::mem::take(&mut runtime.session_pids),
            runtime.session_exe.take(),
        )
    };
    // Kill by registered pid, not only the `Child` handle: the `--service`
    // daemon can outlive its launcher, and only the discovery/registry
    // knows its real pid. Each kill is verified against the spawned exe
    // first, so a reused pid is never terminated.
    if let Some(exe) = session_exe.as_deref() {
        for pid in &session_pids {
            kill_verified_pid(*pid, exe);
        }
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
    // Whatever the pid kills missed goes with the guard.
    drop(guard);
    unregister_servers(&session_pids);
    clear_service_project();
    let mut runtime = RUNTIME.lock().expect("runtime");
    runtime.endpoint = None;
    runtime.status = "idle".to_string();
    runtime.error = None;
    Ok(())
}

fn read_service_project() -> Option<String> {
    let text = fs::read_to_string(service_project_file()).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value
        .get("project")
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
}

fn write_service_project(key: &str) {
    let path = service_project_file();
    let Some(parent) = path.parent() else {
        return;
    };
    let _ = fs::create_dir_all(parent);
    let body = json!({ "project": key }).to_string();
    let tmp = path.with_file_name(format!(
        "opencode-service-project.json.tmp-{}",
        std::process::id()
    ));
    if fs::write(&tmp, body).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &path).is_err() {
        if path.exists() {
            let _ = fs::remove_file(&path);
            if fs::rename(&tmp, &path).is_ok() {
                return;
            }
        }
        let _ = fs::remove_file(&tmp);
    }
}

fn clear_service_project() {
    let _ = fs::remove_file(service_project_file());
}

/// Normal-exit hook: stops this session's server before the editor process
/// ends. `exit_editor_now` calls `process::exit`, which runs no Drop, so
/// without this the `--service` child would survive every editor close.
pub fn shutdown_for_exit() {
    // Pending assistant sends that never reached the agent must not deliver
    // after the editor is gone.
    if let Some(endpoint) = endpoint() {
        let sessions = ASSISTANT_SESSIONS
            .lock()
            .map(|sessions| sessions.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for session in sessions {
            let path = format!("/api/session/{session}/inbox");
            if let Ok(response) = api(&endpoint, &path, "GET", None) {
                let ids: Vec<String> = response
                    .get("data")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.get("id").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    let _ = api(
                        &endpoint,
                        &format!("/api/session/{session}/inbox/{id}"),
                        "DELETE",
                        None,
                    );
                }
            }
        }
    }
    let _ = super::stop_server();
}

static ASSISTANT_SESSIONS: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

pub(crate) fn assistant_track_session(session_id: &str) {
    if let Ok(mut sessions) = ASSISTANT_SESSIONS.lock() {
        sessions.insert(session_id.to_string());
    }
}

#[cfg(test)]
pub(crate) fn set_test_endpoint(value: Option<(String, String)>) {
    if let Ok(mut runtime) = RUNTIME.lock() {
        runtime.endpoint = value;
    }
}

pub fn server_running() -> bool {
    // Conservative on a poisoned mutex: a UI click must never panic here.
    RUNTIME
        .lock()
        .map(|runtime| runtime.status == "running" || runtime.status == "starting")
        .unwrap_or(false)
}

/// True once the endpoint is actually usable (not just spawning): session
/// reattachment must not race the startup probe and discard valid state.
pub fn server_ready() -> bool {
    RUNTIME
        .lock()
        .map(|runtime| runtime.status == "running" && runtime.endpoint.is_some())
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
        "PATCH" => ureq::patch(&url),
        "DELETE" => ureq::delete(&url),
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
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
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
    diagnostics::breadcrumb("opencode", format!("api {method} {path}"));
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    let result = api(&endpoint, path, method, body);
    if let Err(error) = &result {
        diagnostics::breadcrumb("opencode", format!("api {method} {path} failed: {error}"));
    }
    result
}

/// Directorio sandbox del asistente: `location.directory` de las sesiones.
pub(crate) fn assistant_workspace_dir() -> PathBuf {
    workspace_dir()
}

pub(crate) fn workspace_dir_for_scope(scope: &ProjectScope) -> PathBuf {
    workspace_dir_for(scope)
}

pub(crate) fn assistant_discovery_path() -> PathBuf {
    active_discovery_path()
}

pub(crate) fn prepare_active_workspace() -> Result<(), String> {
    super::paths::prepare_workspace()
}

/// Model chosen in the assistant settings popup, if any.
pub(crate) fn assistant_selected_model() -> Option<String> {
    super::preferences(ASSISTANT_ID)
        .get("selectedModel")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Single path-safe id segment (starts alphanumeric; letters, digits, `-`,
/// `_`, `.` only), so `.`/`..`/unsafe ids never reach a route.
fn path_safe_id(id: &str) -> bool {
    let mut chars = id.chars();
    let leading_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    leading_ok
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Credential id of an integration in a GET /api/credential payload
/// (`{data: Credential.Entry[]}`). With `active_only` only active credentials
/// count (connected indicator); disconnect lookup may fall back to any entry.
/// Malformed entries are tolerated (skipped).
fn credential_id(response: &Value, integration: &str, active_only: bool) -> Option<String> {
    let list = response.get("data")?.as_array()?;
    let is_integration =
        |entry: &Value| entry.get("integrationID").and_then(Value::as_str) == Some(integration);
    let id_of = |entry: &Value| -> Option<String> {
        let id = entry.get("id")?.as_str()?;
        if path_safe_id(id) {
            Some(id.to_string())
        } else {
            None
        }
    };
    let active = list
        .iter()
        .filter(|entry| {
            is_integration(entry) && entry.get("active").and_then(Value::as_bool) == Some(true)
        })
        .find_map(id_of);
    if active_only {
        active
    } else {
        active.or_else(|| {
            list.iter()
                .filter(|entry| is_integration(entry))
                .find_map(id_of)
        })
    }
}

pub(super) fn go_credential_id(response: &Value, active_only: bool) -> Option<String> {
    credential_id(response, "opencode-go", active_only)
}

pub(super) fn opencode_credential_id(response: &Value, active_only: bool) -> Option<String> {
    credential_id(response, "opencode", active_only)
}

/// Persisted assistant settings plus the live connection state of OpenCode Go
/// and the OpenCode account. Connected flags are derived live from
/// GET /api/credential on every bootstrap/poll; the persisted `goConnected`
/// flag is only an offline cache fallback when the credential fetch fails.
pub fn assistant_settings() -> Value {
    let prefs = super::preferences(ASSISTANT_ID);
    let credentials =
        endpoint().and_then(|endpoint| api(&endpoint, "/api/credential", "GET", None).ok());
    let go_connected = credentials
        .as_ref()
        .map(|value| go_credential_id(value, true).is_some())
        .unwrap_or_else(|| {
            prefs
                .get("goConnected")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        });
    let opencode_connected = credentials
        .as_ref()
        .is_some_and(|value| opencode_credential_id(value, true).is_some());
    json!({
        "selectedModel": prefs.get("selectedModel").cloned().unwrap_or(Value::Null),
        "goConnected": go_connected,
        "opencodeConnected": opencode_connected,
    })
}

/// Free-model detection for one catalog entry: EVERY numeric cost leaf
/// must be zero (input, output, cache.read, cache.write). Current live
/// servers send `cost` as an ARRAY of per-token-type entries; the object
/// form is accepted defensively. Checking only `input` would label
/// input-free/output-paid models as free.
pub(super) fn model_is_free(model: &Value) -> bool {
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
pub(super) fn parse_model_options(models: &[Value]) -> Vec<Value> {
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
    super::update_preferences(ASSISTANT_ID, json!({ "selectedModel": model }));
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
    super::update_preferences(ASSISTANT_ID, json!({ "goConnected": true }));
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
    super::update_preferences(ASSISTANT_ID, json!({ "goConnected": false }));
    Ok(())
}

/// Replies to a pending OpenCode permission request (`once`, `always` or
/// `reject`). Ids are validated as single path-safe segments before reaching
/// the reply route.
pub fn reply_permission(session_id: &str, request_id: &str, decision: &str) -> Result<(), String> {
    if !path_safe_id(session_id) || !path_safe_id(request_id) {
        return Err("Invalid permission request".to_string());
    }
    if !matches!(decision, "once" | "always" | "reject") {
        return Err("Invalid permission decision".to_string());
    }
    let endpoint = endpoint().ok_or_else(|| "OpenCode server is not running".to_string())?;
    match api_expect_empty(
        &endpoint,
        &format!("/api/session/{session_id}/permission/{request_id}/reply"),
        "POST",
        Some(json!({ "decision": decision })),
    ) {
        Ok(()) => Ok(()),
        // The request vanished (already resolved, session gone, or stale card
        // after Stop): treating it as resolved removes the card instead of
        // leaving a stuck error.
        Err(error) if error.contains("status code 404") || error.contains("404 Not Found") => {
            Ok(())
        }
        Err(_) => Err("Permission reply failed".to_string()),
    }
}

/// Opens the official OpenCode website so the user can install the CLI.
pub fn open_opencode_install_page() -> Result<(), String> {
    open_url("https://opencode.ai")
}

fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Invalid URL".to_string());
    }
    #[cfg(windows)]
    {
        let mut opener = Command::new("rundll32");
        opener
            .args(["url.dll,FileProtocolHandler", url])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_no_window(&mut opener);
        opener
            .spawn()
            .map_err(|_| "Could not open the web browser".to_string())?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not open the web browser".to_string())?;
    }
    Ok(())
}

/// Browser URL of an OAuth device attempt (`{location, data:{url,...}}`
/// per the server's Integration.AttemptEncoded schema), validated to
/// http(s) before it ever reaches a shell opener.
pub(super) fn login_url_from_response(response: &Value) -> Option<String> {
    let url = response.get("data")?.get("url")?.as_str()?;
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Some(url.to_string())
    } else {
        None
    }
}

/// Starts the OpenCode account device-OAuth login (opens the browser).
/// Real route (server OpenAPI): POST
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
    let _ = open_url(&url);
    Ok(())
}
