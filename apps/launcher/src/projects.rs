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

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 480.0;
const MIN_WIDTH: f64 = 420.0;
const MIN_HEIGHT: f64 = 320.0;
const FOOTER_HEIGHT: f32 = 48.0;
const ACTION_WIDTH: f32 = 100.0;
const CHANGE_DIR_WIDTH: f32 = 170.0;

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
    selected: Option<PathBuf>,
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
            selected: None,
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
        if let Some(selected) = &self.selected
            && !self
                .projects
                .iter()
                .any(|project| &project.path == selected)
        {
            self.selected = None;
        }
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
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Enter) =>
            {
                self.selected.clone().map(ProjectsAction::Open)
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
            selected,
            error,
            window,
        } = self;
        let mut action = None;
        let rendered = gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
            action = show(ui, *locale, directory, projects, selected, error.as_deref());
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
    selected: &mut Option<PathBuf>,
    error: Option<&str>,
) -> Option<ProjectsAction> {
    let mut action = None;
    widgets::modal_panel(ui, |ui| {
        ui.set_min_size(ui.available_size());

        ui.horizontal(|ui| {
            let button_width = CHANGE_DIR_WIDTH;
            let spacing = ui.spacing().item_spacing.x;
            let left_width = (ui.available_width() - button_width - spacing).max(0.0);
            ui.allocate_ui_with_layout(
                egui::vec2(left_width, ui.spacing().interact_size.y.max(30.0)),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    widgets::caption(ui, i18n::projects_directory(locale));
                    let full = directory.display().to_string();
                    let response = widgets::body_text_truncated(ui, &full);
                    response.on_hover_text(full);
                },
            );
            if widgets::modal_button(
                ui,
                icons::FOLDER_OPEN,
                i18n::change_directory(locale),
                ModalButtonStyle::Secondary,
                button_width,
                true,
            ) {
                action = Some(ProjectsAction::ChangeDirectory);
            }
        });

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
                    widgets::note(ui, i18n::no_projects_in_directory(locale));
                } else {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                        for project in projects {
                            let is_selected = selected.as_ref() == Some(&project.path);
                            let hover = format!("{}\n{}", project.name, project.path.display());
                            let response = widgets::project_tile(
                                ui,
                                icons::FOLDER,
                                &project.name,
                                &project.project_type,
                                &hover,
                                is_selected,
                            );
                            if response.double_clicked() {
                                *selected = Some(project.path.clone());
                                action = Some(ProjectsAction::Open(project.path.clone()));
                            } else if response.clicked() {
                                *selected = Some(project.path.clone());
                            }
                        }
                    });
                }
            });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let open_enabled = selected.is_some();
                if widgets::modal_button(
                    ui,
                    icons::ARROW_RIGHT,
                    i18n::open_action(locale),
                    ModalButtonStyle::Primary,
                    ACTION_WIDTH,
                    open_enabled,
                ) && let Some(path) = selected.clone()
                {
                    action = Some(ProjectsAction::Open(path));
                }
                if widgets::modal_button(
                    ui,
                    icons::X,
                    i18n::close(locale),
                    ModalButtonStyle::Secondary,
                    ACTION_WIDTH,
                    true,
                ) {
                    action = Some(ProjectsAction::Close);
                }
            });
        });
    });
    action
}
