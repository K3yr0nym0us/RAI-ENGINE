//! Binary entry point for the native launcher.

// Release builds are GUI apps: double-clicking the executable must not open a
// console window (debug builds keep stdio attached for diagnostics).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Velopack must run before winit, Vulkan or egui: it may handle install
    // hooks and terminate/restart the process.
    velopack::VelopackApp::build().run();
    configure_linux_display_env();
    std::process::exit(rer_launcher::run());
}

/// Force X11/XWayland before winit or rfd initialize libwayland/GTK.
#[cfg(target_os = "linux")]
fn configure_linux_display_env() {
    // SAFETY: runs at the very start of the process, before any thread or
    // GTK/winit initialization, so no other thread reads the environment.
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", "");
        std::env::set_var("GDK_BACKEND", "x11");
        std::env::set_var("GTK_THEME", "Adwaita-dark");
        std::env::set_var("_GTK_THEME_VARIANT", "dark");
    }
}

#[cfg(not(target_os = "linux"))]
fn configure_linux_display_env() {}
