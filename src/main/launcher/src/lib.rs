//! Native RER-ENGINE launcher.
//!
//! The Electron main process spawns `rer_engine_launcher`, reads the single
//! `RER_LAUNCHER_RESULT` line from stdout and then starts the editor. The
//! launcher only needs Vulkan, winit and egui; it does not link the engines.

mod app;
mod cli;
mod gpu;
mod i18n;
mod result;
mod theme;
mod ui;

pub use cli::Cli;
pub use i18n::Locale;
pub use result::{LauncherSelection, ProjectType};

use winit::event_loop::EventLoop;

use app::LauncherApplication;

pub(crate) enum UserEvent {
    SavePicked(Option<std::path::PathBuf>),
}

/// Runs the launcher and returns the process exit code.
pub fn run() -> i32 {
    let default_locale = rer_engine_core::preferences::load_locale()
        .map(|value| Locale::parse(&value))
        .unwrap_or(Locale::En);
    let cli = Cli::parse_from_with_default(std::env::args(), default_locale);

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            eprintln!("[launcher] no se pudo crear el event loop: {error}");
            let _ = LauncherSelection::error(format!(
                "No se pudo crear el event loop del launcher: {error}"
            ))
            .emit();
            return 1;
        }
    };

    let proxy = event_loop.create_proxy();
    let mut application = LauncherApplication::new(cli, proxy);

    if let Err(error) = event_loop.run_app(&mut application) {
        eprintln!("[launcher] event loop: {error}");
        let _ = LauncherSelection::error(format!("Error en el event loop: {error}")).emit();
        return 1;
    }

    application.exit_code()
}
