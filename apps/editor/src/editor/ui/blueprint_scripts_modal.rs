//! Native window that lists and edits the scripts a blueprint hands to its
//! instances. Opened from the blueprint cards of the quick build selector.

use egui::{Align, Layout};
use egui_code_editor::CodeEditor;
use egui_phosphor::regular as icons;
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::blueprint_inheritance::{set_blueprint_scripts, value_id};
use crate::editor::i18n::tr;
use crate::editor::script_editors::{self, ScriptKind};
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
use crate::editor::ui::scene_script_modal::{RAI_THEME, rhai_syntax};

/// Blueprint script being edited.
#[derive(Debug, Clone, Default)]
pub(crate) struct BlueprintScriptDraft {
    pub blueprint_id: String,
    /// Stable id the script is stored under; empty while it is new.
    pub stored_id: String,
    /// Display only.
    pub name: String,
    pub source: String,
    pub confirm_delete: bool,
}

fn scripts(app: &EditorApp, blueprint_id: &str) -> Vec<Value> {
    let blueprint = app
        .project_state
        .blueprints
        .iter()
        .find(|blueprint| value_id(blueprint.get("id")).as_deref() == Some(blueprint_id))
        .or_else(|| app.worldgen.find_engine_blueprint(blueprint_id));
    blueprint
        .and_then(|blueprint| blueprint.get("scripts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn text<'a>(script: &'a Value, key: &str) -> &'a str {
    script.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Draft of the stored script `id`, or a new one when there is none.
fn draft_of(app: &EditorApp, blueprint_id: &str, id: Option<&str>) -> BlueprintScriptDraft {
    let script = scripts(app, blueprint_id)
        .into_iter()
        .find(|script| Some(text(script, "id")) == id);
    let field = |key: &str| {
        script
            .as_ref()
            .map(|script| text(script, key).to_string())
            .unwrap_or_default()
    };
    BlueprintScriptDraft {
        blueprint_id: blueprint_id.to_string(),
        stored_id: field("id"),
        name: field("name"),
        source: field("source"),
        confirm_delete: false,
    }
}

/// Opens the editor on the first script of the blueprint.
pub(crate) fn open(app: &mut EditorApp, blueprint_id: &str) {
    let first = scripts(app, blueprint_id)
        .first()
        .map(|script| text(script, "id").to_string());
    app.left_sidebar.blueprint_script = Some(draft_of(app, blueprint_id, first.as_deref()));
}

/// Stores the draft in its blueprint. `None` while the script has no name.
pub(crate) fn save(app: &mut EditorApp) -> Option<String> {
    let draft = app.left_sidebar.blueprint_script.clone()?;
    let name = draft.name.trim().to_string();
    let known = app.project_state.blueprints.iter().any(|blueprint| {
        value_id(blueprint.get("id")).as_deref() == Some(draft.blueprint_id.as_str())
    }) || app
        .worldgen
        .find_engine_blueprint(&draft.blueprint_id)
        .is_some();
    if name.is_empty() || !known {
        return None;
    }
    let id = if draft.stored_id.is_empty() {
        rai_engine_core::resource_id::new_resource_id("scr")
    } else {
        draft.stored_id.clone()
    };
    let script = json!({ "id": id, "name": name, "source": draft.source });
    let mut list = scripts(app, &draft.blueprint_id);
    let position = list.iter().position(|item| text(item, "id") == id);
    match position {
        Some(index) => list[index] = script.clone(),
        None => list.push(script.clone()),
    }
    set_blueprint_scripts(app, &draft.blueprint_id, list);
    if let Some(open) = app.left_sidebar.blueprint_script.as_mut() {
        open.stored_id = id;
    }
    Some(draft.source)
}

/// Removes the script being edited and shows what is left.
pub(crate) fn delete(app: &mut EditorApp) {
    let Some(draft) = app.left_sidebar.blueprint_script.clone() else {
        return;
    };
    let mut list = scripts(app, &draft.blueprint_id);
    if !draft.stored_id.is_empty() {
        list.retain(|item| text(item, "id") != draft.stored_id);
    }
    set_blueprint_scripts(app, &draft.blueprint_id, list);
    script_editors::discard(app, ScriptKind::Blueprint);
    open(app, &draft.blueprint_id);
}

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    script_editors::observe(app, ScriptKind::Blueprint);
    let error = script_editors::error(app, ScriptKind::Blueprint);
    let dirty = script_editors::is_dirty(app, ScriptKind::Blueprint);
    let Some(mut draft) = app.left_sidebar.blueprint_script.clone() else {
        return;
    };
    let stored = scripts(app, &draft.blueprint_id);
    let names: Vec<String> = stored
        .iter()
        .map(|script| text(script, "name").to_string())
        .collect();
    let ids: Vec<String> = stored
        .iter()
        .map(|script| text(script, "id").to_string())
        .collect();
    let mut options = names.clone();
    options.push(tr(locale, "New script").to_string());
    let current = ids
        .iter()
        .position(|id| *id == draft.stored_id)
        .unwrap_or(names.len());
    let mut selected = current;

    let mut save = script_editors::save_shortcut(ui);
    let mut cancel = false;
    let syntax = rhai_syntax();

    ui_kit::modal_panel(ui, |ui| {
        // Switching scripts would drop the unsaved text.
        ui.add_enabled_ui(!dirty, |ui| {
            let width = ui.available_width();
            ui_kit::select_index(ui, "blueprint_script", width, &options, &mut selected);
        });
        ui.add_space(8.0);
        ui_kit::caption(ui, tr(locale, "Script name"));
        ui.add_space(4.0);
        ui_kit::text_field(ui, &mut draft.name, tr(locale, "Script name"));
        ui.add_space(8.0);

        let editor_width = ui.available_width();
        CodeEditor::default()
            .id_source("blueprint_rhai_editor")
            .with_rows(18)
            .with_fontsize(13.0)
            .with_theme(RAI_THEME)
            .with_numlines(true)
            .vscroll(false)
            .desired_width(editor_width)
            .show(ui, &mut draft.source, &syntax);

        script_editors::error_label(ui, error.as_deref());
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui_kit::modal_button(
                    ui,
                    icons::FLOPPY_DISK,
                    tr(locale, "Save script"),
                    ModalButtonStyle::Primary,
                    130.0,
                    !draft.name.trim().is_empty(),
                ) {
                    save = true;
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    ModalButtonStyle::Secondary,
                    100.0,
                    true,
                ) {
                    cancel = true;
                }
                if ui_kit::modal_button(
                    ui,
                    icons::TRASH,
                    tr(locale, "Delete"),
                    ModalButtonStyle::Danger,
                    110.0,
                    !draft.stored_id.is_empty(),
                ) {
                    draft.confirm_delete = true;
                }
            });
        });
    });

    if selected != current {
        let next = draft_of(
            app,
            &draft.blueprint_id,
            ids.get(selected).map(String::as_str),
        );
        script_editors::discard(app, ScriptKind::Blueprint);
        app.left_sidebar.blueprint_script = Some(next);
        return;
    }
    app.left_sidebar.blueprint_script = Some(draft);
    if save {
        script_editors::save(app, ScriptKind::Blueprint);
    }
    if cancel {
        script_editors::request_close(app, ScriptKind::Blueprint);
    }
}

#[cfg(test)]
#[path = "blueprint_scripts_modal_tests.rs"]
mod tests;
