//! Native windows for renaming and deleting a project in the launcher.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui_phosphor::regular as icons;
use rai_engine_core::project_folder::validate_project_name;
use rai_engine_ui::widgets::{self, ModalButtonStyle};
use rai_engine_vulkan::SharedGpu;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::gpu::LauncherGpu;
use crate::i18n::{self, Locale};

pub(super) enum DialogKind {
    Rename {
        path: PathBuf,
        original: String,
        name: String,
        focus: bool,
    },
    Delete {
        path: PathBuf,
    },
}

pub(super) enum DialogResult {
    Rename { path: PathBuf, name: String },
    Delete(PathBuf),
    Cancelled,
}

pub(super) struct ProjectDialog {
    gpu: LauncherGpu,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    locale: Locale,
    kind: DialogKind,
    /// Kept last: the native window must outlive `gpu`.
    window: Arc<Window>,
}

impl ProjectDialog {
    pub(super) fn open(
        event_loop: &ActiveEventLoop,
        gpu: SharedGpu,
        locale: Locale,
        kind: DialogKind,
    ) -> Result<Self, String> {
        let (title, width, height) = match &kind {
            DialogKind::Rename { .. } => (i18n::rename_action(locale), 420.0, 220.0),
            DialogKind::Delete { .. } => (i18n::delete_project(locale), 420.0, 200.0),
        };
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_window_icon(rai_engine_core::platform::app_window_icon())
            .with_inner_size(LogicalSize::new(width, height))
            .with_resizable(false);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|error| format!("No se pudo crear la ventana del diálogo: {error}"))?,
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
        window.focus_window();
        window.request_redraw();
        Ok(Self {
            gpu,
            egui_ctx,
            egui_state,
            locale,
            kind,
            window,
        })
    }

    pub(super) fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(super) fn target(&self) -> &Path {
        match &self.kind {
            DialogKind::Rename { path, .. } | DialogKind::Delete { path } => path,
        }
    }

    pub(super) fn window_event(&mut self, event: &WindowEvent) -> Option<DialogResult> {
        if !matches!(event, WindowEvent::RedrawRequested) {
            let response = self.egui_state.on_window_event(self.window.as_ref(), event);
            if response.repaint {
                self.window.request_redraw();
            }
        }
        match event {
            WindowEvent::CloseRequested => Some(DialogResult::Cancelled),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if event.logical_key == Key::Named(NamedKey::Escape) {
                    Some(DialogResult::Cancelled)
                } else if event.logical_key == Key::Named(NamedKey::Enter) {
                    self.confirm_from_keyboard()
                } else {
                    None
                }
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

    fn confirm_from_keyboard(&self) -> Option<DialogResult> {
        let DialogKind::Rename {
            path,
            original,
            name,
            ..
        } = &self.kind
        else {
            return None;
        };
        let trimmed = name.trim().to_string();
        if !can_rename(self.locale, path, original, &trimmed) {
            return None;
        }
        Some(DialogResult::Rename {
            path: path.clone(),
            name: trimmed,
        })
    }

    fn render(&mut self) -> Option<DialogResult> {
        let Self {
            gpu,
            egui_ctx,
            egui_state,
            locale,
            kind,
            window,
        } = self;
        let mut action = None;
        let rendered = gpu.render(window.as_ref(), egui_ctx, egui_state, |ui| {
            widgets::modal_panel(ui, |ui| {
                ui.set_min_size(ui.available_size());
                match kind {
                    DialogKind::Rename {
                        path,
                        original,
                        name,
                        focus,
                    } => {
                        let trimmed = name.trim().to_string();
                        let problem = rename_problem(*locale, path, original, &trimmed);
                        let rename_enabled = can_rename(*locale, path, original, &trimmed);
                        widgets::modal_title(ui, i18n::rename_action(*locale));
                        ui.add_space(8.0);
                        widgets::caption(ui, i18n::project_name(*locale));
                        ui.add_space(4.0);
                        let field = widgets::text_field_with_id_salt(
                            ui,
                            360.0,
                            name,
                            i18n::project_name(*locale),
                            "projects_rename_name",
                        );
                        if *focus {
                            field.request_focus();
                            *focus = false;
                        }
                        if let Some(problem) = problem {
                            ui.add_space(4.0);
                            widgets::danger_text(ui, problem);
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::modal_button(
                                        ui,
                                        icons::PENCIL,
                                        i18n::rename_action(*locale),
                                        ModalButtonStyle::Primary,
                                        125.0,
                                        rename_enabled,
                                    ) {
                                        action = Some(DialogResult::Rename {
                                            path: path.clone(),
                                            name: trimmed.clone(),
                                        });
                                    }
                                    if widgets::modal_button(
                                        ui,
                                        icons::X,
                                        i18n::cancel(*locale),
                                        ModalButtonStyle::Secondary,
                                        100.0,
                                        true,
                                    ) {
                                        action = Some(DialogResult::Cancelled);
                                    }
                                },
                            );
                        });
                    }
                    DialogKind::Delete { path } => {
                        widgets::modal_title(ui, i18n::delete_project(*locale));
                        ui.add_space(8.0);
                        let name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or_default();
                        widgets::body_text(ui, &i18n::delete_project_confirm(*locale, name));
                        ui.add_space(4.0);
                        widgets::note(ui, &path.display().to_string());
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::modal_button(
                                        ui,
                                        icons::TRASH,
                                        i18n::delete_action(*locale),
                                        ModalButtonStyle::Danger,
                                        100.0,
                                        true,
                                    ) {
                                        action = Some(DialogResult::Delete(path.clone()));
                                    }
                                    if widgets::modal_button(
                                        ui,
                                        icons::X,
                                        i18n::cancel(*locale),
                                        ModalButtonStyle::Secondary,
                                        100.0,
                                        true,
                                    ) {
                                        action = Some(DialogResult::Cancelled);
                                    }
                                },
                            );
                        });
                    }
                }
            });
        });
        match rendered {
            Ok(repaint) if repaint.is_zero() => window.request_redraw(),
            Ok(_) => {}
            Err(message) => {
                eprintln!("[launcher] dialog render: {message}");
                return Some(DialogResult::Cancelled);
            }
        }
        action
    }
}

fn can_rename(locale: Locale, path: &Path, original: &str, trimmed: &str) -> bool {
    validate_project_name(trimmed).is_ok()
        && trimmed != original
        && !trimmed.is_empty()
        && rename_problem(locale, path, original, trimmed).is_none()
}

/// `None` when `trimmed` is a valid new name for `path`.
fn rename_problem(
    locale: Locale,
    path: &Path,
    original: &str,
    trimmed: &str,
) -> Option<&'static str> {
    match validate_project_name(trimmed) {
        Err(error) => i18n::project_name_problem(locale, error),
        Ok(name) if name == original => None,
        Ok(name) => {
            let target = path.parent().unwrap_or_else(|| Path::new("")).join(name);
            target.exists().then(|| i18n::name_taken(locale))
        }
    }
}
