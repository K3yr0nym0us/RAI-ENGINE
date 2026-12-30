//! "Existing project" window: the projects inside the projects folder, and the
//! button that changes that folder. A native window of its own.

use std::path::PathBuf;
use std::sync::Arc;

use egui_phosphor::regular as icons;
use rai_engine_core::preferences;
use rai_engine_core::project_folder::{
    ProjectEntry, delete_project, list_projects, rename_project, validate_project_name,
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
    CancelDelete,
    ConfirmDelete(PathBuf),
    AskRename(PathBuf),
    CancelRename,
    ConfirmRename(PathBuf, String),
}

struct RenameDraft {
    path: PathBuf,
    original: String,
    name: String,
    focus: bool,
}

pub struct ProjectsWindow {
    gpu: LauncherGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    locale: Locale,
    directory: PathBuf,
    projects: Vec<ProjectEntry>,
    selected: Option<PathBuf>,
    confirm_delete: Option<PathBuf>,
    rename: Option<RenameDraft>,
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
            confirm_delete: None,
            rename: None,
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
        if let Some(target) = &self.confirm_delete
            && !self.projects.iter().any(|project| &project.path == target)
        {
            self.confirm_delete = None;
        }
        if let Some(draft) = &self.rename
            && !self
                .projects
                .iter()
                .any(|project| project.path == draft.path)
        {
            self.rename = None;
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
                if self.rename.take().is_some() {
                    self.window.request_redraw();
                    None
                } else if self.confirm_delete.take().is_some() {
                    self.window.request_redraw();
                    None
                } else {
                    Some(ProjectsAction::Close)
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Enter) =>
            {
                if self.rename.is_some() || self.confirm_delete.is_some() {
                    None
                } else {
                    self.selected.clone().map(ProjectsAction::Open)
                }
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
                confirm_delete,
                rename,
                error,
                window,
            } = self;
            gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
                ui_action = show(
                    ui,
                    *locale,
                    directory,
                    projects,
                    selected,
                    confirm_delete.as_deref(),
                    rename.as_mut(),
                    error.as_deref(),
                );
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
                self.confirm_delete = Some(path);
                self.window.request_redraw();
                None
            }
            Some(ProjectsUiAction::CancelDelete) => {
                self.confirm_delete = None;
                self.window.request_redraw();
                None
            }
            Some(ProjectsUiAction::ConfirmDelete(path)) => {
                self.delete_confirmed(path);
                None
            }
            Some(ProjectsUiAction::AskRename(path)) => {
                let original = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string();
                self.rename = Some(RenameDraft {
                    path,
                    name: original.clone(),
                    original,
                    focus: true,
                });
                self.confirm_delete = None;
                self.window.request_redraw();
                None
            }
            Some(ProjectsUiAction::CancelRename) => {
                self.rename = None;
                self.window.request_redraw();
                None
            }
            Some(ProjectsUiAction::ConfirmRename(path, name)) => {
                self.rename_confirmed(path, name);
                None
            }
            None => None,
        }
    }

    fn delete_confirmed(&mut self, path: PathBuf) {
        self.confirm_delete = None;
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
        self.rename = None;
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
    confirm_delete: Option<&std::path::Path>,
    rename: Option<&mut RenameDraft>,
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
    if let Some(draft) = rename {
        return rename_dialog(ui.ctx(), locale, draft);
    }
    if let Some(path) = confirm_delete {
        return delete_confirmation(ui.ctx(), locale, path).map(|confirm| {
            if confirm {
                ProjectsUiAction::ConfirmDelete(path.to_path_buf())
            } else {
                ProjectsUiAction::CancelDelete
            }
        });
    }
    action
}

fn rename_dialog(
    ctx: &egui::Context,
    locale: Locale,
    draft: &mut RenameDraft,
) -> Option<ProjectsUiAction> {
    let mut confirm = false;
    let mut cancel = false;
    let trimmed = draft.name.trim().to_string();
    let validation = validate_project_name(&trimmed);
    let problem = match validation {
        Err(error) => i18n::project_name_problem(locale, error),
        Ok(name) if name == draft.original.as_str() => None,
        Ok(name) => {
            let target = draft
                .path
                .parent()
                .unwrap_or_else(|| std::path::Path::new(""))
                .join(name);
            target.exists().then(|| i18n::name_taken(locale))
        }
    };
    let can_rename =
        validation.is_ok() && trimmed != draft.original && problem.is_none() && !trimmed.is_empty();
    let response = egui::Modal::new(egui::Id::new("projects_rename_dialog"))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            widgets::modal_panel(ui, |ui| {
                ui.set_min_width(360.0);
                ui.set_max_width(420.0);
                widgets::modal_title(ui, i18n::rename_action(locale));
                ui.add_space(8.0);
                widgets::caption(ui, i18n::project_name(locale));
                ui.add_space(4.0);
                let field = widgets::text_field_with_id_salt(
                    ui,
                    360.0,
                    &mut draft.name,
                    i18n::project_name(locale),
                    "projects_rename_name",
                );
                if draft.focus {
                    field.request_focus();
                    draft.focus = false;
                }
                if let Some(problem) = problem {
                    ui.add_space(4.0);
                    widgets::danger_text(ui, problem);
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::modal_button(
                            ui,
                            icons::PENCIL,
                            i18n::rename_action(locale),
                            ModalButtonStyle::Primary,
                            RENAME_WIDTH,
                            can_rename,
                        ) {
                            confirm = true;
                        }
                        if widgets::modal_button(
                            ui,
                            icons::X,
                            i18n::cancel(locale),
                            ModalButtonStyle::Secondary,
                            ACTION_WIDTH,
                            true,
                        ) {
                            cancel = true;
                        }
                    });
                });
            });
        });
    if response.should_close() || cancel {
        return Some(ProjectsUiAction::CancelRename);
    }
    if (confirm || ctx.input(|input| input.key_pressed(egui::Key::Enter))) && can_rename {
        return Some(ProjectsUiAction::ConfirmRename(
            draft.path.clone(),
            trimmed.clone(),
        ));
    }
    None
}

fn delete_confirmation(
    ctx: &egui::Context,
    locale: Locale,
    path: &std::path::Path,
) -> Option<bool> {
    let mut choice = None;
    let response = egui::Modal::new(egui::Id::new("projects_delete_confirm"))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            widgets::modal_panel(ui, |ui| {
                ui.set_min_width(360.0);
                ui.set_max_width(420.0);
                widgets::modal_title(ui, i18n::delete_project(locale));
                ui.add_space(8.0);
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                widgets::body_text(ui, &i18n::delete_project_confirm(locale, name));
                ui.add_space(4.0);
                widgets::note(ui, &path.display().to_string());
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::modal_button(
                            ui,
                            icons::TRASH,
                            i18n::delete_action(locale),
                            ModalButtonStyle::Danger,
                            ACTION_WIDTH,
                            true,
                        ) {
                            choice = Some(true);
                        }
                        if widgets::modal_button(
                            ui,
                            icons::X,
                            i18n::cancel(locale),
                            ModalButtonStyle::Secondary,
                            ACTION_WIDTH,
                            true,
                        ) {
                            choice = Some(false);
                        }
                    });
                });
            });
        });
    if choice.is_none() && response.should_close() {
        Some(false)
    } else {
        choice
    }
}
