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

/// Current time as milliseconds since the Unix epoch (0 if unavailable).
pub fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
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
    use super::{apply_no_window, ctrl_snap_active, no_window_creation_flags, shift_snap_active};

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
