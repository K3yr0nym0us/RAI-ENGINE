//! winit application for the native launcher.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::gpu::LauncherGpu;
use crate::i18n;
use crate::result::LauncherSelection;
use crate::theme;
use crate::ui::{self, UiAction};
use crate::{Cli, Locale, UserEvent};

pub struct LauncherApplication {
    cli: Cli,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<LauncherWindow>,
    exit_code: i32,
    occluded: bool,
    /// Last OS input event. The launcher only repaints while the user interacts,
    /// instead of following egui's pointer-inertia repaint requests forever.
    last_activity: Instant,
}

impl LauncherApplication {
    pub fn new(cli: Cli, proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            cli,
            proxy,
            window: None,
            exit_code: 0,
            occluded: false,
            last_activity: Instant::now(),
        }
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    fn locale(&self) -> Locale {
        self.window
            .as_ref()
            .map_or(self.cli.locale, |window| window.locale)
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop, selection: LauncherSelection) {
        if let Err(error) = selection.emit() {
            eprintln!("[launcher] no se pudo emitir el resultado: {error}");
            self.exit_code = 1;
        }
        event_loop.exit();
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        eprintln!("[launcher] {message}");
        self.finish(event_loop, LauncherSelection::error(message));
        self.exit_code = 1;
    }

    fn handle_action(&mut self, event_loop: &ActiveEventLoop, action: UiAction) {
        match action {
            UiAction::NewProject(project_type) => {
                self.finish(event_loop, LauncherSelection::new_project(project_type));
            }
            UiAction::OpenSave => self.spawn_save_dialog(),
        }
    }

    fn spawn_save_dialog(&self) {
        let proxy = self.proxy.clone();
        let locale = self.locale();
        let spawn = std::thread::Builder::new()
            .name("launcher-file-dialog".to_owned())
            .spawn(move || {
                let path = rfd::FileDialog::new()
                    .set_title(i18n::open_dialog_title(locale))
                    .add_filter("Proyecto RER Save", &["save"])
                    .pick_file();
                let _ = proxy.send_event(UserEvent::SavePicked(path));
            });
        if let Err(error) = spawn {
            eprintln!("[launcher] no se pudo abrir el diálogo de archivos: {error}");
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

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::SavePicked(Some(path)) => {
                self.finish(
                    event_loop,
                    LauncherSelection::saved_project(path.to_string_lossy().into_owned()),
                );
            }
            UserEvent::SavePicked(None) => {}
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
                self.finish(event_loop, LauncherSelection::Cancel);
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
                let render = self.window.as_mut().map(LauncherWindow::render);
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
        let Some(window) = self.window.as_ref() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        if self.occluded || window.window.is_minimized().unwrap_or(false) {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }

        // Hover/tooltip animations last well under a second. Keeping the loop
        // awake only shortly after real input avoids egui's pointer-inertia
        // repaint requests pinning the GPU at full refresh rate while idle.
        let active = self.last_activity.elapsed() < Duration::from_millis(800);
        if active {
            window.window.request_redraw();
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

struct LauncherWindow {
    window: Arc<Window>,
    gpu: LauncherGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    logo: egui::TextureHandle,
    locale: Locale,
}

impl LauncherWindow {
    fn new(event_loop: &ActiveEventLoop, locale: Locale) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title("RER-ENGINE")
            .with_window_icon(rer_engine_core::platform::app_window_icon())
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
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(gpu.max_texture_dimension_2d() as usize),
        );

        let logo = load_logo(&egui_ctx)?;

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

    fn render(&mut self) -> Result<Option<UiAction>, String> {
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
            action = ui::show(ui, logo, locale);
        })?;
        Ok(action)
    }
}

fn load_logo(ctx: &egui::Context) -> Result<egui::TextureHandle, String> {
    let image = image::load_from_memory(rer_engine_core::platform::APP_ICON_PNG)
        .map_err(|error| format!("No se pudo leer el logo del launcher: {error}"))?;
    let size = theme::LOGO_SIZE as u32;
    let resized = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    let color_image =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw());
    Ok(ctx.load_texture("launcher-logo", color_image, egui::TextureOptions::LINEAR))
}
