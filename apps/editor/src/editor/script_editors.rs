//! Shared behaviour of the Rhai script editors: saving keeps the window open,
//! syntax errors are reported with their line, and unsaved text is never
//! dropped without asking.

use std::collections::HashMap;

use rai_engine_core::scripting::{ScriptEngineProfile, check_script_syntax};
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::NativeNested;
use crate::editor::i18n::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ScriptKind {
    Scene,
    UiScreen,
    Tooltip,
    Control,
    Entity,
    Blueprint,
}

const KINDS: [ScriptKind; 6] = [
    ScriptKind::Blueprint,
    ScriptKind::Control,
    ScriptKind::Entity,
    ScriptKind::Tooltip,
    ScriptKind::UiScreen,
    ScriptKind::Scene,
];

#[derive(Debug, Default)]
pub(crate) struct ScriptGuard {
    /// Per open editor: what it was editing and its last saved text.
    saved: HashMap<ScriptKind, (String, String)>,
    errors: HashMap<ScriptKind, String>,
    /// Editor waiting for the Save / Discard / Cancel answer.
    pub(crate) pending: Option<ScriptKind>,
    /// The question interrupted an application close.
    closing_app: bool,
    /// Every question was answered: the host goes on closing the application.
    pub(crate) resume_close: bool,
}

/// Identity and content of an open editor.
fn snapshot(app: &EditorApp, kind: ScriptKind) -> Option<(String, String)> {
    let sidebar = &app.left_sidebar;
    match kind {
        ScriptKind::Scene => Some((
            sidebar.scene_script_open?.to_string(),
            sidebar.scene_script_source.clone()?,
        )),
        ScriptKind::UiScreen => {
            let draft = sidebar.ui_screen_script.as_ref()?;
            Some((
                format!("{}/{}/{:?}", draft.scope, draft.id, draft.element_id),
                format!("{}\0{}", draft.open_key.to_uppercase(), draft.source),
            ))
        }
        ScriptKind::Tooltip => {
            let (name, source) = sidebar.tooltip_script_editor.as_ref()?;
            Some((String::new(), format!("{name}\0{source}")))
        }
        ScriptKind::Control => {
            let draft = app.control_bindings.editor.as_ref()?;
            Some((
                draft.control_key.clone(),
                format!("{}\0{}", draft.name, draft.source),
            ))
        }
        ScriptKind::Entity => match app.entity_properties.nested.as_ref()? {
            NativeNested::ScriptEditor { id, name, source } => Some((
                format!(
                    "{}/{}",
                    app.entity_properties
                        .entity
                        .as_ref()
                        .map(|entity| entity.id.to_string())
                        .unwrap_or_default(),
                    id
                ),
                format!("{name}\0{source}"),
            )),
            _ => None,
        },
        ScriptKind::Blueprint => {
            let draft = sidebar.blueprint_script.as_ref()?;
            Some((
                format!("{}/{}", draft.blueprint_id, draft.stored_id),
                format!("{}\0{}", draft.name, draft.source),
            ))
        }
    }
}

/// Records the text an editor opened with. Called before its widgets draw.
pub(crate) fn observe(app: &mut EditorApp, kind: ScriptKind) {
    forget_closed(app);
    let Some((identity, content)) = snapshot(app, kind) else {
        return;
    };
    let known = app.script_guard.saved.get(&kind);
    if known.is_none_or(|(saved, _)| *saved != identity) {
        app.script_guard.saved.insert(kind, (identity, content));
        app.script_guard.errors.remove(&kind);
    }
}

/// Drops what is remembered about editors that are no longer open.
pub(crate) fn forget_closed(app: &mut EditorApp) {
    for kind in KINDS {
        if snapshot(app, kind).is_none() {
            app.script_guard.saved.remove(&kind);
            app.script_guard.errors.remove(&kind);
        }
    }
}

pub(crate) fn is_dirty(app: &EditorApp, kind: ScriptKind) -> bool {
    match (snapshot(app, kind), app.script_guard.saved.get(&kind)) {
        (Some((identity, content)), Some((saved_identity, saved))) => {
            identity == *saved_identity && content != *saved
        }
        _ => false,
    }
}

/// Message shown under the editor after saving a script that does not compile.
pub(crate) fn error(app: &EditorApp, kind: ScriptKind) -> Option<String> {
    app.script_guard.errors.get(&kind).cloned()
}

/// Closes the editor, or asks first when it holds unsaved text. Returns `true`
/// when it was closed.
pub(crate) fn request_close(app: &mut EditorApp, kind: ScriptKind) -> bool {
    if is_dirty(app, kind) {
        app.script_guard.pending = Some(kind);
        return false;
    }
    close(app, kind);
    true
}

/// Asks about the first unsaved script before the application closes. Returns
/// `false` when there is none and closing can go on.
pub(crate) fn ask_before_exit(app: &mut EditorApp) -> bool {
    let Some(kind) = KINDS.into_iter().find(|kind| is_dirty(app, *kind)) else {
        return false;
    };
    app.script_guard.pending = Some(kind);
    app.script_guard.closing_app = true;
    true
}

/// `save`: `Some(true)` saves, `Some(false)` discards, `None` cancels.
pub(crate) fn answer_close(app: &mut EditorApp, save_it: Option<bool>) {
    let Some(kind) = app.script_guard.pending.take() else {
        return;
    };
    let closing_app = std::mem::take(&mut app.script_guard.closing_app);
    let closed = match save_it {
        Some(true) => {
            // A script with errors is saved but stays open to show them.
            let ok = save(app, kind) && error(app, kind).is_none();
            if ok {
                close(app, kind);
            }
            ok
        }
        Some(false) => {
            close(app, kind);
            true
        }
        None => false,
    };
    if closed && closing_app && !ask_before_exit(app) {
        app.script_guard.resume_close = true;
    }
}

/// Closes the editor dropping whatever it holds.
pub(crate) fn discard(app: &mut EditorApp, kind: ScriptKind) {
    close(app, kind);
}

fn close(app: &mut EditorApp, kind: ScriptKind) {
    match kind {
        ScriptKind::Scene => {
            app.left_sidebar.scene_script_open = None;
            app.left_sidebar.scene_script_source = None;
        }
        ScriptKind::UiScreen => {
            if let Some(draft) = app.left_sidebar.ui_screen_script.take()
                && draft.element_id.is_some()
            {
                crate::editor::hud_editor::begin_edit(app, &draft.scope, &draft.id);
            }
        }
        ScriptKind::Tooltip => app.left_sidebar.tooltip_script_editor = None,
        ScriptKind::Control => app.control_bindings.editor = None,
        ScriptKind::Entity => app.entity_properties.nested = None,
        ScriptKind::Blueprint => app.left_sidebar.blueprint_script = None,
    }
    forget_closed(app);
}

/// Stores the script where it belongs and leaves the editor open. Returns
/// `false` when it cannot be stored yet (a script without a name).
pub(crate) fn save(app: &mut EditorApp, kind: ScriptKind) -> bool {
    let source = match kind {
        ScriptKind::Scene => save_scene(app),
        ScriptKind::UiScreen => save_ui_screen(app),
        ScriptKind::Tooltip => save_tooltip(app),
        ScriptKind::Control => save_control(app),
        ScriptKind::Entity => save_entity(app),
        ScriptKind::Blueprint => crate::editor::ui::blueprint_scripts_modal::save(app),
    };
    let Some(source) = source else {
        return false;
    };
    if let Some(current) = snapshot(app, kind) {
        app.script_guard.saved.insert(kind, current);
    }
    let profile = if app.cli.context.is_3d() {
        ScriptEngineProfile::Engine3d
    } else {
        ScriptEngineProfile::Engine2d
    };
    match check_script_syntax(profile, &source, kind == ScriptKind::Scene) {
        Some((line, detail)) => {
            let message = format!(
                "{} {line}: {detail}",
                tr(app.cli.locale, "Syntax error on line")
            );
            app.push_log(format!("[Script] {message}"), true);
            app.script_guard.errors.insert(kind, message);
        }
        None => {
            app.script_guard.errors.remove(&kind);
        }
    }
    true
}

fn save_scene(app: &mut EditorApp) -> Option<String> {
    let scene_id = app.left_sidebar.scene_script_open?;
    let source = app.left_sidebar.scene_script_source.clone()?;
    app.scene_scripts.insert(scene_id, source.clone());
    app.send_engine(json!({
        "cmd": "load_scene_visual_script",
        "scene_id": scene_id,
        "source": source,
    }));
    Some(source)
}

fn save_ui_screen(app: &mut EditorApp) -> Option<String> {
    let draft = app.left_sidebar.ui_screen_script.as_mut()?;
    draft.open_key = draft.open_key.trim().to_uppercase();
    let scope = draft.scope.clone();
    let id = draft.id.clone();
    let source = draft.source.clone();
    let open_key = draft.open_key.clone();
    let element_id = draft.element_id;
    let is_life_bar = draft.element_kind.as_deref() == Some("life_bar");
    if let Some(element_id) = element_id {
        if let Some(element) = app
            .hud_elements
            .items
            .iter_mut()
            .find(|element| element.id == element_id)
        {
            element.script_rhai = source.clone();
        }
        app.send_engine(json!({
            "cmd": if is_life_bar {
                "set_player_ui_life_bar_script"
            } else {
                "set_player_ui_button_script"
            },
            "scope": scope,
            "screen_id": id,
            "id": element_id,
            "source": source,
        }));
    } else {
        if let Some(screen) = app
            .ui_screens
            .list_mut(&scope)
            .iter_mut()
            .find(|screen| screen.id == id)
        {
            screen.script_rhai = source.clone();
            screen.open_key = open_key;
        }
        app.sync_ui_kind(&scope);
    }
    app.push_log("[UI Menu] Script guardado", false);
    Some(source)
}

fn save_tooltip(app: &mut EditorApp) -> Option<String> {
    let (name, source) = app.left_sidebar.tooltip_script_editor.clone()?;
    if name.trim().is_empty() {
        return None;
    }
    let draft = &mut app.left_sidebar.tooltip_draft;
    draft.action_ref_name = name.trim().to_string();
    draft.action_ref_source = source.clone();
    Some(source)
}

fn save_control(app: &mut EditorApp) -> Option<String> {
    let draft = app.control_bindings.editor.clone()?;
    if draft.name.trim().is_empty() {
        return None;
    }
    let mode = app.control_bindings.mode;
    crate::editor::control_bindings::set_binding(
        app,
        mode,
        &draft.control_key,
        draft.name.trim(),
        &draft.source,
    );
    Some(draft.source)
}

fn save_entity(app: &mut EditorApp) -> Option<String> {
    let Some(NativeNested::ScriptEditor {
        id: mut script_id,
        name,
        source,
    }) = app.entity_properties.nested.clone()
    else {
        return None;
    };
    let entity = app.entity_properties.entity.clone()?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return None;
    }
    if script_id.is_empty() {
        script_id = rai_engine_core::resource_id::new_resource_id("scr");
    }
    let key = entity.id.to_string();
    let mut scripts: Vec<Value> = app
        .project_state
        .entity_meta
        .get(&key)
        .and_then(|meta| meta.get("scripts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entry = json!({ "id": script_id, "name": name, "source": source });
    if let Some(existing) = scripts
        .iter_mut()
        .find(|script| script.get("id").and_then(Value::as_str) == Some(script_id.as_str()))
    {
        *existing = entry;
    } else {
        scripts.push(entry);
    }
    // Las entidades creadas en la sesión aún no tienen meta: si no se inserta,
    // el script no queda en el editor y el blueprint convertido no puede
    // heredarlo.
    let kind = if app.entity_properties.is_character {
        "character"
    } else if app.entity_properties.is_environment {
        "scenario"
    } else {
        "model"
    };
    let path = app
        .entity_properties
        .current_model_path
        .clone()
        .unwrap_or_default();
    let meta = app
        .project_state
        .entity_meta
        .entry(key)
        .or_insert_with(|| json!({ "kind": kind, "path": path, "name": entity.name }));
    meta["scripts"] = json!(scripts);
    if let Some(NativeNested::ScriptEditor { id, .. }) = app.entity_properties.nested.as_mut() {
        *id = script_id.clone();
    }
    if let Some(script) = app
        .entity_properties
        .scripts
        .iter_mut()
        .find(|script| script.id == script_id)
    {
        script.name = name.clone();
        script.source = source.clone();
    } else {
        app.entity_properties
            .scripts
            .push(crate::editor::entity_properties::PropScript {
                id: script_id.clone(),
                name: name.clone(),
                source: source.clone(),
            });
    }
    app.send_engine(json!({
        "cmd": "load_script",
        "id": entity.id,
        "script_id": script_id,
        "name": name,
        "source": source,
    }));
    Some(source)
}

/// Ctrl+S inside a script window saves the script, not the project.
pub(crate) fn save_shortcut(ui: &mut egui::Ui) -> bool {
    ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
}

pub(crate) fn error_label(ui: &mut egui::Ui, message: Option<&str>) {
    if let Some(message) = message {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(message).color(crate::editor::theme::WARNING));
    }
}

#[cfg(test)]
#[path = "script_editors_tests.rs"]
mod tests;
