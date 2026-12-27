//! "Existing project" window: the projects inside the projects folder, and the
//! button that changes that folder. A native window of its own.

use std::path::PathBuf;
use std::sync::Arc;

use egui_phosphor::regular as icons;
use rai_engine_core::preferences;
use rai_engine_core::project_folder::{ProjectEntry, list_projects};
use rai_engine_ui::widgets::{self, ModalButtonStyle};
use rai_engine_vulkan::SharedGpu;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::gpu::LauncherGpu;
use crate::i18n::{self, Locale};

const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 440.0;
const MIN_WIDTH: f64 = 420.0;
const MIN_HEIGHT: f64 = 300.0;
const FOOTER_HEIGHT: f32 = 48.0;
const OPEN_WIDTH: f32 = 100.0;

pub enum ProjectsAction {
    Open(PathBuf),
    ChangeDirectory,
    Close,
}

pub struct ProjectsWindow {
    gpu: LauncherGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    locale: Locale,
    directory: PathBuf,
    projects: Vec<ProjectEntry>,
    pub error: Option<String>,
    /// Kept last: the native window must outlive `gpu`.
    window: Arc<Window>,
}

impl ProjectsWindow {
    pub fn open(
        event_loop: &ActiveEventLoop,
        gpu: SharedGpu,
        locale: Locale,
    ) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title(i18n::open_dialog_title(locale))
            .with_window_icon(rai_engine_core::platform::app_window_icon())
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|error| format!("No se pudo crear la ventana de proyectos: {error}"))?,
        );
        let gpu = LauncherGpu::secondary(gpu, window.as_ref())?;
        let egui_ctx = egui::Context::default();
        rai_engine_ui::theme::apply(&egui_ctx);
        rai_engine_ui::theme::set_font_language(&egui_ctx, locale);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(gpu.max_texture_dimension_2d() as usize),
        );
        let mut projects = Self {
            gpu,
            egui_ctx,
            egui_state,
            locale,
            directory: PathBuf::new(),
            projects: Vec::new(),
            error: None,
            window,
        };
        projects.reload();
        Ok(projects)
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn focus(&mut self) {
        self.window.focus_window();
        self.reload();
    }

    pub fn reload(&mut self) {
        self.directory = preferences::projects_directory();
        self.projects = list_projects(&self.directory);
        self.window.request_redraw();
    }

    pub fn directory(&self) -> &std::path::Path {
        &self.directory
    }

    pub fn window_event(&mut self, event: &WindowEvent) -> Option<ProjectsAction> {
        if !matches!(event, WindowEvent::RedrawRequested) {
            let response = self.egui_state.on_window_event(self.window.as_ref(), event);
            if response.repaint {
                self.window.request_redraw();
            }
        }
        match event {
            WindowEvent::CloseRequested => Some(ProjectsAction::Close),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                Some(ProjectsAction::Close)
            }
            // Projects may have been added or removed meanwhile.
            WindowEvent::Focused(true) => {
                self.reload();
                None
            }
            WindowEvent::Resized(size) => {
                if let Err(error) = self.gpu.resize(size.width, size.height) {
                    eprintln!("[launcher] resize: {error}");
                }
                self.window.request_redraw();
                None
            }
            WindowEvent::RedrawRequested => self.render(),
            _ => None,
        }
    }

    fn render(&mut self) -> Option<ProjectsAction> {
        let Self {
            gpu,
            egui_ctx,
            egui_state,
            locale,
            directory,
            projects,
            error,
            window,
        } = self;
        let mut action = None;
        let rendered = gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
            action = show(ui, *locale, directory, projects, error.as_deref());
        });
        match rendered {
            Ok(repaint) if repaint.is_zero() => window.request_redraw(),
            Ok(_) => {}
            Err(message) => {
                eprintln!("[launcher] {message}");
                return Some(ProjectsAction::Close);
            }
        }
        action
    }
}

fn show(
    ui: &mut egui::Ui,
    locale: Locale,
    directory: &std::path::Path,
    projects: &[ProjectEntry],
    error: Option<&str>,
) -> Option<ProjectsAction> {
    let mut action = None;
    widgets::modal_panel(ui, |ui| {
        ui.set_min_size(ui.available_size());
        widgets::caption(ui, i18n::projects_folder(locale));
        ui.add_space(4.0);
        widgets::body_text(ui, &directory.display().to_string());
        ui.add_space(6.0);
        if widgets::modal_button(
            ui,
            icons::FOLDER_OPEN,
            i18n::change_folder(locale),
            ModalButtonStyle::Secondary,
            ui.available_width(),
            true,
        ) {
            action = Some(ProjectsAction::ChangeDirectory);
        }
        if let Some(error) = error {
            ui.add_space(6.0);
            widgets::danger_text(ui, error);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let list_height = (ui.available_height() - FOOTER_HEIGHT).max(0.0);
        egui::ScrollArea::vertical()
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if projects.is_empty() {
                    widgets::note(ui, i18n::no_projects(locale));
                }
                for project in projects {
                    ui.horizontal(|ui| {
                        widgets::body_text(ui, &project.name);
                        widgets::hint(ui, &project.project_type);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::modal_button(
                                ui,
                                icons::ARROW_RIGHT,
                                i18n::open_action(locale),
                                ModalButtonStyle::Primary,
                                OPEN_WIDTH,
                                true,
                            ) {
                                action = Some(ProjectsAction::Open(project.path.clone()));
                            }
                        });
                    });
                }
            });
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::modal_button(
                    ui,
                    icons::X,
                    i18n::close(locale),
                    ModalButtonStyle::Secondary,
                    OPEN_WIDTH,
                    true,
                ) {
                    action = Some(ProjectsAction::Close);
                }
            });
        });
    });
    action
}
