//! "Existing project" window: the projects inside the projects folder, and the
//! button that changes that folder. A native window of its own.

use std::path::PathBuf;
use std::sync::Arc;

use egui_phosphor::regular as icons;
use rai_engine_core::preferences;
use rai_engine_core::project_folder::{
    ProjectEntry, delete_project, list_projects, rename_project,
};
use rai_engine_ui::widgets::{self, ModalButtonStyle};
use rai_engine_vulkan::SharedGpu;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::gpu::LauncherGpu;
use crate::i18n::{self, Locale};
use crate::projects_dialog::{DialogKind, DialogResult, ProjectDialog};

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 480.0;
const MIN_WIDTH: f64 = 420.0;
const MIN_HEIGHT: f64 = 320.0;
const FOOTER_HEIGHT: f32 = 48.0;
const ACTION_WIDTH: f32 = 100.0;
const DELETE_WIDTH: f32 = 150.0;
const RENAME_WIDTH: f32 = 125.0;
const CHANGE_DIR_WIDTH: f32 = 170.0;

pub enum ProjectsAction {
    Open(PathBuf),
    ChangeDirectory,
    Close,
}

enum ProjectsUiAction {
    Open(PathBuf),
    ChangeDirectory,
    AskDelete(PathBuf),
    AskRename(PathBuf),
}

pub struct ProjectsWindow {
    dialog: Option<ProjectDialog>,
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
            dialog: None,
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

    pub fn dialog_id(&self) -> Option<WindowId> {
        self.dialog.as_ref().map(ProjectDialog::id)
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
        let dialog_target = self
            .dialog
            .as_ref()
            .map(|dialog| dialog.target().to_path_buf());
        if dialog_target
            .is_some_and(|target| !self.projects.iter().any(|project| project.path == target))
        {
            self.dialog = None;
        }
        self.window.request_redraw();
    }

    pub fn directory(&self) -> &std::path::Path {
        &self.directory
    }

    pub fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: &WindowEvent,
    ) -> Option<ProjectsAction> {
        if self.dialog.is_some()
            && !matches!(
                event,
                WindowEvent::RedrawRequested
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::Focused(true)
                    | WindowEvent::CloseRequested
            )
        {
            return None;
        }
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
            WindowEvent::RedrawRequested => self.render(event_loop),
            _ => None,
        }
    }

    pub fn dialog_event(&mut self, event: &WindowEvent) {
        let result = self
            .dialog
            .as_mut()
            .and_then(|dialog| dialog.window_event(event));
        if let Some(result) = result {
            self.finish_dialog(result);
        }
    }

    fn open_dialog(&mut self, event_loop: &ActiveEventLoop, kind: DialogKind) {
        let gpu = self.gpu.shared();
        match ProjectDialog::open(event_loop, gpu, self.locale, kind) {
            Ok(dialog) => self.dialog = Some(dialog),
            Err(error) => self.error = Some(error),
        }
    }

    fn finish_dialog(&mut self, result: DialogResult) {
        self.dialog = None;
        match result {
            DialogResult::Cancelled => {}
            DialogResult::Delete(path) => self.delete_confirmed(path),
            DialogResult::Rename { path, name } => self.rename_confirmed(path, name),
        }
        self.window.focus_window();
        self.window.request_redraw();
    }

    fn render(&mut self, event_loop: &ActiveEventLoop) -> Option<ProjectsAction> {
        let mut ui_action = None;
        let rendered = {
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
                ..
            } = self;
            gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
                ui_action = show(ui, *locale, directory, projects, selected, error.as_deref());
            })
        };
        match rendered {
            Ok(repaint) if repaint.is_zero() => self.window.request_redraw(),
            Ok(_) => {}
            Err(message) => {
                eprintln!("[launcher] {message}");
                return Some(ProjectsAction::Close);
            }
        }
        match ui_action {
            Some(ProjectsUiAction::Open(path)) => Some(ProjectsAction::Open(path)),
            Some(ProjectsUiAction::ChangeDirectory) => Some(ProjectsAction::ChangeDirectory),
            Some(ProjectsUiAction::AskDelete(path)) => {
                self.open_dialog(event_loop, DialogKind::Delete { path });
                None
            }
            Some(ProjectsUiAction::AskRename(path)) => {
                let original = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string();
                self.open_dialog(
                    event_loop,
                    DialogKind::Rename {
                        path,
                        name: original.clone(),
                        original,
                        focus: true,
                    },
                );
                None
            }
            None => None,
        }
    }

    fn delete_confirmed(&mut self, path: PathBuf) {
        match delete_project(&path) {
            Ok(()) => {
                if self.selected.as_ref() == Some(&path) {
                    self.selected = None;
                }
                self.error = None;
            }
            Err(error) => self.error = Some(i18n::delete_failed(self.locale, &error)),
        }
        self.reload();
    }

    fn rename_confirmed(&mut self, path: PathBuf, name: String) {
        match rename_project(&path, &name) {
            Ok(new_path) => {
                if self.selected.as_ref() == Some(&path) {
                    self.selected = Some(new_path);
                }
                self.error = None;
            }
            Err(error) => self.error = Some(i18n::rename_failed(self.locale, &error)),
        }
        self.reload();
    }
}

fn show(
    ui: &mut egui::Ui,
    locale: Locale,
    directory: &std::path::Path,
    projects: &[ProjectEntry],
    selected: &mut Option<PathBuf>,
    error: Option<&str>,
) -> Option<ProjectsUiAction> {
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
                action = Some(ProjectsUiAction::ChangeDirectory);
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
                                action = Some(ProjectsUiAction::Open(project.path.clone()));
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
            let selected_enabled = selected.is_some();
            if widgets::modal_button(
                ui,
                icons::TRASH,
                i18n::delete_project(locale),
                ModalButtonStyle::Danger,
                DELETE_WIDTH,
                selected_enabled,
            ) && let Some(path) = selected.clone()
            {
                action = Some(ProjectsUiAction::AskDelete(path));
            }
            if widgets::modal_button(
                ui,
                icons::PENCIL,
                i18n::rename_action(locale),
                ModalButtonStyle::Secondary,
                RENAME_WIDTH,
                selected_enabled,
            ) && let Some(path) = selected.clone()
            {
                action = Some(ProjectsUiAction::AskRename(path));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::modal_button(
                    ui,
                    icons::ARROW_RIGHT,
                    i18n::open_action(locale),
                    ModalButtonStyle::Primary,
                    ACTION_WIDTH,
                    selected_enabled,
                ) && let Some(path) = selected.clone()
                {
                    action = Some(ProjectsUiAction::Open(path));
                }
            });
        });
    });
    action
}
