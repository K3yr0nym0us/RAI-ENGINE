//! `editor_action` handlers for the project catalogs the editor owns: UI screens,
//! blueprints and interaction tooltips. They reuse the code paths of the UI.

use serde_json::{Map, Value, json};

use crate::editor::app::EditorApp;
use crate::editor::entity_properties::ConvertBlueprintDraft;
use crate::editor::ui::convert_blueprint_modal::{blueprint_category, convert_to_blueprint};
use crate::editor::ui::sidebar_left::{TooltipDraft, sync_command};
use crate::editor::user_textures;
use rai_engine_core::player_ui::scope::{UI_KINDS, UiSlot};

pub(crate) fn run(app: &mut EditorApp, action: &str, args: &Value) -> Result<Value, String> {
    let args = args
        .as_object()
        .ok_or_else(|| "editor_action args must be an object".to_string())?;
    let allowed: &[&str] = match action {
        "list_screens" | "end_edit_screen" | "list_blueprints" | "list_project_textures" => &[],
        "list_tooltips" => &["owner_entity_id", "entity_id", "compact"],
        "import_texture" => &["path", "category"],
        "remove_texture" => &["id"],
        "create_screen" => &["scope", "name"],
        "update_screen" => &[
            "id",
            "name",
            "active",
            "script",
            "open_key",
            "open_sound",
            "back_sound",
        ],
        "delete_screen" | "duplicate_screen" | "edit_screen" | "delete_blueprint"
        | "delete_tooltip" => &["id"],
        "set_screen_scope" => &["id", "global"],
        "create_blueprint" => &["entity_id", "entity_ids", "name"],
        "place_blueprint" => &[
            "id",
            "position",
            "rotation",
            "scale",
            "name",
            "collision",
            "physics_enabled",
            "physics_type",
            "interactable",
        ],
        "update_blueprint" => &[
            "id",
            "name",
            "category",
            "scale",
            "rotation",
            "physics_enabled",
            "physics_type",
            "scripts",
        ],
        "create_tooltip" => TOOLTIP_FIELDS,
        "update_tooltip" => &[TOOLTIP_FIELDS, &["id"]].concat(),
        _ => return Err(format!("unknown editor action: {action}")),
    };
    if let Some(key) = args.keys().find(|key| !allowed.contains(&key.as_str())) {
        if allowed.is_empty() {
            return Err(format!(
                "unknown argument '{key}' for {action}; {action} takes no arguments"
            ));
        }
        if key == "active" && matches!(action, "create_tooltip" | "update_tooltip") {
            return Err(format!(
                "'active' is read-only (returned by list_tooltips) and {action} does not accept \
                 it; to switch a tooltip on or off, send the engine command \
                 {{\"cmd\":\"set_interactable\",\"id\":<entity id>,\"enabled\":true|false,\
                 \"tooltip_id\":\"<tooltip id>\"}}"
            ));
        }
        return Err(format!(
            "unknown argument '{key}' for {action}; expected: {}",
            allowed.join(", ")
        ));
    }
    match action {
        "list_screens" => Ok(list_screens(app)),
        "list_project_textures" => Ok(Value::Array(
            user_textures::list(&app.project_state)
                .iter()
                .map(|t| {
                    json!({ "id": t.id, "name": t.name, "path": t.path, "category": t.category })
                })
                .collect(),
        )),
        "import_texture" => {
            let source = std::path::Path::new(required_str(args, "path")?);
            let category = required_str(args, "category")?;
            let texture = user_textures::add(app, source, category)?;
            Ok(json!({ "ok": true, "id": texture.id, "path": texture.path }))
        }
        "remove_texture" => {
            user_textures::delete(app, required_str(args, "id")?)?;
            Ok(json!({ "ok": true }))
        }
        "create_screen" => create_screen(app, args),
        "update_screen" => update_screen(app, args),
        "delete_screen" => {
            let (scope, id) = find_screen(app, args)?;
            if app.hud_editor.open && app.hud_editor.screen_id == id {
                crate::editor::hud_editor::end_edit(app);
            }
            crate::editor::hud_editor::delete_screen(app, scope, &id);
            Ok(json!({ "ok": true, "id": id }))
        }
        "duplicate_screen" => {
            let (scope, id) = find_screen(app, args)?;
            let copy = crate::editor::ui_scope::duplicate_screen(app, &id)
                .ok_or_else(|| format!("unknown screen id: {id}"))?;
            Ok(json!({ "ok": true, "id": copy, "scope": scope }))
        }
        "set_screen_scope" => {
            let (_, id) = find_screen(app, args)?;
            let global = optional_bool(args, "global")?.ok_or("args.global is required")?;
            if !global && app.ui_scene().is_none() {
                return Err("no active scene".into());
            }
            let draft = crate::editor::ui_scope::UiScopeDraft {
                id: id.clone(),
                name: id.clone(),
                global,
            };
            crate::editor::ui_scope::set_scope(app, &draft);
            Ok(json!({ "ok": true, "id": id, "global": global }))
        }
        "edit_screen" => {
            let (scope, id) = find_screen(app, args)?;
            crate::editor::hud_editor::begin_edit(app, scope, &id);
            Ok(json!({ "ok": true, "id": id, "scope": scope }))
        }
        "end_edit_screen" => {
            crate::editor::hud_editor::end_edit(app);
            Ok(json!({ "ok": true }))
        }
        "list_blueprints" => {
            let mut blueprints = app.project_state.blueprints.clone();
            for blueprint in blueprints.iter_mut().filter_map(Value::as_object_mut) {
                blueprint.remove("merged_mesh");
                if let Some(parts) = blueprint.get_mut("parts").and_then(Value::as_array_mut) {
                    for part in parts.iter_mut().filter_map(Value::as_object_mut) {
                        part.remove("merged_mesh");
                    }
                }
            }
            for generated in &app.worldgen.engine_blueprints {
                let id = generated.get("id").and_then(Value::as_str).unwrap_or("");
                if id.is_empty()
                    || blueprints
                        .iter()
                        .any(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(id))
                {
                    continue;
                }
                let mut entry = generated.clone();
                if let Some(object) = entry.as_object_mut() {
                    object.remove("merged_mesh");
                }
                blueprints.push(entry);
            }
            Ok(json!({ "blueprints": blueprints }))
        }
        "create_blueprint" => create_blueprint(app, args),
        "place_blueprint" => place_blueprint(app, args),
        "update_blueprint" => update_blueprint(app, args),
        "delete_blueprint" => delete_blueprint(app, args),
        "list_tooltips" => list_tooltips(app, args),
        // Tooltips are listed under their entity: one without it would be in no window.
        "create_tooltip" if args.get("entity_id").is_none() => {
            Err("args.entity_id is required".into())
        }
        "create_tooltip" => upsert_tooltip(app, args, None),
        "update_tooltip" => {
            let id = required_str(args, "id")?.to_string();
            upsert_tooltip(app, args, Some(id))
        }
        "delete_tooltip" => {
            let id = required_str(args, "id")?;
            let list = &mut app.project_state.interaction_tooltips;
            let before = list.len();
            list.retain(|item| item.get("id").and_then(Value::as_str) != Some(id));
            if list.len() == before {
                return Err(format!("unknown tooltip id: {id}"));
            }
            app.send_engine(sync_command(app));
            Ok(json!({ "ok": true, "id": id }))
        }
        _ => Err(format!("unknown editor action: {action}")),
    }
}

pub(crate) fn is_editor_action(action: &str) -> bool {
    matches!(
        action,
        "open_panel"
            | "save_project"
            | "list_screens"
            | "create_screen"
            | "update_screen"
            | "delete_screen"
            | "duplicate_screen"
            | "set_screen_scope"
            | "edit_screen"
            | "end_edit_screen"
            | "list_blueprints"
            | "create_blueprint"
            | "place_blueprint"
            | "update_blueprint"
            | "delete_blueprint"
            | "list_project_textures"
            | "import_texture"
            | "remove_texture"
            | "list_tooltips"
            | "create_tooltip"
            | "update_tooltip"
            | "delete_tooltip"
            | "simulate_input"
            | "lease"
    )
}

fn list_tooltips(app: &EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let owner = match (args.get("owner_entity_id"), args.get("entity_id")) {
        (Some(value), _) | (None, Some(value)) => Some(
            value
                .as_u64()
                .ok_or_else(|| "args.owner_entity_id must be an entity id".to_string())?,
        ),
        _ => None,
    };
    let Some(owner_id) = owner else {
        return Ok(json!({ "tooltips": app.project_state.interaction_tooltips }));
    };
    let (assigned, enabled) = interactable_of(app, owner_id);
    let tooltips: Vec<Value> = app
        .project_state
        .interaction_tooltips
        .iter()
        .filter(|tooltip| {
            let def_owner = tooltip.get("owner_entity_id").and_then(Value::as_u64);
            let id = tooltip.get("id").and_then(Value::as_str);
            def_owner == Some(owner_id)
                || (def_owner.is_none()
                    && assigned
                        .as_deref()
                        .is_some_and(|assigned| Some(assigned) == id))
        })
        .map(|tooltip| {
            let id = tooltip.get("id").and_then(Value::as_str);
            let active = enabled
                && assigned
                    .as_deref()
                    .is_some_and(|assigned| Some(assigned) == id);
            let mut value = tooltip.clone();
            if let Some(object) = value.as_object_mut() {
                object.insert("active".into(), json!(active));
                object
                    .entry("owner_entity_id".to_string())
                    .or_insert_with(|| json!(owner_id));
            }
            value
        })
        .collect();
    Ok(json!({ "tooltips": tooltips }))
}

/// Assigned tooltip and whether the entity is interactable; the engine wins
/// while the entity is selected, otherwise the saved editor metadata is used.
fn interactable_of(app: &EditorApp, entity_id: u64) -> (Option<String>, bool) {
    if let Some(selected) = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == entity_id)
    {
        return (selected.tooltip_id.clone(), selected.interactable_enabled);
    }
    let interactable = app
        .project_state
        .entity_meta_for(entity_id)
        .and_then(|meta| meta.get("interactable"));
    let tooltip_id = interactable
        .and_then(|value| value.get("tooltip_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let enabled = interactable
        .and_then(|value| value.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(tooltip_id.is_some());
    (tooltip_id, enabled)
}

fn required_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("args.{key} (non-empty string) is required"))
}

fn optional_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(format!("args.{key} must be a string")),
    }
}

fn optional_bool(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("args.{key} must be a boolean")),
    }
}

fn numbers<const N: usize>(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<[f64; N]>, String> {
    let Some(value) = args.get(key) else {
        return Ok(None);
    };
    let list: Option<Vec<f64>> = value
        .as_array()
        .and_then(|items| items.iter().map(Value::as_f64).collect());
    list.and_then(|list| <[f64; N]>::try_from(list).ok())
        .map(Some)
        .ok_or_else(|| format!("args.{key} must be an array of {N} numbers"))
}

// ---- UI screens ----

fn list_screens(app: &EditorApp) -> Value {
    let list = |kind: &str| -> Vec<Value> {
        app.ui_screens
            .list(kind)
            .iter()
            .map(|s| {
                let active = UiSlot::of(kind, &s.id)
                    .is_some_and(|slot| app.ui_active(slot).as_ref() == Some(&s.id));
                json!({
                    "id": s.id, "name": s.name, "active": active,
                    "script": s.script_rhai, "open_key": s.open_key,
                    "open_sound": s.open_sound, "back_sound": s.back_sound,
                    "scene_id": s.scene_id,
                })
            })
            .collect()
    };
    json!({
        "player": list("player"), "menu": list("menu"),
        "belt": list("belt"), "life": list("life"),
    })
}

fn find_screen(
    app: &EditorApp,
    args: &Map<String, Value>,
) -> Result<(&'static str, String), String> {
    let id = required_str(args, "id")?;
    app.ui_screens
        .find(id)
        .map(|(kind, _)| (kind, id.to_string()))
        .ok_or_else(|| format!("unknown screen id: {id}"))
}

fn create_screen(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let scope = required_str(args, "scope")?;
    if !UI_KINDS.contains(&scope) {
        return Err("args.scope must be player, menu, belt or life".into());
    }
    let name = required_str(args, "name")?;
    let id = match scope {
        "belt" | "life" => crate::editor::hud_editor::create_overlay(app, scope, name),
        _ => crate::editor::hud_editor::create_screen(app, scope, name),
    };
    Ok(json!({ "ok": true, "id": id, "scope": scope }))
}

fn update_screen(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let (kind, id) = find_screen(app, args)?;
    let name = optional_str(args, "name")?.map(str::trim);
    let script = optional_str(args, "script")?;
    let open_key = optional_str(args, "open_key")?;
    let open_sound = optional_str(args, "open_sound")?;
    let back_sound = optional_str(args, "back_sound")?;
    let active = optional_bool(args, "active")?;
    if name == Some("") {
        return Err("args.name must not be empty".into());
    }
    let menu_only = [script, open_key, open_sound, back_sound];
    if kind != "menu" && menu_only.iter().any(Option::is_some) {
        return Err("script, open_key and the sounds only apply to menu screens".into());
    }
    for screen in app.ui_screens.list_mut(kind) {
        if screen.id != id {
            continue;
        }
        if let Some(name) = name {
            screen.name = name.to_string();
        }
        if let Some(script) = script {
            screen.script_rhai = script.to_string();
        }
        if let Some(open_key) = open_key {
            screen.open_key = open_key.trim().to_uppercase();
        }
        if let Some(sound) = open_sound {
            screen.open_sound = sound.to_string();
        }
        if let Some(sound) = back_sound {
            screen.back_sound = sound.to_string();
        }
    }
    app.sync_ui_kind(kind);
    if let Some(active) = active {
        let slot = app
            .ui_screens
            .find(&id)
            .and_then(|(kind, s)| UiSlot::of(kind, &s.id))
            .ok_or("menus opened by their key have no active one")?;
        if active {
            app.activate_ui(slot, Some(&id));
        } else if app.ui_active(slot).as_ref() == Some(&id) {
            app.activate_ui(slot, None);
        }
    }
    Ok(json!({ "ok": true, "id": id }))
}

// ---- Blueprints ----

fn blueprint_index(app: &EditorApp, args: &Map<String, Value>) -> Result<usize, String> {
    let id = required_str(args, "id")?;
    app.project_state
        .blueprints
        .iter()
        .position(|b| b.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| format!("unknown blueprint id: {id}"))
}

fn create_blueprint(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    if let Some(value) = args.get("entity_ids") {
        let list = value
            .as_array()
            .ok_or_else(|| "args.entity_ids must be an array of entity ids".to_string())?;
        let mut ids = Vec::with_capacity(list.len());
        for item in list {
            let id = item
                .as_u64()
                .ok_or_else(|| "args.entity_ids must contain entity ids".to_string())?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            return Err("args.entity_ids must not be empty".into());
        }
        if ids.len() > 1 {
            let entity_names: Vec<String> = ids
                .iter()
                .map(|&id| entity_name_for(app, id).unwrap_or_else(|| format!("Entity_{id}")))
                .collect();
            let name = optional_str(args, "name")?
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let id = crate::editor::ui::convert_blueprint_modal::convert_group_to_blueprint(
                app,
                &ids,
                &entity_names,
                name,
                None,
                true,
            );
            return Ok(json!({ "ok": true, "id": id, "group": true }));
        }
    }
    let entity_id = args
        .get("entity_id")
        .and_then(Value::as_u64)
        .or_else(|| {
            args.get("entity_ids")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(Value::as_u64)
        })
        .ok_or_else(|| "args.entity_id or args.entity_ids is required".to_string())?;
    let entity = app
        .selected_entity
        .as_ref()
        .filter(|entity| entity.id == entity_id)
        .ok_or_else(|| {
            "the entity is not selected: send engine_command select_entity with wait_for entity_selected first"
                .to_string()
        })?;
    let draft = ConvertBlueprintDraft {
        entity_ids: vec![entity_id],
        entity_names: vec![entity.name.clone()],
        from_inspector: false,
    };
    let id = convert_to_blueprint(app, &draft);
    if let Some(name) = optional_str(args, "name")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(blueprint) = app
            .project_state
            .blueprints
            .iter_mut()
            .find(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        blueprint["name"] = json!(name);
    }
    Ok(json!({ "ok": true, "id": id }))
}

fn entity_name_for(app: &EditorApp, id: u64) -> Option<String> {
    app.project_state
        .entity_meta_for(id)
        .and_then(|meta| meta.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn place_blueprint(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let id = required_str(args, "id")?.to_string();
    let blueprint = app
        .project_state
        .blueprints
        .iter()
        .find(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(id.as_str()))
        .cloned()
        .or_else(|| app.worldgen.find_engine_blueprint(&id).cloned())
        .ok_or_else(|| format!("unknown blueprint id: {id}"))?;
    if crate::editor::blueprint_inheritance::is_group_blueprint(&blueprint)
        && blueprint
            .get("parts")
            .and_then(Value::as_array)
            .is_none_or(|parts| parts.is_empty())
    {
        return Err(
            "blueprint parts are not captured yet; wait for blueprint_group_geometry and retry"
                .into(),
        );
    }
    let position = numbers::<3>(args, "position")?.unwrap_or([0.0; 3]);
    let rotation = numbers::<4>(args, "rotation")?;
    let scale = numbers::<3>(args, "scale")?;
    let meta = crate::editor::ui::quick_build_modal::placement_blueprint_meta(&blueprint);
    let mut command = json!({
        "cmd": "spawn_blueprint_instance",
        "blueprint": meta,
        "position": position,
    });
    if let Some(rotation) = rotation {
        command["rotation"] = json!(rotation);
    }
    if let Some(scale) = scale {
        command["scale"] = json!(scale);
    }
    for key in [
        "name",
        "collision",
        "physics_enabled",
        "physics_type",
        "interactable",
    ] {
        if let Some(value) = args.get(key) {
            command[key] = value.clone();
        }
    }
    app.send_engine(command);
    Ok(json!({ "ok": true, "queued": true, "blueprint_id": id }))
}

type BlueprintPatch = (Map<String, Value>, Option<Vec<Value>>);

fn blueprint_patch(args: &Map<String, Value>) -> Result<BlueprintPatch, String> {
    let mut patch = Map::new();
    if let Some(name) = optional_str(args, "name")? {
        patch.insert("name".into(), json!(name));
    }
    if let Some(category) = optional_str(args, "category")? {
        let (entity_category, category) = blueprint_category(category);
        patch.insert("entity_category".into(), json!(entity_category));
        patch.insert("category".into(), json!(category));
    }
    if let Some(scale) = numbers::<3>(args, "scale")? {
        patch.insert("scale".into(), json!(scale));
    }
    if let Some(rotation) = numbers::<4>(args, "rotation")? {
        patch.insert("rotation".into(), json!(rotation));
    }
    if let Some(enabled) = optional_bool(args, "physics_enabled")? {
        patch.insert("physics_enabled".into(), json!(enabled));
    }
    if let Some(body) = optional_str(args, "physics_type")? {
        patch.insert("physics_type".into(), json!(body));
    }
    let mut scripts_with_ids = None;
    if let Some(scripts) = args.get("scripts") {
        let Some(list) = scripts.as_array() else {
            return Err("args.scripts must be an array of {name, source}".into());
        };
        let mut prepared = Vec::with_capacity(list.len());
        for script in list {
            let (Some(name), Some(source)) = (
                script.get("name").and_then(Value::as_str),
                script.get("source").and_then(Value::as_str),
            ) else {
                return Err("args.scripts must be an array of {name, source}".into());
            };
            let id = script
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| rai_engine_core::resource_id::new_resource_id("scr"));
            prepared.push(json!({ "id": id, "name": name, "source": source }));
        }
        scripts_with_ids = Some(prepared);
    }
    Ok((patch, scripts_with_ids))
}

fn update_engine_blueprint(
    app: &mut EditorApp,
    id: &str,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let (patch, scripts_with_ids) = blueprint_patch(args)?;
    let mut command = Map::new();
    command.insert("cmd".into(), json!("update_blueprint"));
    command.insert("blueprint_id".into(), json!(id));
    let mut local = Map::new();
    if let Some(name) = patch.get("name") {
        command.insert("name".into(), name.clone());
        local.insert("name".into(), name.clone());
    }
    if let Some(category) = patch
        .get("entity_category")
        .or_else(|| patch.get("category"))
    {
        command.insert("category".into(), category.clone());
        local.insert("category".into(), category.clone());
    }
    for key in ["scale", "rotation", "physics_enabled", "physics_type"] {
        if let Some(value) = patch.get(key) {
            command.insert(key.into(), value.clone());
            local.insert(key.into(), value.clone());
        }
    }
    if let Some(scripts) = &scripts_with_ids {
        let scripts = json!(scripts);
        command.insert("scripts".into(), scripts.clone());
        local.insert("scripts".into(), scripts);
    }
    app.send_engine(Value::Object(command));
    app.worldgen
        .update_engine_blueprint_local(id, &Value::Object(local));
    Ok(json!({ "ok": true, "id": id }))
}

fn update_blueprint(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let id = required_str(args, "id")?.to_string();
    let index = app
        .project_state
        .blueprints
        .iter()
        .position(|b| b.get("id").and_then(Value::as_str) == Some(id.as_str()));
    let Some(index) = index else {
        if app.worldgen.find_engine_blueprint(&id).is_some() {
            return update_engine_blueprint(app, &id, args);
        }
        return Err(format!("unknown blueprint id: {id}"));
    };
    let (patch, scripts_with_ids) = blueprint_patch(args)?;
    let blueprint = app.project_state.blueprints[index]
        .as_object_mut()
        .ok_or_else(|| "corrupt blueprint entry".to_string())?;
    blueprint.extend(patch);
    let id = blueprint.get("id").cloned().unwrap_or(Value::Null);
    if let Some(scripts) = scripts_with_ids
        && let Some(blueprint_id) = crate::editor::blueprint_inheritance::value_id(Some(&id))
    {
        crate::editor::blueprint_inheritance::set_blueprint_scripts(app, &blueprint_id, scripts);
    }
    Ok(json!({ "ok": true, "id": id }))
}

fn delete_blueprint(app: &mut EditorApp, args: &Map<String, Value>) -> Result<Value, String> {
    let index = blueprint_index(app, args)?;
    let blueprint = app.project_state.blueprints.remove(index);
    let id = blueprint.get("id").cloned().unwrap_or(Value::Null);
    // Unlink the entities that pointed at it.
    for meta in app
        .project_state
        .entity_meta
        .values_mut()
        .filter_map(Value::as_object_mut)
    {
        if meta.get("blueprintId") == Some(&id) {
            meta.remove("blueprintId");
            meta.remove("blueprintPart");
            meta.remove("blueprintSource");
        }
    }
    Ok(json!({ "ok": true, "id": id }))
}

// ---- Interaction tooltips ----

const TOOLTIP_FIELDS: &[&str] = &[
    "name",
    "key",
    "trigger",
    "action",
    "script",
    "script_name",
    "animation_id",
    "max_distance",
    "tooltip_distance",
    "once",
    "highlight",
    "highlight_color",
    "entity_id",
];

fn upsert_tooltip(
    app: &mut EditorApp,
    args: &Map<String, Value>,
    id: Option<String>,
) -> Result<Value, String> {
    let list = &app.project_state.interaction_tooltips;
    let mut draft = match &id {
        Some(id) => TooltipDraft::from_value(
            list.iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
                .ok_or_else(|| format!("unknown tooltip id: {id}"))?,
        ),
        None => TooltipDraft {
            id: next_tooltip_id(list),
            name: required_str(args, "name")?.to_string(),
            ..TooltipDraft::default()
        },
    };
    if let Some(name) = optional_str(args, "name")? {
        draft.name = name.to_string();
    }
    if let Some(key) = optional_str(args, "key")? {
        draft.key = key.trim().to_uppercase();
    }
    if let Some(trigger) = optional_str(args, "trigger")? {
        if !matches!(trigger, "press" | "hold") {
            return Err("args.trigger must be press or hold".into());
        }
        draft.trigger = trigger.to_string();
    }
    if let Some(action) = optional_str(args, "action")? {
        if !matches!(action, "script" | "animation") {
            return Err("args.action must be script or animation".into());
        }
        draft.action = action.to_string();
    }
    if let Some(script) = optional_str(args, "script")? {
        draft.action_ref_source = script.to_string();
        if draft.action_ref_name.is_empty() {
            draft.action_ref_name = format!("{}_script", draft.id);
        }
    }
    if let Some(name) = optional_str(args, "script_name")? {
        draft.action_ref_name = name.to_string();
    }
    if let Some(animation) = optional_str(args, "animation_id")? {
        draft.animation_id = animation.to_string();
    }
    for (key, target) in [
        ("max_distance", &mut draft.max_distance),
        ("tooltip_distance", &mut draft.tooltip_distance),
    ] {
        if let Some(value) = args.get(key) {
            let value = value
                .as_f64()
                .filter(|v| *v > 0.0)
                .ok_or_else(|| format!("args.{key} must be a positive number"))?;
            *target = value.to_string();
        }
    }
    draft.once = optional_bool(args, "once")?.unwrap_or(draft.once);
    draft.highlight = optional_bool(args, "highlight")?.unwrap_or(draft.highlight);
    if let Some(color) = numbers::<3>(args, "highlight_color")? {
        draft.highlight_color = color.map(|channel| channel.clamp(0.0, 255.0) as u8);
    }
    if let Some(owner) = args.get("entity_id") {
        draft.owner_entity_id = Some(
            owner
                .as_u64()
                .ok_or_else(|| "args.entity_id must be an entity id".to_string())?,
        );
    }
    let value = draft.to_value();
    let list = &mut app.project_state.interaction_tooltips;
    match list
        .iter_mut()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(draft.id.as_str()))
    {
        Some(existing) => *existing = value,
        None => list.push(value),
    }
    app.send_engine(sync_command(app));
    Ok(json!({ "ok": true, "id": draft.id }))
}

fn next_tooltip_id(list: &[Value]) -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    // Two calls within the same millisecond must not share an id.
    (0..)
        .map(|offset| format!("tt_{}", millis + offset))
        .find(|id| {
            list.iter()
                .all(|item| item.get("id").and_then(Value::as_str) != Some(id))
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    fn app() -> EditorApp {
        EditorApp::new(Cli::default())
    }

    #[test]
    fn menu_screen_keeps_script_and_open_key() {
        let mut app = app();
        let created = run(
            &mut app,
            "create_screen",
            &json!({"scope":"menu","name":"Victory"}),
        )
        .unwrap();
        let id = created["id"].clone();
        run(
            &mut app,
            "update_screen",
            &json!({"id": id, "script":"fn on_ui_start() {}", "open_key":"f5"}),
        )
        .unwrap();
        let screen = app.ui_screens.menu.iter().find(|s| s.name == "Victory");
        let screen = screen.expect("screen");
        assert_eq!(screen.open_key, "F5");
        assert_eq!(screen.script_rhai, "fn on_ui_start() {}");
        run(&mut app, "delete_screen", &json!({"id": id})).unwrap();
        assert!(app.ui_screens.menu.iter().all(|s| s.name != "Victory"));
    }

    #[test]
    fn tooltip_crud_reaches_project_state() {
        let mut app = app();
        let first = run(
            &mut app,
            "create_tooltip",
            &json!({"name":"Door","entity_id":4}),
        )
        .unwrap();
        let second = run(
            &mut app,
            "create_tooltip",
            &json!({"name":"Key","entity_id":4}),
        )
        .unwrap();
        assert_ne!(first["id"], second["id"]);
        run(
            &mut app,
            "update_tooltip",
            &json!({"id": first["id"], "key":"e", "max_distance": 2.5}),
        )
        .unwrap();
        let door = app
            .project_state
            .interaction_tooltips
            .iter()
            .find(|t| t["id"] == first["id"])
            .expect("tooltip");
        assert_eq!(door["name"], "Door");
        assert_eq!(door["key"], "E");
        assert_eq!(door["max_distance"], "2.5");
        run(&mut app, "delete_tooltip", &json!({"id": first["id"]})).unwrap();
        assert!(run(&mut app, "delete_tooltip", &json!({"id": first["id"]})).is_err());
    }

    #[test]
    fn list_tooltips_filters_owner_and_reports_active_state() {
        let mut app = app();
        let before = app.project_state.interaction_tooltips.len();
        let door = run(
            &mut app,
            "create_tooltip",
            &json!({
                "name": "Door",
                "entity_id": 4,
                "action": "animation",
                "animation_id": "open",
                "max_distance": 2.5,
            }),
        )
        .unwrap();
        let _key = run(
            &mut app,
            "create_tooltip",
            &json!({"name": "Key", "entity_id": 5}),
        )
        .unwrap();
        app.project_state.entity_meta.insert(
            "4".into(),
            json!({"interactable": {"enabled": true, "tooltip_id": door["id"]}}),
        );

        let listed = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 4})).unwrap();
        let tooltips = listed["tooltips"].as_array().unwrap();
        assert_eq!(tooltips.len(), 1);
        let tooltip = &tooltips[0];
        assert_eq!(tooltip["id"], door["id"]);
        assert_eq!(tooltip["owner_entity_id"], 4);
        assert_eq!(tooltip["name"], "Door");
        assert_eq!(tooltip["action"], "animation");
        assert_eq!(tooltip["animation_id"], "open");
        assert_eq!(tooltip["max_distance"], "2.5");
        assert_eq!(tooltip["active"], true);

        let alias = run(
            &mut app,
            "list_tooltips",
            &json!({"entity_id": 4, "compact": true}),
        )
        .unwrap();
        assert_eq!(alias["tooltips"], listed["tooltips"]);
        let other = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 5})).unwrap();
        assert_eq!(other["tooltips"].as_array().unwrap().len(), 1);
        assert_eq!(other["tooltips"][0]["active"], false);

        app.project_state
            .entity_meta
            .get_mut("4")
            .expect("entity 4")["interactable"]["enabled"] = json!(false);
        let inactive = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 4})).unwrap();
        assert_eq!(inactive["tooltips"][0]["active"], false);

        let all = run(&mut app, "list_tooltips", &json!({})).unwrap();
        assert_eq!(all["tooltips"].as_array().unwrap().len(), before + 2);
    }

    #[test]
    fn actions_without_args_say_so() {
        let mut app = app();
        let err = run(&mut app, "list_screens", &json!({"compact": true})).unwrap_err();
        assert!(err.contains("list_screens takes no arguments"), "{err}");
        assert!(!err.contains("expected:"), "{err}");
    }

    #[test]
    fn blueprint_update_and_delete_unlink_entities() {
        let mut app = app();
        app.project_state.blueprints = vec![json!({"id":"bp_1","name":"a"})];
        app.project_state
            .entity_meta
            .insert("4".into(), json!({"blueprintId":"bp_1"}));
        run(
            &mut app,
            "update_blueprint",
            &json!({"id":"bp_1","name":"b"}),
        )
        .unwrap();
        assert_eq!(app.project_state.blueprints[0]["name"], "b");
        run(&mut app, "delete_blueprint", &json!({"id":"bp_1"})).unwrap();
        assert!(app.project_state.blueprints.is_empty());
        assert!(
            app.project_state.entity_meta["4"]
                .get("blueprintId")
                .is_none()
        );
    }

    #[test]
    fn generated_blueprints_are_listed_and_updated_through_mcp() {
        let mut app = app();
        app.worldgen.apply_engine_blueprints(&json!({
            "blueprints": [{
                "id": "worldgen:biome:forest:fir_tree_01:0",
                "name": "Fir Tree",
                "category": "environment",
                "colision": false,
                "physics_enabled": false,
                "physics_type": "static",
                "scale": [1.0, 1.0, 1.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "worldgen": true
            }]
        }));
        let listed = run(&mut app, "list_blueprints", &json!({})).unwrap();
        assert!(listed["blueprints"].as_array().unwrap().iter().any(|bp| {
            bp["id"] == "worldgen:biome:forest:fir_tree_01:0" && bp["generated"] == true
        }));
        run(
            &mut app,
            "update_blueprint",
            &json!({
                "id": "worldgen:biome:forest:fir_tree_01:0",
                "name": "Pine",
                "scale": [2.0, 2.0, 2.0],
                "physics_enabled": true
            }),
        )
        .unwrap();
        let commands = app.pending_engine.borrow();
        let command = commands.last().expect("command");
        assert_eq!(command["cmd"], json!("update_blueprint"));
        assert_eq!(
            command["blueprint_id"],
            json!("worldgen:biome:forest:fir_tree_01:0")
        );
        assert_eq!(command["name"], json!("Pine"));
        assert_eq!(command["scale"], json!([2.0, 2.0, 2.0]));
        assert_eq!(command["physics_enabled"], json!(true));
        drop(commands);
        let entry = app
            .worldgen
            .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
            .expect("entry");
        assert_eq!(entry["name"], json!("Pine"));
        assert_eq!(entry["physics_enabled"], json!(true));
        assert_eq!(entry["colision"], json!(true));
    }

    #[test]
    fn unknown_arguments_are_rejected() {
        let error = run(&mut app(), "create_screen", &json!({"scop":"menu"})).unwrap_err();
        assert!(error.contains("scop"));
    }
}
