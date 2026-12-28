//! Script source written by engine command (MCP agents, sidebar actions) also
//! reaches the editor state, so it is listed, editable and saved like the
//! author's own. One-off executions (`eval_rhai_snippet`,
//! `run_control_script`) are deliberately left out.

use serde_json::{Map, Value, json};

use super::super::*;
use crate::editor::hud_editor::HudElementKind;
use crate::editor::script_editors::{self, ScriptKind};

/// Set on a meta whose scripts were removed by command, so that a save does not
/// take them back from a scene the engine stashed earlier.
pub(crate) const SCRIPTS_CLEARED: &str = "scriptsCleared";

impl EditorApp {
    /// Takes in a batch of agent commands. They reach the editor state before
    /// blueprint inheritance reads it, and the inherited ones afterwards.
    pub(crate) fn accept_agent_commands(&mut self, commands: &mut Vec<Value>) {
        for command in commands.iter() {
            self.mirror_script_command(command);
        }
        crate::editor::blueprint_inheritance::process_commands(self, commands);
        for command in commands.iter() {
            self.apply_engine_command(command);
        }
    }

    pub(super) fn mirror_script_command(&mut self, command: &Value) {
        let text = |key: &str| command.get(key).and_then(Value::as_str);
        let id = command.get("id").and_then(Value::as_u64);
        match text("cmd") {
            Some("load_script") => {
                if let (Some(id), Some(script_id), Some(name), Some(source)) =
                    (id, text("script_id"), text("name"), text("source"))
                {
                    upsert_script(self.script_meta(id), script_id, name, source);
                }
            }
            Some("unload_script") => {
                if let Some(id) = id {
                    let meta = self.script_meta(id);
                    meta.insert("scripts".into(), json!([]));
                    meta.insert(SCRIPTS_CLEARED.into(), json!(true));
                }
            }
            Some("set_control_bindings") => {
                if let (Some(id), Some(bindings)) = (id, command.get("bindings")) {
                    set_controls(self.script_meta(id), bindings);
                }
            }
            Some("apply_entity_restore") => {
                if let Some(id) = id {
                    self.mirror_restore(id, command);
                }
            }
            Some("load_scene_visual_script") => {
                if let (Some(scene_id), Some(source)) = (
                    command.get("scene_id").and_then(Value::as_u64),
                    text("source"),
                ) {
                    self.mirror_scene_script(scene_id, source);
                }
            }
            Some(cmd @ ("set_player_ui_button_script" | "set_player_ui_life_bar_script")) => {
                if let (Some(id), Some(source)) = (id, text("source")) {
                    let kind = if cmd == "set_player_ui_button_script" {
                        HudElementKind::Button
                    } else {
                        HudElementKind::LifeBar
                    };
                    self.mirror_element_script(command, kind, id, source);
                }
            }
            _ => {}
        }
    }

    /// The editor meta of an entity, created when it has none yet and holding
    /// the scripts the engine already reported for it.
    fn script_meta(&mut self, id: u64) -> &mut Map<String, Value> {
        let key = id.to_string();
        let known = self.project_state.entity_meta.contains_key(&key);
        let captured = self.captured_entity(id);
        let meta = self
            .project_state
            .entity_meta
            .entry(key)
            .or_insert(Value::Null);
        if !meta.is_object() {
            *meta = json!({});
        }
        let Value::Object(meta) = meta else {
            unreachable!("just made an object");
        };
        if let Some((entity, is_player)) = captured {
            if !known {
                describe(meta, &entity, is_player);
            }
            if !meta.contains_key("scripts")
                && let Some(scripts) = entity
                    .get("scripts")
                    .and_then(Value::as_array)
                    .filter(|list| !list.is_empty())
            {
                meta.insert("scripts".into(), Value::Array(scripts.clone()));
            }
        }
        meta
    }

    /// The entity as the last world snapshot saw it, and whether it is a player.
    fn captured_entity(&self, id: u64) -> Option<(Value, bool)> {
        let matches = |value: &&Value| value.get("id").and_then(Value::as_u64) == Some(id);
        self.project_state.scenes.iter().find_map(|scene| {
            let player = scene.get("player").filter(matches).or_else(|| {
                scene
                    .get("player")
                    .and_then(Value::as_array)
                    .and_then(|list| list.iter().find(matches))
            });
            if let Some(player) = player {
                return Some((player.clone(), true));
            }
            scene
                .get("entities")
                .and_then(Value::as_array)
                .and_then(|list| list.iter().find(matches))
                .map(|entity| (entity.clone(), false))
        })
    }

    fn mirror_restore(&mut self, id: u64, command: &Value) {
        let scripts = command.get("scripts").and_then(Value::as_array);
        let bindings = command.get("control_bindings").filter(|v| !v.is_null());
        if scripts.is_none() && bindings.is_none() {
            return;
        }
        let apply = |meta: &mut Map<String, Value>| {
            for script in scripts.into_iter().flatten() {
                if let (Some(script_id), Some(name), Some(source)) = (
                    script["id"].as_str(),
                    script["name"].as_str(),
                    script["source"].as_str(),
                ) {
                    upsert_script(meta, script_id, name, source);
                }
            }
            if let Some(bindings) = bindings {
                set_controls(meta, bindings);
            }
        };
        apply(self.script_meta(id));
        // `entity_restored` reinstates the archived meta of a removed entity.
        if let Some(meta) = self
            .removed_entity_meta
            .get_mut(&id)
            .and_then(Value::as_object_mut)
        {
            apply(meta);
        }
    }

    fn mirror_scene_script(&mut self, scene_id: u64, source: &str) {
        let scene = self
            .project_state
            .scenes
            .iter_mut()
            .find(|scene| scene.get("id").and_then(Value::as_u64) == Some(scene_id))
            .and_then(Value::as_object_mut);
        let stored = self.scene_scripts.contains_key(&scene_id)
            || scene
                .as_ref()
                .is_some_and(|scene| scene.contains_key("sceneScriptRhai"));
        // The editor re-sends "" for scenes without a script: nothing to store.
        if source.is_empty() && !stored {
            return;
        }
        if let Some(scene) = scene {
            scene.insert("sceneScriptRhai".into(), json!(source));
        }
        self.scene_scripts.insert(scene_id, source.to_string());
        // An open, unedited scene script window shows the new text.
        if self.left_sidebar.scene_script_open == Some(scene_id)
            && !script_editors::is_dirty(self, ScriptKind::Scene)
        {
            self.left_sidebar.scene_script_source = None;
            script_editors::forget_closed(self);
        }
    }

    fn mirror_element_script(
        &mut self,
        command: &Value,
        kind: HudElementKind,
        id: u64,
        source: &str,
    ) {
        let differs = |key: &str, shown: &str| {
            !shown.is_empty()
                && command
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| value != shown)
        };
        let shown = &mut self.hud_elements;
        if differs("scope", &shown.scope) || differs("screen_id", &shown.screen_id) {
            return;
        }
        if let Some(element) = shown
            .items
            .iter_mut()
            .find(|element| element.kind == kind && u64::from(element.id) == id)
        {
            element.script_rhai = source.to_string();
        }
    }
}

/// Fills the identity of a meta created from a captured entity.
fn describe(meta: &mut Map<String, Value>, entity: &Value, is_player: bool) {
    let text = |keys: &[&str]| {
        keys.iter()
            .filter_map(|key| entity.get(*key).and_then(Value::as_str))
            .find(|value| !value.is_empty())
    };
    let kind = match text(&["category", "kind"]) {
        _ if is_player => "character",
        Some("character" | "player") => "character",
        Some("environment" | "scenario") => "scenario",
        _ => "model",
    };
    meta.insert("kind".into(), json!(kind));
    if let Some(path) = text(&["model", "path"]) {
        meta.insert("path".into(), json!(path));
    }
    if let Some(name) = text(&["name"]) {
        meta.insert("name".into(), json!(name));
    }
    if let Some(controls) = ["controls", "control_bindings"]
        .iter()
        .find_map(|key| entity.get(*key).filter(|value| !value.is_null()))
    {
        meta.insert("controlBindings".into(), controls.clone());
    }
}

fn upsert_script(meta: &mut Map<String, Value>, id: &str, name: &str, source: &str) {
    meta.remove(SCRIPTS_CLEARED);
    let scripts = meta.entry("scripts").or_insert_with(|| json!([]));
    if !scripts.is_array() {
        *scripts = json!([]);
    }
    let Some(scripts) = scripts.as_array_mut() else {
        return;
    };
    let script = json!({ "id": id, "name": name, "source": source });
    match scripts.iter_mut().find(|item| item["id"] == id) {
        Some(existing) => *existing = script,
        None => scripts.push(script),
    }
}

fn set_controls(meta: &mut Map<String, Value>, bindings: &Value) {
    let mut store = bindings.clone();
    if let Some(store) = store.as_object_mut() {
        for mode in ["keyboard_mouse", "gamepad"] {
            store.entry(mode).or_insert_with(|| json!({}));
        }
    }
    meta.remove("controls");
    meta.insert("controlBindings".into(), store);
}

#[cfg(test)]
#[path = "script_mirror_tests.rs"]
mod tests;
