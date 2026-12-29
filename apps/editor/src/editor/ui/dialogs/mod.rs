//! Dialogs shown in their own native window (`dialog_window` slot).
//!
//! Internal (in-window) modals are forbidden: a view only records what it wants
//! to ask in `EditorApp`, [`pending`] turns that state into a window kind and the
//! host opens it above the editor, which stays blocked until it closes. The
//! slot is separate from the main modal one, so the window that asked (World
//! Generator, inspector, HUD editor...) stays open underneath.

mod confirm;
#[cfg(test)]
mod tests;

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::NativeNested;
use crate::editor::hud_editor::HudNested;
use crate::editor::i18n::{t_ctx, tr};
use crate::editor::modal_window::{FormDialog, NativeModal};
use crate::editor::script_editors::{self, ScriptKind};

pub(crate) use confirm::Choice;

/// The dialog the current state asks for. Confirmations come first: they are
/// often the follow-up of a form (load from another scene → globalize).
pub(crate) fn pending(app: &EditorApp) -> Option<NativeModal> {
    // The exit confirmation replaces everything; the rest waits for it.
    if app.exit_confirm_open {
        return None;
    }
    if let Some(source) = confirm::pending(app) {
        return Some(NativeModal::Confirm(source));
    }
    pending_form(app).map(NativeModal::Form)
}

fn pending_form(app: &EditorApp) -> Option<FormDialog> {
    let hud_open = app.hud_editor.open || app.hud_editor.mini_element.is_some();
    if app.project_name.is_some() {
        Some(FormDialog::ProjectName)
    } else if app.git.remote_draft.is_some() {
        Some(FormDialog::GitRemote)
    } else if app.left_sidebar.load_from_scene_open {
        Some(FormDialog::LoadFromScene)
    } else if app.worldgen.open && app.worldgen.scatter_editor.is_some() {
        Some(FormDialog::ScatterModel)
    } else if app.worldgen.open && app.worldgen.footstep_editor.is_some() {
        Some(FormDialog::FootstepSound)
    } else if app.left_sidebar.font_details.is_some() {
        Some(FormDialog::FontDetails)
    } else if app.right_sidebar.particles.modal.is_some() {
        Some(FormDialog::ParticleEmitter)
    } else if app.left_sidebar.quick_build_open && app.left_sidebar.blueprint_properties.is_some() {
        Some(FormDialog::BlueprintProperties)
    } else if app.left_sidebar.quick_build_open && app.left_sidebar.blueprint_script.is_some() {
        Some(FormDialog::BlueprintScript)
    } else if app.control_bindings.open && app.control_bindings.editor.is_some() {
        Some(FormDialog::ControlScript)
    } else if app.entity_properties.open
        && matches!(
            app.entity_properties.nested,
            Some(NativeNested::ScriptEditor { .. } | NativeNested::Animation { .. })
        )
    {
        Some(FormDialog::EntityEditor)
    } else if hud_open
        && app
            .hud_editor
            .nested
            .as_ref()
            .is_some_and(|nested| !matches!(nested, HudNested::ConfirmDelete(..)))
    {
        Some(FormDialog::HudPicker)
    } else {
        None
    }
}

/// Native title bar text.
pub(crate) fn title(app: &EditorApp, kind: NativeModal) -> String {
    let locale = app.cli.locale;
    match kind {
        NativeModal::Confirm(source) => confirm::content(app, source)
            .map(|content| content.title)
            .unwrap_or_default(),
        NativeModal::Form(FormDialog::ProjectName) => tr(locale, "Save project").to_string(),
        NativeModal::Form(FormDialog::GitRemote) => t_ctx(locale, "Push", "git").to_string(),
        NativeModal::Form(FormDialog::LoadFromScene) => {
            tr(locale, "Load from another scene").to_string()
        }
        NativeModal::Form(FormDialog::FontDetails) => tr(locale, "Font details").to_string(),
        NativeModal::Form(FormDialog::ScatterModel) => {
            crate::editor::ui::worldgen_modal::scatter_editor_title(app)
        }
        NativeModal::Form(FormDialog::FootstepSound) => {
            crate::editor::ui::worldgen_modal::footstep_editor_title(app)
        }
        NativeModal::Form(FormDialog::ParticleEmitter) => {
            tr(locale, "Particle emitter editor").to_string()
        }
        NativeModal::Form(FormDialog::BlueprintScript) => {
            tr(locale, "Blueprint scripts").to_string()
        }
        NativeModal::Form(FormDialog::BlueprintProperties) => {
            tr(locale, "Blueprint properties").to_string()
        }
        NativeModal::Form(FormDialog::ControlScript) => {
            crate::editor::ui::control_bindings_modal::script_editor_title(app)
        }
        NativeModal::Form(FormDialog::EntityEditor) => {
            crate::editor::ui::entity_properties_modal::nested_editor_title(app)
        }
        NativeModal::Form(FormDialog::HudPicker) => {
            crate::editor::ui::hud_editor_modal::picker_title(app)
        }
        _ => String::new(),
    }
}

/// Body of the dialog window. Confirmations only report the clicked button: the
/// host closes the window before applying it, so a follow-up file dialog is not
/// hidden behind it. Forms edit the app state themselves.
pub(crate) fn show_in_window(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    kind: NativeModal,
) -> Option<Choice> {
    match kind {
        NativeModal::Confirm(source) => return confirm::show(ui, app, source),
        NativeModal::Form(FormDialog::ProjectName) => {
            crate::editor::ui::project_name_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::GitRemote) => {
            crate::editor::ui::git_remote_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::LoadFromScene) => {
            crate::editor::ui::load_from_scene_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::ScatterModel) => {
            crate::editor::ui::worldgen_modal::show_scatter_editor(ui, app)
        }
        NativeModal::Form(FormDialog::FootstepSound) => {
            crate::editor::ui::worldgen_modal::show_footstep_editor(ui, app)
        }
        NativeModal::Form(FormDialog::FontDetails) => {
            crate::editor::ui::font_details_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::ParticleEmitter) => {
            crate::editor::ui::particles_config_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::BlueprintScript) => {
            crate::editor::ui::blueprint_scripts_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::BlueprintProperties) => {
            crate::editor::ui::blueprint_properties_modal::show_in_window(ui, app)
        }
        NativeModal::Form(FormDialog::ControlScript) => {
            crate::editor::ui::control_bindings_modal::show_script_editor(ui, app)
        }
        NativeModal::Form(FormDialog::EntityEditor) => {
            crate::editor::ui::entity_properties_modal::show_nested_editor(ui, app)
        }
        NativeModal::Form(FormDialog::HudPicker) => {
            crate::editor::ui::hud_editor_modal::show_picker(ui, app)
        }
        _ => {}
    }
    None
}

/// Applies a confirmation button, or cancels the dialog (Esc, close button).
pub(crate) fn resolve(app: &mut EditorApp, kind: NativeModal, choice: Choice) {
    match kind {
        NativeModal::Confirm(source) => confirm::apply(app, source, choice),
        NativeModal::Form(form) => cancel_form(app, form),
        _ => {}
    }
}

fn cancel_form(app: &mut EditorApp, form: FormDialog) {
    match form {
        FormDialog::ProjectName => app.project_name = None,
        FormDialog::GitRemote => app.git.remote_draft = None,
        FormDialog::LoadFromScene => {
            app.left_sidebar.load_from_scene_open = false;
            app.left_sidebar.load_from_scene_category = None;
        }
        FormDialog::FontDetails => {
            app.left_sidebar.font_details = None;
            // The preview family was registered in the window that is closing.
            app.left_sidebar.font_preview = None;
        }
        FormDialog::ParticleEmitter => app.right_sidebar.particles.modal = None,
        FormDialog::BlueprintScript => {
            script_editors::request_close(app, ScriptKind::Blueprint);
        }
        FormDialog::BlueprintProperties => {
            app.left_sidebar.blueprint_properties = None;
        }
        FormDialog::ControlScript => {
            script_editors::request_close(app, ScriptKind::Control);
        }
        FormDialog::EntityEditor => {
            script_editors::request_close(app, ScriptKind::Entity);
        }
        FormDialog::HudPicker => app.hud_editor.nested = None,
        FormDialog::ScatterModel => app.worldgen.scatter_editor = None,
        FormDialog::FootstepSound => app.worldgen.footstep_editor = None,
    }
}

/// Inner size the window opens with (logical px). The width stays; the height
/// follows the content, never below [`min_height`].
pub(crate) fn width(kind: NativeModal) -> f64 {
    match kind {
        NativeModal::Form(FormDialog::FontDetails) => 592.0,
        NativeModal::Form(FormDialog::ParticleEmitter) => 462.0,
        NativeModal::Form(FormDialog::BlueprintScript) => 748.0,
        NativeModal::Form(FormDialog::BlueprintProperties) => 440.0,
        NativeModal::Form(FormDialog::ControlScript) => 748.0,
        NativeModal::Form(FormDialog::EntityEditor) => 464.0,
        NativeModal::Form(FormDialog::HudPicker) => 352.0,
        NativeModal::Form(FormDialog::ScatterModel) => 420.0,
        NativeModal::Form(FormDialog::ProjectName) => 440.0,
        NativeModal::Form(FormDialog::GitRemote) => 440.0,
        _ => 412.0,
    }
}

/// Room for the combo popups, which cannot leave their native window.
pub(crate) fn min_height(kind: NativeModal) -> f64 {
    match kind {
        NativeModal::Form(FormDialog::ParticleEmitter) => 340.0,
        NativeModal::Form(FormDialog::HudPicker) => 300.0,
        NativeModal::Form(FormDialog::ScatterModel) => 460.0,
        NativeModal::Form(FormDialog::FootstepSound) => 340.0,
        _ => 0.0,
    }
}

/// Kinds that live in the `dialog_window` slot.
pub(crate) fn is_dialog(kind: NativeModal) -> bool {
    matches!(kind, NativeModal::Confirm(_) | NativeModal::Form(_))
}
