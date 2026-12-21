//! Utilidades de plataforma compartidas por los motores.

use std::path::PathBuf;

/// Directorio de datos de usuario de RAI-ENGINE (plugins, preferencias).
///
/// Windows: `%APPDATA%/RAI-ENGINE` (o `rai-engine` si es el que existe).
/// Linux: `$XDG_CONFIG_HOME/RAI-ENGINE` o `~/.config/RAI-ENGINE`.
pub fn user_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        for name in ["RAI-ENGINE", "rai-engine"] {
            let dir = appdata.join(name);
            if dir.exists() {
                return dir;
            }
        }
        appdata.join("RAI-ENGINE")
    }
    #[cfg(not(windows))]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".config"));
        config_home.join("RAI-ENGINE")
    }
}

/// File name of the shared OpenCode update-status signal written by the
/// launcher updater and read by the editor (see [`OpenCodeUpdateStatus`]).
pub const OPENCODE_UPDATE_STATUS_FILE_NAME: &str = "opencode-update-status.json";

/// Heartbeat window for in-progress update phases: a `checking` /
/// `downloading` / `applying` status stops counting as "update running"
/// once its last write is older than this, so a stale file left by a dead
/// launcher can never hide the assistant mascot forever.
pub const OPENCODE_UPDATE_STALE_AFTER_MS: u64 = 30_000;

/// How far into the future an update-status timestamp may lie and still
/// count as fresh (same-machine readers/writers; guards manual/simulated
/// files and small clock skew). Beyond it the heartbeat is not trusted.
const OPENCODE_UPDATE_CLOCK_SKEW_MS: u64 = 5_000;

/// Path of the OpenCode update-status signal inside [`user_data_dir`],
/// shared by the launcher (writer) and the editor (reader).
pub fn opencode_update_status_path() -> PathBuf {
    user_data_dir().join(OPENCODE_UPDATE_STATUS_FILE_NAME)
}

/// Current time as milliseconds since the Unix epoch (0 if unavailable).
pub fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Phase of the launcher's background OpenCode update check, as persisted
/// in [`OpenCodeUpdateStatus`]. `Ready` and `Failed` are terminal for the
/// current check; the other three are in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenCodeUpdatePhase {
    Checking,
    Downloading,
    Applying,
    Ready,
    Failed,
}

impl OpenCodeUpdatePhase {
    /// Stable string persisted in the status file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Downloading => "downloading",
            Self::Applying => "applying",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }

    /// Parses a persisted phase string; unknown values return `None`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "checking" => Some(Self::Checking),
            "downloading" => Some(Self::Downloading),
            "applying" => Some(Self::Applying),
            "ready" => Some(Self::Ready),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// True while the check is still running (heartbeat expected).
    pub const fn is_in_progress(self) -> bool {
        matches!(self, Self::Checking | Self::Downloading | Self::Applying)
    }
}

/// Shared OpenCode update state: the launcher updater writes it (atomically,
/// best-effort) on every phase transition and the editor reads it to defer
/// showing the assistant mascot while an update is running. Absent,
/// unreadable or stale-heartbeat statuses all mean "no update running".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenCodeUpdateStatus {
    pub phase: OpenCodeUpdatePhase,
    /// Unix milliseconds of the last write/heartbeat.
    pub updated_unix_ms: u64,
    /// Pid of the writing process (the launcher), when known.
    pub pid: Option<u32>,
    /// Download progress 0..=100 while `Downloading`, when the total size
    /// is known.
    pub progress_percent: Option<u8>,
}

impl OpenCodeUpdateStatus {
    /// Status stamped for an immediate write by this process.
    pub fn new(phase: OpenCodeUpdatePhase, progress_percent: Option<u8>) -> Self {
        Self {
            phase,
            updated_unix_ms: now_unix_ms(),
            pid: Some(std::process::id()),
            progress_percent: progress_percent.map(|percent| percent.min(100)),
        }
    }

    /// True only for an in-progress phase whose heartbeat is fresh at
    /// `now_unix_ms` (see [`OPENCODE_UPDATE_STALE_AFTER_MS`]).
    pub fn is_fresh_in_progress(&self, now_unix_ms: u64) -> bool {
        if !self.phase.is_in_progress() {
            return false;
        }
        if self.updated_unix_ms > now_unix_ms {
            return self.updated_unix_ms - now_unix_ms <= OPENCODE_UPDATE_CLOCK_SKEW_MS;
        }
        now_unix_ms - self.updated_unix_ms <= OPENCODE_UPDATE_STALE_AFTER_MS
    }

    /// Serializes to the simple JSON persisted in the status file.
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "phase": self.phase.as_str(),
            "updated_unix_ms": self.updated_unix_ms,
            "pid": self.pid,
            "progress_percent": self.progress_percent.map(|percent| percent.min(100)),
        })
        .to_string()
    }

    /// Parses a status file body; malformed input returns `None` (callers
    /// treat that as "no update running", never as an error).
    pub fn from_json(text: &str) -> Option<Self> {
        // Tolerate a UTF-8 BOM, like the sidecar parser in the launcher.
        let value: serde_json::Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let phase = OpenCodeUpdatePhase::parse(value.get("phase")?.as_str()?)?;
        let updated_unix_ms = value.get("updated_unix_ms")?.as_u64()?;
        let pid = value
            .get("pid")
            .and_then(serde_json::Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok());
        let progress_percent = value
            .get("progress_percent")
            .and_then(serde_json::Value::as_u64)
            .map(|percent| percent.min(100) as u8);
        Some(Self {
            phase,
            updated_unix_ms,
            pid,
            progress_percent,
        })
    }
}

/// Icono de la aplicación (el mismo PNG que usa el launcher) incrustado en el binario.
///
/// Incrustarlo evita depender de rutas relativas distintas en desarrollo y en
/// el paquete de Velopack.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/RAI-ENGINE-LOGO.png");

/// Icono listo para `WindowAttributes::with_window_icon`.
pub fn app_window_icon() -> Option<winit::window::Icon> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let resized = image.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
}

/// Refresh rate del monitor actual de la ventana (Hz, m�nimo 1). Fallback 60 Hz.
pub fn monitor_refresh_hz(window: &winit::window::Window) -> u32 {
    window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .map(|millihertz| ((millihertz as f64 / 1000.0).round() as u32).max(1))
        .unwrap_or(60)
}

/// Windows `CREATE_NO_WINDOW` flag value (0 on other platforms).
pub fn no_window_creation_flags() -> u32 {
    if cfg!(windows) { 0x0800_0000 } else { 0 }
}

/// Suppresses console allocation for child processes on Windows.
///
/// Console-subsystem children spawned from a GUI process would otherwise
/// allocate a visible console window unless this flag is set; piped stdio is
/// unaffected. No-op on non-Windows platforms.
pub fn apply_no_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(no_window_creation_flags());
    }
    #[cfg(not(windows))]
    let _ = (cmd, no_window_creation_flags());
}

#[cfg(target_os = "windows")]
pub fn query_ctrl_held_os() -> bool {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LCONTROL, VK_RCONTROL,
        };
        let left = (GetAsyncKeyState(VK_LCONTROL.0 as i32) as u16 & 0x8000) != 0;
        let right = (GetAsyncKeyState(VK_RCONTROL.0 as i32) as u16 & 0x8000) != 0;
        left || right
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_ctrl_held_os() -> bool {
    false
}

/// Effective Ctrl state for HUD drag snapping. On Windows the physical OS
/// query (`os_held`) is authoritative: the event-tracked field (`field_held`)
/// can stay stuck at `true` when a keyup is lost (focus moves to a modal
/// window or an egui text field, or the window loses focus), which would
/// make grid snapping permanent during drags. Off Windows there is no OS
/// query, so the event-tracked field still counts.
pub fn ctrl_snap_active(os_held: bool, field_held: bool) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = field_held;
        os_held
    }
    #[cfg(not(target_os = "windows"))]
    {
        os_held || field_held
    }
}

#[cfg(target_os = "windows")]
pub fn query_shift_held_os() -> bool {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LSHIFT, VK_RSHIFT};
        let left = (GetAsyncKeyState(VK_LSHIFT.0 as i32) as u16 & 0x8000) != 0;
        let right = (GetAsyncKeyState(VK_RSHIFT.0 as i32) as u16 & 0x8000) != 0;
        left || right
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_shift_held_os() -> bool {
    false
}

/// Effective Shift state for HUD drag snapping. Same rule as
/// [`ctrl_snap_active`]: on Windows the physical OS query (`os_held`, via
/// `GetAsyncKeyState` on VK_SHIFT) is authoritative over the event-tracked
/// field, which can stay stuck when a keyup never reaches the engine.
pub fn shift_snap_active(os_held: bool, field_held: bool) -> bool {
    ctrl_snap_active(os_held, field_held)
}

/// Restringe el cursor al rectángulo físico indicado (coordenadas de pantalla).
#[cfg(target_os = "windows")]
pub fn clip_cursor_to_rect(x: i32, y: i32, width: u32, height: u32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::ClipCursor;
    let rect = RECT {
        left: x,
        top: y,
        right: x.saturating_add(width as i32),
        bottom: y.saturating_add(height as i32),
    };
    unsafe {
        let _ = ClipCursor(Some(&rect as *const _));
    }
}

#[cfg(not(target_os = "windows"))]
pub fn clip_cursor_to_rect(
    window: &winit::window::Window,
    _x: i32,
    _y: i32,
    _width: u32,
    _height: u32,
) {
    use winit::window::CursorGrabMode;

    let _ = window
        .set_cursor_grab(CursorGrabMode::Locked)
        .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
}

/// Libera la restricción de cursor impuesta con [`clip_cursor_to_rect`].
pub fn release_cursor_clip() {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::ClipCursor;
        let _ = ClipCursor(None);
    }
    // En Linux el host libera `CursorGrabMode::None` sobre la ventana; se
    // conserva esta API sin argumentos porque también la usa el editor.
}

#[cfg(test)]
mod tests {
    use super::{
        OPENCODE_UPDATE_STALE_AFTER_MS, OpenCodeUpdatePhase, OpenCodeUpdateStatus, apply_no_window,
        ctrl_snap_active, no_window_creation_flags, opencode_update_status_path, shift_snap_active,
    };

    #[test]
    fn opencode_update_status_roundtrips_every_phase() {
        for phase in [
            OpenCodeUpdatePhase::Checking,
            OpenCodeUpdatePhase::Downloading,
            OpenCodeUpdatePhase::Applying,
            OpenCodeUpdatePhase::Ready,
            OpenCodeUpdatePhase::Failed,
        ] {
            let status = OpenCodeUpdateStatus {
                phase,
                updated_unix_ms: 1_700_000_000_000,
                pid: Some(4242),
                progress_percent: Some(37),
            };
            assert_eq!(
                OpenCodeUpdateStatus::from_json(&status.to_json()),
                Some(status),
                "phase {phase:?}"
            );
            assert_eq!(OpenCodeUpdatePhase::parse(phase.as_str()), Some(phase));
        }
        // Progress above 100 clamps instead of failing the parse.
        let over = OpenCodeUpdateStatus {
            phase: OpenCodeUpdatePhase::Downloading,
            updated_unix_ms: 1,
            pid: None,
            progress_percent: Some(250),
        };
        assert_eq!(
            OpenCodeUpdateStatus::from_json(&over.to_json()).map(|status| status.progress_percent),
            Some(Some(100))
        );
        assert!(opencode_update_status_path().ends_with("opencode-update-status.json"));
    }

    #[test]
    fn opencode_update_status_rejects_malformed_bodies() {
        assert_eq!(OpenCodeUpdateStatus::from_json(""), None);
        assert_eq!(OpenCodeUpdateStatus::from_json("not json"), None);
        assert_eq!(
            OpenCodeUpdateStatus::from_json(r#"{"phase":"downloading"}"#),
            None,
            "missing heartbeat timestamp"
        );
        assert_eq!(
            OpenCodeUpdateStatus::from_json(r#"{"phase":"bogus","updated_unix_ms":1}"#),
            None
        );
        // A leading BOM is tolerated (same as the updater sidecar).
        let body = format!(
            "\u{feff}{}",
            OpenCodeUpdateStatus {
                phase: OpenCodeUpdatePhase::Ready,
                updated_unix_ms: 9,
                pid: None,
                progress_percent: None,
            }
            .to_json()
        );
        assert_eq!(
            OpenCodeUpdateStatus::from_json(&body).map(|status| status.phase),
            Some(OpenCodeUpdatePhase::Ready)
        );
    }

    #[test]
    fn opencode_update_freshness_uses_the_stale_window() {
        let now = 100_000u64;
        let status = |phase, updated_unix_ms| OpenCodeUpdateStatus {
            phase,
            updated_unix_ms,
            pid: Some(1),
            progress_percent: None,
        };
        for phase in [
            OpenCodeUpdatePhase::Checking,
            OpenCodeUpdatePhase::Downloading,
            OpenCodeUpdatePhase::Applying,
        ] {
            assert!(
                status(phase, now).is_fresh_in_progress(now),
                "{phase:?} fresh"
            );
            assert!(
                status(phase, now - OPENCODE_UPDATE_STALE_AFTER_MS).is_fresh_in_progress(now),
                "{phase:?} at the stale boundary is still fresh"
            );
            assert!(
                !status(phase, now - OPENCODE_UPDATE_STALE_AFTER_MS - 1).is_fresh_in_progress(now),
                "{phase:?} past the stale window"
            );
        }
        // Terminal phases are never "in progress", however fresh.
        assert!(!status(OpenCodeUpdatePhase::Ready, now).is_fresh_in_progress(now));
        assert!(!status(OpenCodeUpdatePhase::Failed, now).is_fresh_in_progress(now));
        // Small future skew counts as fresh; a far-future heartbeat does not.
        assert!(status(OpenCodeUpdatePhase::Downloading, now + 4_000).is_fresh_in_progress(now));
        assert!(!status(OpenCodeUpdatePhase::Downloading, now + 60_000).is_fresh_in_progress(now));
    }

    #[test]
    fn ctrl_snap_active_follows_physical_ctrl() {
        assert!(ctrl_snap_active(true, false));
        assert!(!ctrl_snap_active(false, false));
        // A stuck event-tracked field must not force snapping on Windows,
        // where the physical OS state is authoritative.
        #[cfg(target_os = "windows")]
        assert!(!ctrl_snap_active(false, true));
        #[cfg(not(target_os = "windows"))]
        assert!(ctrl_snap_active(false, true));
    }

    #[test]
    fn shift_snap_active_follows_physical_shift() {
        assert!(shift_snap_active(true, false));
        assert!(!shift_snap_active(false, false));
        #[cfg(target_os = "windows")]
        assert!(!shift_snap_active(false, true));
        #[cfg(not(target_os = "windows"))]
        assert!(shift_snap_active(false, true));
    }

    #[test]
    fn no_window_creation_flags_match_the_platform() {
        // CREATE_NO_WINDOW on Windows; no equivalent flag elsewhere.
        let expected = if cfg!(windows) { 0x0800_0000 } else { 0 };
        assert_eq!(no_window_creation_flags(), expected);
        // Applying must be safe without spawning anything.
        let mut cmd = std::process::Command::new("rai-no-such-exe");
        apply_no_window(&mut cmd);
    }
}
