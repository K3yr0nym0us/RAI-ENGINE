//! Native RAI-ENGINE launcher.
//!
//! Entry point of the application: shows the project selector, launches
//! `rai_engine_editor` and keeps the Velopack updater running in the background.
//! It only needs Vulkan, winit and egui; it does not link the engines.

mod app;
mod cli;
mod editor;
mod gpu;
mod i18n;
mod opencode_updater;
mod project;
mod textures;
mod textures_panel;
mod theme;
mod ui;
mod updater;

pub use cli::Cli;
pub use i18n::Locale;
pub use project::{LaunchRequest, ProjectType};

use winit::event_loop::EventLoop;

use app::LauncherApplication;

pub(crate) enum UserEvent {
    SavePicked(Option<std::path::PathBuf>),
    UpdateChanged,
}

/// Runs the launcher and returns the process exit code.
pub fn run() -> i32 {
    let default_locale = rai_engine_core::preferences::load_locale()
        .map(|value| Locale::parse(&value))
        .unwrap_or_default();
    let cli = Cli::parse_from_with_default(std::env::args(), default_locale);

    // Background OpenCode check (Windows): HEAD-probes upstream and updates
    // the exe next to the editor when a new version exists. Never blocks
    // startup; failures are logged and the launcher opens anyway.
    opencode_updater::spawn_background_check();

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("[launcher] no se pudo crear el event loop: {error}");
            return 1;
        }
    };

    let proxy = event_loop.create_proxy();
    let mut application = LauncherApplication::new(cli, proxy);
    let updater = application.updater();

    let exit_code = match event_loop.run_app(&mut application) {
        Ok(()) => application.exit_code(),
        Err(error) => {
            eprintln!("[launcher] event loop: {error}");
            1
        }
    };

    let apply_update = application.take_apply_on_exit();
    drop(application);

    // Velopack replaces the launcher executable, so every window, swapchain and
    // Vulkan object must be gone before the updater takes over.
    if apply_update && let Err(error) = updater.apply_and_restart() {
        eprintln!("[launcher] {error}");
        return 1;
    }

    exit_code
}
