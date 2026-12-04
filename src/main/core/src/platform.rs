//! Utilidades de plataforma compartidas por los motores.

use std::path::PathBuf;

/// Directorio de datos de usuario de RER-ENGINE (plugins, preferencias).
///
/// Windows: `%APPDATA%/RER-ENGINE` (o `rer-engine` si es el que existe).
/// Linux: `$XDG_CONFIG_HOME/RER-ENGINE` o `~/.config/RER-ENGINE`.
pub fn user_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        for name in ["RER-ENGINE", "rer-engine"] {
            let dir = appdata.join(name);
            if dir.exists() {
                return dir;
            }
        }
        appdata.join("RER-ENGINE")
    }
    #[cfg(not(windows))]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".config"));
        config_home.join("RER-ENGINE")
    }
}

/// Icono de la aplicación (el mismo PNG que usa el launcher) incrustado en el binario.
///
/// Incrustarlo evita depender de rutas relativas distintas en desarrollo y en
/// el paquete de Electron.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../../../src/resources/RER-ENGINE-LOGO.png");

/// Icono listo para `WindowAttributes::with_window_icon`.
pub fn app_window_icon() -> Option<winit::window::Icon> {
    let image = image::load_from_memory(APP_ICON_PNG).ok()?;
    let resized = image.resize_exact(256, 256, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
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
