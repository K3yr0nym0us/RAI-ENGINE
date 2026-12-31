//! Lightweight breadcrumbs and crash-log helpers for diagnosing editor and
//! RAI-AGENT / OpenCode failures. The ring stays bounded and is dumped by the
//! panic hook installed in `host::run`.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BREADCRUMBS: usize = 160;
/// Persistent crash log stays bounded; the previous file is kept as `.old`.
const MAX_CRASH_LOG_BYTES: u64 = 2 * 1024 * 1024;

static BREADCRUMBS: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(MAX_BREADCRUMBS)));
static ASSISTANT_UI_DISABLED: AtomicBool = AtomicBool::new(false);
static CURSOR: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];

/// Last pointer position in physical window pixels (cheap, no allocation).
pub(crate) fn record_cursor(x: f64, y: f64) {
    CURSOR[0].store(x.clamp(0.0, 1_000_000.0) as i32, Ordering::Relaxed);
    CURSOR[1].store(y.clamp(0.0, 1_000_000.0) as i32, Ordering::Relaxed);
}

/// Last pointer position, if the editor received any cursor event.
pub(crate) fn cursor() -> Option<(i32, i32)> {
    let x = CURSOR[0].load(Ordering::Relaxed);
    let y = CURSOR[1].load(Ordering::Relaxed);
    (x != 0 || y != 0).then_some((x, y))
}

/// Records one short, bounded event for the crash log.
pub(crate) fn breadcrumb(scope: &str, message: impl AsRef<str>) {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let message: String = message
        .as_ref()
        .chars()
        .map(|ch| if matches!(ch, '\n' | '\r') { ' ' } else { ch })
        .take(240)
        .collect();
    let line = format!("{millis} [{scope}] {message}");
    if let Ok(mut ring) = BREADCRUMBS.lock() {
        if ring.len() == MAX_BREADCRUMBS {
            ring.pop_front();
        }
        ring.push_back(line);
    }
}

/// Snapshot of the most recent breadcrumbs, oldest first.
pub(crate) fn history() -> Vec<String> {
    BREADCRUMBS
        .try_lock()
        .map(|ring| ring.iter().cloned().collect())
        .unwrap_or_default()
}

/// Path of the persistent panic/crash log.
pub(crate) fn crash_log_path() -> PathBuf {
    rai_engine_core::platform::user_data_dir()
        .join("logs")
        .join("editor-crash.log")
}

/// Rotates the crash log to `.old` when it grows past the bound.
pub(crate) fn rotate_crash_log_if_needed(extra_bytes: u64) {
    let path = crash_log_path();
    let too_big = std::fs::metadata(&path)
        .map(|metadata| metadata.len().saturating_add(extra_bytes) > MAX_CRASH_LOG_BYTES)
        .unwrap_or(false);
    if !too_big {
        return;
    }
    let mut old = path.clone().into_os_string();
    old.push(".old");
    let old = PathBuf::from(old);
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::rename(&path, &old);
}

/// Appends text to the persistent crash log, ignoring I/O failures.
pub(crate) fn append_crash_log(text: &str) {
    let path = crash_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    rotate_crash_log_if_needed(text.len() as u64);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = file.write_all(text.as_bytes());
    }
}

/// True once the RAI-AGENT UI has panicked and was disabled for this session.
pub(crate) fn assistant_ui_disabled() -> bool {
    ASSISTANT_UI_DISABLED.load(Ordering::Relaxed)
}

/// Marks the RAI-AGENT UI as disabled after a caught panic.
pub(crate) fn disable_assistant_ui() {
    ASSISTANT_UI_DISABLED.store(true, Ordering::Relaxed);
}
