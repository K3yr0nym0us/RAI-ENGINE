//! winit application for the native launcher.

use std::process::Child;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::editor;
use crate::gpu::LauncherGpu;
use crate::i18n;
use crate::project::LaunchRequest;
use crate::projects::{ProjectsAction, ProjectsWindow};
use crate::theme;
use crate::ui::{self, UiAction};
use crate::updater::{UpdateStatus, Updater};
use crate::{Cli, Locale, UserEvent};

/// How often the launcher checks whether the editor child exited.
const EDITOR_POLL_INTERVAL: Duration = Duration::from_millis(300);

pub struct LauncherApplication {
    cli: Cli,
    proxy: EventLoopProxy<UserEvent>,
    updater: Updater,
    window: Option<LauncherWindow>,
    /// Picker of existing projects; declared after nothing that owns the device.
    projects: Option<ProjectsWindow>,
    exit_code: i32,
    occluded: bool,
    /// Last OS input event. The launcher only repaints while the user interacts,
    /// instead of following egui's pointer-inertia repaint requests forever.
    last_activity: Instant,
    /// Running editor child. The launcher stays hidden until it exits.
    editor: Option<Child>,
    /// Spawn/UI error shown as a banner on the selector.
    error: Option<String>,
    /// Set when the user asked to apply a downloaded update.
    apply_on_exit: bool,
}

impl LauncherApplication {
    pub fn new(cli: Cli, proxy: EventLoopProxy<UserEvent>) -> Self {
        let updater = Updater::start(proxy.clone());
        Self {
            cli,
            proxy,
            updater,
            window: None,
            projects: None,
            exit_code: 0,
            occluded: false,
            last_activity: Instant::now(),
            editor: None,
            error: None,
            apply_on_exit: false,
        }
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    pub fn updater(&self) -> Updater {
        self.updater.clone()
    }

    pub fn take_apply_on_exit(&mut self) -> bool {
        std::mem::take(&mut self.apply_on_exit)
    }

    fn locale(&self) -> Locale {
        self.window
            .as_ref()
            .map_or(self.cli.locale, |window| window.locale)
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        eprintln!("[launcher] {message}");
        self.error = Some(message);
        self.exit_code = 1;
        event_loop.exit();
    }

    fn handle_action(&mut self, event_loop: &ActiveEventLoop, action: UiAction) {
        match action {
            UiAction::NewProject(project_type) => {
                self.launch(LaunchRequest::new_project(project_type));
            }
            UiAction::OpenProject => self.open_projects(event_loop),
            UiAction::ApplyUpdate => {
                // Never apply while the editor child is alive: its unsaved
                // changes would be lost and Velopack could not replace the
                // locked editor binary. The update stays Ready in the
                // selector and becomes actionable once the editor exits.
                if self.editor.is_some() {
                    return;
                }
                self.apply_on_exit = true;
                event_loop.exit();
            }
        }
    }

    /// Spawns the editor and hides the selector until it exits.
    fn launch(&mut self, request: LaunchRequest) {
        if self.editor.is_some() {
            return;
        }
        match editor::spawn(&request) {
            Ok(child) => {
                self.error = None;
                self.editor = Some(child);
                self.projects = None;
                if let Some(window) = self.window.as_ref() {
                    window.window.set_visible(false);
                }
            }
            Err(message) => {
                self.error = Some(i18n::editor_not_started(self.locale(), &message));
                if let Some(window) = self.window.as_ref() {
                    window.window.request_redraw();
                }
            }
        }
    }

    fn show_window(&mut self) {
        self.occluded = false;
        if let Some(window) = self.window.as_ref() {
            window.window.set_visible(true);
            window.window.focus_window();
            window.window.request_redraw();
        }
        self.last_activity = Instant::now();
    }

    /// Polls the editor child without blocking the render loop.
    fn poll_editor(&mut self, event_loop: &ActiveEventLoop) {
        let Some(child) = self.editor.as_mut() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                self.editor = None;
                self.show_window();
                if !status.success() {
                    self.error = Some(i18n::editor_closed(
                        self.locale(),
                        status.code().unwrap_or(-1),
                    ));
                }
            }
            Ok(None) => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + EDITOR_POLL_INTERVAL,
                ));
            }
            Err(error) => {
                self.editor = None;
                self.show_window();
                self.error = Some(i18n::editor_unreachable(self.locale(), &error));
            }
        }
    }

    fn open_projects(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(projects) = self.projects.as_mut() {
            projects.focus();
            return;
        }
        let Some(window) = self.window.as_ref() else {
            return;
        };
        match ProjectsWindow::open(event_loop, window.gpu.shared(), window.locale) {
            Ok(projects) => self.projects = Some(projects),
            Err(message) => self.error = Some(message),
        }
    }

    fn handle_projects_action(&mut self, action: ProjectsAction) {
        match action {
            ProjectsAction::Open(path) => {
                self.launch(LaunchRequest::existing_project(
                    path.to_string_lossy().into_owned(),
                ));
            }
            ProjectsAction::ChangeDirectory => self.spawn_directory_dialog(),
            ProjectsAction::Close => self.projects = None,
        }
    }

    fn spawn_directory_dialog(&self) {
        let Some(projects) = self.projects.as_ref() else {
            return;
        };
        let proxy = self.proxy.clone();
        let locale = self.locale();
        let current = projects.directory().to_path_buf();
        let spawn = std::thread::Builder::new()
            .name("launcher-folder-dialog".to_owned())
            .spawn(move || {
                let path = rfd::FileDialog::new()
                    .set_title(i18n::projects_directory(locale))
                    .set_directory(&current)
                    .pick_folder();
                let _ = proxy.send_event(UserEvent::DirectoryPicked(path));
            });
        if let Err(error) = spawn {
            eprintln!("[launcher] no se pudo abrir el diálogo de directorios: {error}");
        }
    }
}
impl ApplicationHandler<UserEvent> for LauncherApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        match LauncherWindow::new(event_loop, self.cli.locale) {
            Ok(window) => {
                self.window = Some(window);
                self.last_activity = Instant::now();
            }
            Err(message) => self.fail(event_loop, message),
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::DirectoryPicked(Some(path)) => {
                let saved = rai_engine_core::preferences::save_projects_directory(&path);
                let locale = self.locale();
                if let Some(projects) = self.projects.as_mut() {
                    projects.error = saved
                        .err()
                        .map(|error| i18n::folder_not_changed(locale, &error));
                    projects.reload();
                }
            }
            UserEvent::DirectoryPicked(None) => {}
            UserEvent::UpdateChanged => {
                if let Some(window) = self.window.as_ref() {
                    window.window.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_main = self
            .window
            .as_ref()
            .is_some_and(|window| window.window.id() == window_id);
        if !is_main {
            let mut action = None;
            if let Some(projects) = self.projects.as_mut() {
                if projects.id() == window_id {
                    action = projects.window_event(event_loop, &event);
                } else if projects.dialog_id() == Some(window_id) {
                    projects.dialog_event(&event);
                }
            }
            if let Some(action) = action {
                self.handle_projects_action(action);
            }
            return;
        }

        if !matches!(
            &event,
            WindowEvent::RedrawRequested | WindowEvent::Occluded(_)
        ) {
            self.last_activity = Instant::now();
        }

        if !matches!(&event, WindowEvent::RedrawRequested)
            && let Some(window) = self.window.as_mut()
        {
            let response = window
                .egui_state
                .on_window_event(window.window.as_ref(), &event);
            if response.repaint {
                window.window.request_redraw();
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if !occluded {
                    self.last_activity = Instant::now();
                    if let Some(window) = self.window.as_ref() {
                        window.window.request_redraw();
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(window) = self.window.as_mut() {
                    if let Err(error) = window.gpu.resize(size.width, size.height) {
                        eprintln!("[launcher] resize: {error}");
                    }
                    window.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(window) = self.window.as_mut() {
                    let size = window.window.inner_size();
                    if let Err(error) = window.gpu.resize(size.width, size.height) {
                        eprintln!("[launcher] scale factor: {error}");
                    }
                    window.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if self.occluded {
                    return;
                }
                let status = self.updater.status();
                let error = self.error.clone();
                let render = self
                    .window
                    .as_mut()
                    .map(|window| window.render(&status, error.as_deref()));
                match render {
                    Some(Ok(Some(action))) => self.handle_action(event_loop, action),
                    Some(Ok(None)) => {}
                    Some(Err(message)) => self.fail(event_loop, message),
                    None => {}
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.editor.is_some() {
            self.poll_editor(event_loop);
            if self.editor.is_some() {
                return;
            }
        }

        let Some(window) = self.window.as_ref() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        if self.occluded || window.window.is_minimized().unwrap_or(false) {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }

        // The 3D cube keeps rotating at 30 FPS. Hover/tooltip animations run at
        // 60 FPS for 800 ms after real input, then the launcher settles at 30.
        let active = self.last_activity.elapsed() < Duration::from_millis(800);
        let frame = if active {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(33)
        };
        window.window.request_redraw();
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + frame));
    }
}

struct LauncherWindow {
    gpu: LauncherGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    logo: egui::TextureHandle,
    locale: Locale,
    /// Kept last: fields drop in declaration order, so the native window must
    /// outlive `gpu` (swapchain/surface/device) teardown.
    window: Arc<Window>,
}

impl LauncherWindow {
    fn new(event_loop: &ActiveEventLoop, locale: Locale) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title("RAI-ENGINE")
            .with_window_icon(rai_engine_core::platform::app_window_icon())
            .with_inner_size(LogicalSize::new(theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT))
            .with_min_inner_size(LogicalSize::new(
                theme::MIN_WINDOW_WIDTH,
                theme::MIN_WINDOW_HEIGHT,
            ))
            .with_visible(false);

        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|error| format!("No se pudo crear la ventana del launcher: {error}"))?,
        );

        let gpu = LauncherGpu::new(window.as_ref())?;

        let egui_ctx = egui::Context::default();
        theme::apply(&egui_ctx);
        theme::set_font_language(&egui_ctx, locale);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(gpu.max_texture_dimension_2d() as usize),
        );

        let logo = load_logo(&egui_ctx)?;

        center_on_primary_monitor(window.as_ref(), event_loop);
        window.set_visible(true);
        window.focus_window();
        window.request_redraw();

        Ok(Self {
            window,
            gpu,
            egui_ctx,
            egui_state,
            logo,
            locale,
        })
    }

    fn render(
        &mut self,
        update: &UpdateStatus,
        error: Option<&str>,
    ) -> Result<Option<UiAction>, String> {
        let Self {
            window,
            gpu,
            egui_ctx,
            egui_state,
            logo,
            locale,
        } = self;
        let mut action = None;
        gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
            action = ui::show(ui, logo, locale, update, error);
        })?;
        Ok(action)
    }
}

fn load_logo(ctx: &egui::Context) -> Result<egui::TextureHandle, String> {
    let image = image::load_from_memory(rai_engine_core::platform::APP_ICON_PNG)
        .map_err(|error| format!("No se pudo leer el logo del launcher: {error}"))?;
    let size = theme::LOGO_SIZE as u32;
    let resized = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    let color_image =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw());
    Ok(ctx.load_texture("launcher-logo", color_image, egui::TextureOptions::LINEAR))
}

/// Centers the still-hidden window on the primary monitor using its real
/// outer size. Without a detectable primary monitor (e.g. Wayland in
/// winit 0.30) the OS-chosen position is left untouched.
fn center_on_primary_monitor(window: &Window, event_loop: &ActiveEventLoop) {
    let Some(monitor) = event_loop.primary_monitor() else {
        return;
    };
    let outer_size = window.outer_size();
    if outer_size.width == 0 || outer_size.height == 0 {
        return;
    }
    let position = centered_position(monitor.position(), monitor.size(), outer_size);
    window.set_outer_position(position);
}

/// Physical top-left position that centers a window on a monitor. The
/// offset saturates to 0 when the window is larger than the monitor, so
/// the result clamps to the monitor origin on that axis.
fn centered_position(
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    window_size: PhysicalSize<u32>,
) -> PhysicalPosition<i32> {
    let centered_axis = |monitor_offset: i32, monitor_extent: u32, window_extent: u32| {
        let free = i64::from(monitor_extent) - i64::from(window_extent);
        let offset = (free / 2).max(0);
        monitor_offset.saturating_add(i32::try_from(offset).unwrap_or(i32::MAX))
    };
    PhysicalPosition::new(
        centered_axis(monitor_position.x, monitor_size.width, window_size.width),
        centered_axis(monitor_position.y, monitor_size.height, window_size.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_window_on_monitor_at_origin() {
        assert_eq!(
            centered_position(
                PhysicalPosition::new(0, 0),
                PhysicalSize::new(1920, 1080),
                PhysicalSize::new(800, 600),
            ),
            PhysicalPosition::new(560, 240)
        );
    }

    #[test]
    fn centers_window_on_offset_monitor() {
        assert_eq!(
            centered_position(
                PhysicalPosition::new(-1920, 0),
                PhysicalSize::new(1920, 1080),
                PhysicalSize::new(800, 600),
            ),
            PhysicalPosition::new(-1360, 240)
        );
    }

    #[test]
    fn saturates_to_monitor_origin_when_window_does_not_fit() {
        assert_eq!(
            centered_position(
                PhysicalPosition::new(100, 50),
                PhysicalSize::new(800, 600),
                PhysicalSize::new(1000, 700),
            ),
            PhysicalPosition::new(100, 50)
        );
        assert_eq!(
            centered_position(
                PhysicalPosition::new(10, 20),
                PhysicalSize::new(800, 600),
                PhysicalSize::new(800, 600),
            ),
            PhysicalPosition::new(10, 20)
        );
    }
}
