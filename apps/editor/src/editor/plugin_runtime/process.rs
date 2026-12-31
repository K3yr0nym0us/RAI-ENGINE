use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(windows)]
use super::super::process::apply_no_window;
use base64::Engine as _;
use serde_json::{Value, json};

use super::ASSISTANT_ID;
use super::paths::service_json;

pub(super) fn basic_auth(password: &str) -> String {
    let credentials = format!("opencode:{password}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(credentials)
    )
}

pub(super) fn read_service_registration() -> Option<(String, String)> {
    let value: Value = serde_json::from_str(&fs::read_to_string(service_json()).ok()?).ok()?;
    let url = value.get("url")?.as_str()?.to_string();
    let password = value.get("password")?.as_str()?.to_string();
    Some((url, password))
}

pub(super) fn probe(endpoint: &(String, String)) -> bool {
    let url = format!("{}/api/info", endpoint.0.trim_end_matches('/'));
    ureq::get(&url)
        .timeout(Duration::from_secs(2))
        .set("Authorization", &basic_auth(&endpoint.1))
        .call()
        .map(|response| response.status() < 500)
        .unwrap_or(false)
}

pub(super) fn free_port() -> u16 {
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
pub(super) struct RegistryEntry {
    pub(super) pid: u32,
    pub(super) exe: String,
    pub(super) port: u16,
}

fn registry_path() -> PathBuf {
    super::plugin_dir(ASSISTANT_ID).join("opencode-servers.json")
}

pub(super) fn parse_registry(text: &str) -> Vec<RegistryEntry> {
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

pub(super) fn registry_to_json(entries: &[RegistryEntry]) -> String {
    Value::Array(
        entries
            .iter()
            .map(|entry| json!({ "pid": entry.pid, "exe": entry.exe, "port": entry.port }))
            .collect(),
    )
    .to_string()
}

pub(super) fn read_registry_entries() -> Vec<RegistryEntry> {
    fs::read_to_string(registry_path())
        .map(|text| parse_registry(&text))
        .unwrap_or_default()
}

fn read_registry() -> Vec<RegistryEntry> {
    read_registry_entries()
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

pub(super) fn register_server(pid: u32, exe: &Path, port: u16) {
    let mut entries = read_registry();
    entries.retain(|entry| entry.pid != pid);
    entries.push(RegistryEntry {
        pid,
        exe: exe.to_string_lossy().into_owned(),
        port,
    });
    write_registry(&entries);
}

pub(super) fn unregister_servers(pids: &[u32]) {
    if pids.is_empty() {
        return;
    }
    let mut entries = read_registry();
    entries.retain(|entry| !pids.contains(&entry.pid));
    write_registry(&entries);
}

pub(super) fn normalize_path_string(path: &Path) -> String {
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
pub(super) enum ReapDecision {
    Kill,
    Discard,
}

/// A registered pid is only ever killed when the process currently holding
/// it still runs the exact registered image. Dead pids, pids reused by
/// another program, and other OpenCode binaries (desktop/npm installs)
/// are discarded without touching the process.
pub(super) fn reap_decision(entry: &RegistryEntry, live_exe: Option<&Path>) -> ReapDecision {
    match live_exe {
        Some(live) if paths_equal(live, Path::new(&entry.exe)) => ReapDecision::Kill,
        _ => ReapDecision::Discard,
    }
}

pub(super) fn plan_reap(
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

pub(super) fn cmd_has_service_port(cmd: &[std::ffi::OsString], port: &str) -> bool {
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
pub(super) fn discover_service_pids(child_pid: u32, exe: &Path, port: u16) -> Vec<u32> {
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
pub(super) fn kill_pid(pid: u32) {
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
pub(super) fn kill_verified_pid(pid: u32, exe: &Path) {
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
pub(super) fn reap_registered_servers() {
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
