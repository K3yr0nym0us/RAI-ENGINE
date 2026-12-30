//! Herencia viva de blueprints.
//!
//! El blueprint guarda los parámetros compartidos (escala, rotación, física,
//! scripts, animaciones y controles). La entidad que se convirtió es el padre:
//! cuando cambia, se propaga a las instancias salvo los campos que cada
//! instancia haya sobrescrito. La posición nunca se hereda.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::editor::app::EditorApp;

const OVERRIDES: &str = "blueprintOverrides";
const SOURCE: &str = "blueprintSource";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Scale,
    Rotation,
    Physics,
    Scripts,
    Animations,
    Controls,
}

impl Field {
    fn key(self) -> &'static str {
        match self {
            Self::Scale => "scale",
            Self::Rotation => "rotation",
            Self::Physics => "physics",
            Self::Scripts => "scripts",
            Self::Animations => "animations",
            Self::Controls => "controls",
        }
    }
}

pub(crate) fn is_group_blueprint(blueprint: &Value) -> bool {
    blueprint.get("group").and_then(Value::as_bool) == Some(true)
        || blueprint
            .get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| !parts.is_empty())
}

/// Stores in a group blueprint the layout and parts the engine captured.
pub(crate) fn apply_group_capture(app: &mut EditorApp, blueprint_id: &str, capture: &Value) {
    let Some(blueprint) = find_blueprint(app, blueprint_id) else {
        return;
    };
    let source_ids: Vec<u64> = blueprint
        .get("sourceEntityIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let raw_parts = capture
        .get("parts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut parts = Vec::with_capacity(raw_parts.len());
    for (index, raw) in raw_parts.iter().enumerate() {
        let mut part = raw.clone();
        if !part.is_object() {
            continue;
        }
        if let Some(source_id) = source_ids.get(index).copied()
            && let Some(meta) = app.project_state.entity_meta_for(source_id).cloned()
        {
            if part.get("interactable").is_none_or(Value::is_null)
                && let Some(interactable) = meta.get("interactable").filter(|v| v.is_object())
            {
                part["interactable"] = interactable.clone();
            }
            if part.get("control_bindings").is_none_or(Value::is_null)
                && let Some(controls) = meta
                    .get("controlBindings")
                    .or_else(|| meta.get("controls"))
                    .filter(|v| !v.is_null())
            {
                part["control_bindings"] = controls.clone();
            }
        }
        let model_ref = part
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let has_model_id = part
            .get("model_id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.trim().is_empty());
        if !has_model_id && !model_ref.is_empty() && !model_ref.starts_with('[') {
            let resolved = app
                .assets
                .models
                .iter()
                .filter_map(|model| Some((model, model.model_id.as_deref()?)))
                .find(|(model, model_id)| *model_id == model_ref || model.path == model_ref)
                .map(|(_, model_id)| model_id.to_string());
            if let Some(model_id) = resolved {
                part["model_id"] = json!(model_id);
                part["model"] = json!(model_id);
            }
        } else if let Some(model_id) = part
            .get("model_id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            && !model_ref.starts_with('[')
        {
            part["model"] = json!(model_id);
        }
        parts.push(part);
    }
    let Some(blueprint) = find_blueprint_mut(app, blueprint_id) else {
        return;
    };
    if let Some(rotation) = array4(capture.get("rotation")) {
        blueprint["rotation"] = json!(rotation);
    }
    if let Some(scale) = array3(capture.get("scale")) {
        blueprint["scale"] = json!(scale);
    }
    blueprint["parts"] = Value::Array(parts);
}

/// Stores in a blueprint the geometry the engine captured from its source.
pub(crate) fn apply_geometry(app: &mut EditorApp, event: &Value) {
    let Some(id) = event.get("blueprint_id").and_then(Value::as_str) else {
        return;
    };
    let marker = if event.get("merged_mesh").is_some() {
        rai_engine_3d::engine3d::merge::MERGED_MARKER
    } else {
        "[Box]"
    };
    let Some(blueprint) = find_blueprint_mut(app, id) else {
        return;
    };
    blueprint["path"] = json!(marker);
    blueprint["model"] = json!(marker);
    for key in ["box_shape", "merged_mesh", "colision"] {
        if let Some(value) = event.get(key) {
            blueprint[key] = value.clone();
        }
    }
}

/// Registra una instancia recién creada desde construcción rápida y copia los
/// valores heredados del blueprint a su meta del editor.
pub(crate) fn ensure_instance_meta(app: &mut EditorApp, id: u64, blueprint_id: &str) {
    let Some(blueprint) = find_blueprint(app, blueprint_id).cloned() else {
        return;
    };
    if is_group_blueprint(&blueprint) {
        let part_index = app
            .project_state
            .entity_meta_for(id)
            .and_then(|meta| meta.get("blueprintPart"))
            .and_then(Value::as_u64)
            .map(|index| index as usize);
        if let Some(index) = part_index {
            ensure_instance_meta_part(app, id, blueprint_id, index);
        } else {
            ensure_group_link(app, id, blueprint_id, None);
        }
        return;
    }
    let key = id.to_string();
    let entry = app
        .project_state
        .entity_meta
        .entry(key)
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry["blueprintId"] = json!(blueprint_id);
    if !entry.get(OVERRIDES).is_some_and(Value::is_object) {
        entry[OVERRIDES] = json!({});
    }

    let model = blueprint_model(&blueprint);
    let category = blueprint_category(&blueprint);
    let kind = match category.as_deref() {
        Some("character" | "player") => "character",
        Some("environment" | "scenario" | "ground") => "scenario",
        _ => blueprint
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("model"),
    };
    fill_missing(&mut entry["kind"], json!(kind));
    fill_missing(&mut entry["path"], json!(model));
    // "[Box]" and "[Merged]" are markers, not a visual model.
    if !model.starts_with('[') {
        fill_missing(&mut entry["visualModelPath"], json!(model));
    }
    if let Some(category) = category {
        fill_missing(&mut entry["entity3dCategory"], json!(category));
    }
    fill_missing(
        &mut entry["physicsEnabled"],
        blueprint
            .get("physics_enabled")
            .cloned()
            .unwrap_or(Value::Bool(false)),
    );
    fill_missing(
        &mut entry["physicsType"],
        blueprint
            .get("physics_type")
            .cloned()
            .unwrap_or(json!("static")),
    );
    fill_missing(
        &mut entry["scripts"],
        blueprint
            .get("scripts")
            .cloned()
            .unwrap_or_else(|| json!([])),
    );
    fill_missing(
        &mut entry["animations"],
        blueprint
            .get("animations")
            .cloned()
            .unwrap_or_else(|| json!([])),
    );
    if let Some(controls) = blueprint.get("control_bindings") {
        fill_missing(&mut entry["controlBindings"], controls.clone());
    }
    copy_retarget_keys_if_missing(&blueprint, entry);
}

fn ensure_group_link(
    app: &mut EditorApp,
    id: u64,
    blueprint_id: &str,
    part_index: Option<usize>,
) {
    let entry = app
        .project_state
        .entity_meta
        .entry(id.to_string())
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry["blueprintId"] = json!(blueprint_id);
    if let Some(index) = part_index {
        entry["blueprintPart"] = json!(index);
    }
    if !entry.get(OVERRIDES).is_some_and(Value::is_object) {
        entry[OVERRIDES] = json!({});
    }
}

/// Registers an instance meta for the matching part of a group blueprint.
pub(crate) fn ensure_instance_meta_part(
    app: &mut EditorApp,
    id: u64,
    blueprint_id: &str,
    part_index: usize,
) {
    let Some(blueprint) = find_blueprint(app, blueprint_id).cloned() else {
        return;
    };
    if !is_group_blueprint(&blueprint) {
        ensure_instance_meta(app, id, blueprint_id);
        return;
    }
    let Some(part) = blueprint
        .get("parts")
        .and_then(Value::as_array)
        .and_then(|parts| parts.get(part_index))
        .cloned()
    else {
        ensure_group_link(app, id, blueprint_id, Some(part_index));
        return;
    };
    ensure_group_link(app, id, blueprint_id, Some(part_index));
    let entry = app
        .project_state
        .entity_meta
        .entry(id.to_string())
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    let model = part
        .get("model_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            part.get("model")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_default()
        .to_string();
    let category = part
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("object");
    let kind = match category {
        "character" | "player" => "character",
        "environment" | "scenario" | "ground" => "scenario",
        _ => part
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("model"),
    };
    fill_missing(&mut entry["kind"], json!(kind));
    fill_missing(&mut entry["path"], json!(model));
    if !model.starts_with('[') && !model.is_empty() {
        fill_missing(&mut entry["visualModelPath"], json!(model));
    }
    fill_missing(&mut entry["entity3dCategory"], json!(category));
    fill_missing(
        &mut entry["physicsEnabled"],
        part.get("physics_enabled")
            .cloned()
            .unwrap_or_else(|| json!(false)),
    );
    fill_missing(
        &mut entry["physicsType"],
        part.get("physics_type")
            .cloned()
            .unwrap_or_else(|| json!("static")),
    );
    fill_missing(
        &mut entry["scripts"],
        part.get("scripts")
            .cloned()
            .unwrap_or_else(|| json!([])),
    );
    fill_missing(
        &mut entry["animations"],
        part.get("animations")
            .cloned()
            .unwrap_or_else(|| json!([])),
    );
    if let Some(controls) = part
        .get("control_bindings")
        .filter(|value| !value.is_null())
    {
        fill_missing(&mut entry["controlBindings"], controls.clone());
    }
    if let Some(interactable) = part.get("interactable").filter(|value| value.is_object()) {
        fill_missing(&mut entry["interactable"], interactable.clone());
    }
    if let Some(retarget) = part.get("retarget_clips").filter(|value| {
        value
            .as_array()
            .is_some_and(|list| !list.is_empty())
    }) {
        let key = crate::editor::retarget::RETARGET_CLIPS_KEY;
        if !entry.get(key).is_some_and(|value| !value.is_null()) {
            entry[key] = retarget.clone();
        }
    }
}

/// Registers editor metadata for every entity of a placed blueprint instance.
pub(crate) fn register_blueprint_instance_meta(
    app: &mut EditorApp,
    blueprint: &Value,
    ids: &[u64],
) {
    let Some(blueprint_id) = value_id(blueprint.get("id")) else {
        return;
    };
    if is_group_blueprint(blueprint) {
        for (index, &id) in ids.iter().enumerate() {
            ensure_instance_meta_part(app, id, &blueprint_id, index);
        }
    } else {
        for &id in ids {
            ensure_instance_meta(app, id, &blueprint_id);
        }
    }
}

/// Copies retarget keys from a blueprint into an instance meta when the
/// instance does not already have them (new quick-build instance).
fn copy_retarget_keys_if_missing(blueprint: &Value, entry: &mut Value) {
    let Some(blueprint_obj) = blueprint.as_object() else {
        return;
    };
    let Some(entry_obj) = entry.as_object_mut() else {
        return;
    };
    let key = crate::editor::retarget::RETARGET_CLIPS_KEY;
    if !entry_obj.contains_key(key)
        && let Some(value) = blueprint_obj.get(key)
    {
        entry_obj.insert(key.to_string(), value.clone());
    }
}

fn fill_missing(target: &mut Value, value: Value) {
    if target.is_null() || target.as_str().is_some_and(str::is_empty) {
        *target = value;
    }
}

/// Evalúa un evento `entity_selected`: los cambios de transformación del padre
/// actualizan el blueprint; los de una instancia quedan como override. Mover la
/// entidad nunca se hereda.
pub(crate) fn on_entity_selected(app: &mut EditorApp) {
    let Some(selected) = app.selected_entity.clone() else {
        return;
    };
    if let Some(blueprint_id) = selected.blueprint_id.as_deref() {
        ensure_instance_meta(app, selected.id, blueprint_id);
    }
    let Some(blueprint_id) = linked_blueprint(app, selected.id) else {
        return;
    };
    let Some(blueprint) = find_blueprint(app, &blueprint_id).cloned() else {
        return;
    };
    if is_group_blueprint(&blueprint) {
        return;
    }
    let scale_ref = array3(blueprint.get("scale"));
    let rotation_ref = array4(blueprint.get("rotation"));
    let mut fields = Vec::new();
    if scale_ref.is_some_and(|scale| !scale_eq(scale, selected.scale)) {
        fields.push(Field::Scale);
    }
    if rotation_ref.is_some_and(|rotation| !quat_eq(rotation, selected.rotation)) {
        fields.push(Field::Rotation);
    }
    if fields.is_empty() {
        return;
    }
    if is_source(app, selected.id) {
        update_blueprint_transform(app, &blueprint_id, selected.scale, selected.rotation);
        let extra = propagation(app, &blueprint_id, &fields);
        app.blueprint_sync_commands.extend(extra);
    } else {
        for field in fields {
            mark_override(app, selected.id, field);
        }
    }
}

/// Revisa los comandos que la UI va a enviar al motor antes de despacharlos.
pub(crate) fn process_commands(app: &mut EditorApp, commands: &mut Vec<Value>) {
    let mut touched: BTreeMap<u64, Vec<Field>> = BTreeMap::new();
    for command in commands.iter() {
        let Some(cmd) = command.get("cmd").and_then(Value::as_str) else {
            continue;
        };
        let Some(id) = command.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let fields = match cmd {
            "set_transform" => transform_fields(command),
            "set_physics" => vec![Field::Physics],
            "load_script" | "unload_script" => vec![Field::Scripts],
            "set_default_animation"
            | "set_animation_root_motion"
            | "set_animation"
            | "remove_animation" => vec![Field::Animations],
            "set_control_bindings" => vec![Field::Controls],
            _ => Vec::new(),
        };
        for field in fields {
            let list = touched.entry(id).or_default();
            if !list.contains(&field) {
                list.push(field);
            }
        }
    }

    let mut extra = Vec::new();
    // A change of shape, color or texture of the source updates its blueprint.
    for command in commands.iter() {
        if command.get("cmd").and_then(Value::as_str) == Some("set_box_shape")
            && let Some(id) = command.get("id").and_then(Value::as_u64)
            && is_source(app, id)
            && let Some(blueprint_id) = linked_blueprint(app, id)
            && !find_blueprint(app, &blueprint_id).is_some_and(is_group_blueprint)
        {
            extra.push(json!({
                "cmd": "capture_blueprint_geometry",
                "id": id,
                "blueprint_id": blueprint_id,
            }));
        }
    }
    for (id, fields) in touched {
        let Some(blueprint_id) = linked_blueprint(app, id) else {
            continue;
        };
        if find_blueprint(app, &blueprint_id).is_some_and(is_group_blueprint) {
            continue;
        }
        if is_source(app, id) {
            update_blueprint_from_commands(app, &blueprint_id, id, &fields, commands);
            extra.extend(propagation(app, &blueprint_id, &fields));
        } else {
            for field in fields {
                mark_override(app, id, field);
            }
        }
    }
    commands.extend(extra);
}

fn transform_fields(command: &Value) -> Vec<Field> {
    let mut fields = Vec::new();
    if command.get("scale").is_some() || command.get("scale_axis").is_some() {
        fields.push(Field::Scale);
    }
    if command.get("rotation").is_some()
        || command.get("rotation_euler_degrees").is_some()
        || command.get("rotation_euler_delta").is_some()
        || command.get("body_rotation_only").and_then(Value::as_bool) == Some(true)
    {
        fields.push(Field::Rotation);
    }
    fields
}

fn update_blueprint_transform(
    app: &mut EditorApp,
    blueprint_id: &str,
    scale: [f32; 3],
    rotation: [f32; 4],
) {
    let Some(blueprint) = find_blueprint_mut(app, blueprint_id) else {
        return;
    };
    blueprint["scale"] = json!(scale);
    blueprint["rotation"] = json!(rotation);
}

fn update_blueprint_from_commands(
    app: &mut EditorApp,
    blueprint_id: &str,
    id: u64,
    fields: &[Field],
    commands: &[Value],
) {
    let scale = current_scale(app, id, commands);
    let rotation = current_rotation(app, id, commands);
    let physics = current_physics(commands, id);
    let scripts = app
        .project_state
        .entity_meta_for(id)
        .and_then(|meta| meta.get("scripts"))
        .cloned();
    let animations = app
        .project_state
        .entity_meta_for(id)
        .and_then(|meta| meta.get("animations"))
        .cloned();
    let controls = app
        .project_state
        .entity_meta_for(id)
        .and_then(|meta| meta.get("controlBindings"))
        .cloned();
    let Some(blueprint) = find_blueprint_mut(app, blueprint_id) else {
        return;
    };
    for field in fields {
        match field {
            Field::Scale => {
                if let Some(scale) = scale {
                    blueprint["scale"] = json!(scale);
                }
            }
            Field::Rotation => {
                if let Some(rotation) = rotation {
                    blueprint["rotation"] = json!(rotation);
                }
            }
            Field::Physics => {
                if let Some((enabled, body_type)) = &physics {
                    blueprint["physics_enabled"] = json!(enabled);
                    blueprint["physics_type"] = json!(body_type);
                }
            }
            Field::Scripts => {
                if let Some(scripts) = &scripts {
                    blueprint["scripts"] = scripts.clone();
                }
            }
            Field::Animations => {
                if let Some(animations) = &animations {
                    blueprint["animations"] = animations.clone();
                }
            }
            Field::Controls => {
                if let Some(controls) = &controls {
                    blueprint["control_bindings"] = controls.clone();
                }
            }
        }
    }
}

fn current_scale(app: &EditorApp, id: u64, commands: &[Value]) -> Option<[f32; 3]> {
    if let Some(entity) = app
        .entity_properties
        .entity()
        .filter(|entity| entity.id == id)
    {
        let drafts: Option<Vec<f32>> = app
            .entity_properties
            .scl_draft
            .iter()
            .map(|draft| draft.trim().parse::<f32>().ok())
            .collect();
        if let Some(drafts) = drafts.and_then(|values| <[f32; 3]>::try_from(values).ok()) {
            return Some(drafts);
        }
        return Some(entity.scale);
    }
    commands
        .iter()
        .rev()
        .filter(|command| command.get("id").and_then(Value::as_u64) == Some(id))
        .find_map(|command| array3(command.get("scale")))
        .or_else(|| {
            app.selected_entity
                .as_ref()
                .filter(|entity| entity.id == id)
                .map(|entity| entity.scale)
        })
}

fn current_rotation(app: &EditorApp, id: u64, commands: &[Value]) -> Option<[f32; 4]> {
    let from_command = commands
        .iter()
        .rev()
        .filter(|command| command.get("id").and_then(Value::as_u64) == Some(id))
        .find_map(|command| array4(command.get("rotation")));
    if let Some(entity) = app
        .entity_properties
        .entity()
        .filter(|entity| entity.id == id)
    {
        if app.entity_properties.is_3d {
            let degrees: Option<Vec<f32>> = app
                .entity_properties
                .rot_draft
                .iter()
                .take(3)
                .map(|draft| draft.trim().parse::<f32>().ok())
                .collect();
            if let Some([pitch, yaw, roll]) =
                degrees.and_then(|values| <[f32; 3]>::try_from(values).ok())
            {
                let quat = glam::Quat::from_euler(
                    glam::EulerRot::YXZ,
                    yaw.to_radians(),
                    pitch.to_radians(),
                    roll.to_radians(),
                );
                return Some([quat.x, quat.y, quat.z, quat.w]);
            }
        }
        return from_command.or(Some(entity.rotation));
    }
    from_command.or_else(|| {
        app.selected_entity
            .as_ref()
            .filter(|entity| entity.id == id)
            .map(|entity| entity.rotation)
    })
}

fn current_physics(commands: &[Value], id: u64) -> Option<(bool, String)> {
    commands
        .iter()
        .rev()
        .filter(|command| command.get("id").and_then(Value::as_u64) == Some(id))
        .find_map(|command| {
            if command.get("cmd").and_then(Value::as_str) != Some("set_physics") {
                return None;
            }
            Some((
                command
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                command
                    .get("body_type")
                    .and_then(Value::as_str)
                    .unwrap_or("static")
                    .to_string(),
            ))
        })
}

/// Comandos que sincronizan las instancias de un blueprint con sus parámetros
/// heredados, respetando los overrides de cada entidad.
fn propagation(app: &mut EditorApp, blueprint_id: &str, fields: &[Field]) -> Vec<Value> {
    let Some(blueprint) = find_blueprint(app, blueprint_id).cloned() else {
        return Vec::new();
    };
    let source = source_entity_id(&blueprint);
    let instances: Vec<(u64, Value)> = app
        .project_state
        .entity_meta
        .iter()
        .filter_map(|(key, meta)| {
            if value_id(meta.get("blueprintId")).as_deref() != Some(blueprint_id) {
                return None;
            }
            let id = key.parse::<u64>().ok()?;
            if Some(id) == source {
                return None;
            }
            Some((
                id,
                meta.get(OVERRIDES).cloned().unwrap_or_else(|| json!({})),
            ))
        })
        .collect();
    let mut commands = Vec::new();
    for (id, overrides) in instances {
        for field in fields {
            if overrides
                .get(field.key())
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            match field {
                Field::Scale => {
                    if let Some(scale) = array3(blueprint.get("scale")) {
                        commands.push(json!({ "cmd": "set_transform", "id": id, "scale": scale }));
                    }
                }
                Field::Rotation => {
                    if let Some(rotation) = array4(blueprint.get("rotation")) {
                        commands.push(
                            json!({ "cmd": "set_transform", "id": id, "rotation": rotation }),
                        );
                    }
                }
                Field::Physics => {
                    let enabled = blueprint
                        .get("physics_enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let body_type = blueprint
                        .get("physics_type")
                        .and_then(Value::as_str)
                        .unwrap_or("static");
                    commands.push(json!({
                        "cmd": "set_physics", "id": id,
                        "enabled": enabled, "body_type": body_type
                    }));
                    set_meta_field(app, id, "physicsEnabled", json!(enabled));
                    set_meta_field(app, id, "physicsType", json!(body_type));
                }
                Field::Scripts => {
                    commands.push(json!({ "cmd": "unload_script", "id": id }));
                    let scripts = blueprint
                        .get("scripts")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    for script in &scripts {
                        let script_id = script.get("id").and_then(Value::as_str).unwrap_or("");
                        let name = script.get("name").and_then(Value::as_str).unwrap_or("");
                        let source = script.get("source").and_then(Value::as_str).unwrap_or("");
                        if !script_id.is_empty() {
                            commands.push(json!({
                                "cmd": "load_script", "id": id,
                                "script_id": script_id, "name": name, "source": source
                            }));
                        }
                    }
                    set_meta_field(app, id, "scripts", json!(scripts));
                }
                Field::Animations => {
                    let animations = blueprint
                        .get("animations")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if app.cli.context.is_3d() {
                        if let Some(default) = animations
                            .iter()
                            .find(|animation| {
                                animation.get("is_default") == Some(&Value::Bool(true))
                            })
                            .and_then(|animation| animation.get("id"))
                            .and_then(Value::as_str)
                        {
                            commands.push(json!({
                                "cmd": "set_default_animation",
                                "id": id,
                                "animation_id": default
                            }));
                        }
                        for animation in &animations {
                            let Some(animation_id) = animation.get("id").and_then(Value::as_str)
                            else {
                                continue;
                            };
                            let enabled = animation.get("root_motion") == Some(&Value::Bool(true));
                            commands.push(json!({
                                "cmd": "set_animation_root_motion",
                                "id": id, "animation_id": animation_id, "enabled": enabled
                            }));
                        }
                    }
                    set_meta_field(app, id, "animations", json!(animations));
                }
                Field::Controls => {
                    if let Some(controls) = blueprint.get("control_bindings") {
                        commands.push(json!({
                            "cmd": "set_control_bindings", "id": id, "bindings": controls
                        }));
                        set_meta_field(app, id, "controlBindings", controls.clone());
                    }
                }
            }
        }
    }
    commands
}

/// Replaces the scripts of a blueprint and hands them to its source and to the
/// instances that do not override them.
pub(crate) fn set_blueprint_scripts(app: &mut EditorApp, blueprint_id: &str, scripts: Vec<Value>) {
    if find_blueprint(app, blueprint_id).is_none() {
        if app.worldgen.find_engine_blueprint(blueprint_id).is_none() {
            return;
        }
        let patch = json!({ "scripts": scripts });
        let mut command = json!({ "cmd": "update_blueprint", "blueprint_id": blueprint_id });
        if let (Some(target), Some(fields)) =
            (command.as_object_mut(), patch.as_object())
        {
            target.extend(fields.clone());
        }
        app.send_engine(command);
        app.worldgen.update_engine_blueprint_local(blueprint_id, &patch);
        return;
    }
    let Some(blueprint) = find_blueprint_mut(app, blueprint_id) else {
        return;
    };
    blueprint["scripts"] = json!(scripts);
    if is_group_blueprint(blueprint) {
        // Group parts keep their own scripts; the group-level list is only a
        // shared fallback and is not propagated over every part.
        return;
    }
    let source = source_entity_id(blueprint)
        .filter(|id| linked_blueprint(app, *id).as_deref() == Some(blueprint_id));
    let mut commands = propagation(app, blueprint_id, &[Field::Scripts]);
    if let Some(id) = source {
        set_meta_field(app, id, "scripts", json!(scripts));
        commands.push(json!({ "cmd": "unload_script", "id": id }));
        for script in &scripts {
            commands.push(json!({
                "cmd": "load_script", "id": id,
                "script_id": script["id"], "name": script["name"], "source": script["source"]
            }));
        }
    }
    // Sent apart from the UI queue, where they would count as overrides.
    app.blueprint_sync_commands.extend(commands);
}

fn set_meta_field(app: &mut EditorApp, id: u64, key: &str, value: Value) {
    if let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string()) {
        if !meta.is_object() {
            *meta = json!({});
        }
        meta[key] = value;
    }
}

fn mark_override(app: &mut EditorApp, id: u64, field: Field) {
    let Some(meta) = app.project_state.entity_meta.get_mut(&id.to_string()) else {
        return;
    };
    if !meta.is_object() {
        *meta = json!({});
    }
    if !meta.get(OVERRIDES).is_some_and(Value::is_object) {
        meta[OVERRIDES] = json!({});
    }
    meta[OVERRIDES][field.key()] = json!(true);
}

fn is_source(app: &EditorApp, id: u64) -> bool {
    app.project_state
        .entity_meta_for(id)
        .and_then(|meta| meta.get(SOURCE))
        .and_then(Value::as_bool)
        == Some(true)
        || linked_blueprint(app, id)
            .and_then(|blueprint_id| find_blueprint(app, &blueprint_id).cloned())
            .is_some_and(|blueprint| source_entity_id(&blueprint) == Some(id))
}

fn linked_blueprint(app: &EditorApp, id: u64) -> Option<String> {
    app.project_state
        .entity_meta_for(id)
        .and_then(|meta| value_id(meta.get("blueprintId")))
}

fn find_blueprint<'a>(app: &'a EditorApp, blueprint_id: &str) -> Option<&'a Value> {
    app.project_state
        .blueprints
        .iter()
        .find(|blueprint| value_id(blueprint.get("id")).as_deref() == Some(blueprint_id))
}

fn find_blueprint_mut<'a>(app: &'a mut EditorApp, blueprint_id: &str) -> Option<&'a mut Value> {
    app.project_state
        .blueprints
        .iter_mut()
        .find(|blueprint| value_id(blueprint.get("id")).as_deref() == Some(blueprint_id))
}

fn source_entity_id(blueprint: &Value) -> Option<u64> {
    blueprint
        .get("sourceEntityId")
        .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
}

/// `model_id` of an imported model; a marker or 2D image path otherwise.
fn blueprint_model(blueprint: &Value) -> String {
    blueprint
        .get("model_id")
        .or_else(|| blueprint.get("model"))
        .or_else(|| blueprint.get("path"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn blueprint_category(blueprint: &Value) -> Option<String> {
    blueprint
        .get("entity_category")
        .or_else(|| blueprint.get("category"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub(crate) fn value_id(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn array3(value: Option<&Value>) -> Option<[f32; 3]> {
    let values: Vec<f32> = value?
        .as_array()?
        .iter()
        .filter_map(|value| value.as_f64().map(|value| value as f32))
        .collect();
    <[f32; 3]>::try_from(values).ok()
}

fn array4(value: Option<&Value>) -> Option<[f32; 4]> {
    let values: Vec<f32> = value?
        .as_array()?
        .iter()
        .filter_map(|value| value.as_f64().map(|value| value as f32))
        .collect();
    <[f32; 4]>::try_from(values).ok()
}

fn scale_eq(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
}

fn quat_eq(a: [f32; 4], b: [f32; 4]) -> bool {
    let dot: f32 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    dot.abs() > 0.9999
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    fn app_with_blueprint() -> EditorApp {
        let mut app = EditorApp::new(Cli::default());
        app.project_state.blueprints = vec![json!({
            "id": "bp_tree",
            "name": "Tree",
            "sourceEntityId": 1,
            "scale": [1.0, 1.0, 1.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "physics_enabled": true,
            "physics_type": "static",
            "scripts": []
        })];
        app.project_state.entity_meta.insert(
            "1".to_string(),
            json!({ "blueprintId": "bp_tree", "blueprintSource": true, "scripts": [] }),
        );
        app.project_state.entity_meta.insert(
            "2".to_string(),
            json!({ "blueprintId": "bp_tree", "blueprintOverrides": {} }),
        );
        app.project_state.entity_meta.insert(
            "3".to_string(),
            json!({ "blueprintId": "bp_tree", "blueprintOverrides": { "scale": true } }),
        );
        app
    }

    fn command_ids(commands: &[Value], cmd: &str) -> Vec<u64> {
        commands
            .iter()
            .filter(|command| command.get("cmd").and_then(Value::as_str) == Some(cmd))
            .filter_map(|command| command.get("id").and_then(Value::as_u64))
            .collect()
    }

    #[test]
    fn parent_scale_propagates_only_to_instances_without_override() {
        let mut app = app_with_blueprint();
        let mut commands = vec![json!({
            "cmd": "set_transform", "id": 1, "scale": [2.0, 3.0, 4.0]
        })];

        process_commands(&mut app, &mut commands);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["scale"], json!([2.0, 3.0, 4.0]));
        let propagated = command_ids(&commands, "set_transform");
        assert!(propagated.contains(&2));
        assert!(!propagated.contains(&3));
    }

    #[test]
    fn child_scale_marks_an_override_and_does_not_touch_the_blueprint() {
        let mut app = app_with_blueprint();
        let mut commands = vec![json!({
            "cmd": "set_transform", "id": 2, "scale": [9.0, 9.0, 9.0]
        })];

        process_commands(&mut app, &mut commands);

        assert_eq!(
            app.project_state.blueprints[0]["scale"],
            json!([1.0, 1.0, 1.0])
        );
        assert_eq!(commands.len(), 1);
        let overrides = &app.project_state.entity_meta["2"][OVERRIDES];
        assert_eq!(overrides["scale"], json!(true));
    }

    #[test]
    fn moving_an_instance_never_creates_an_override() {
        let mut app = app_with_blueprint();
        let mut commands = vec![json!({
            "cmd": "set_transform", "id": 2,
            "position_axis": { "axis": 0, "value": 12.0 }
        })];

        process_commands(&mut app, &mut commands);

        let overrides = &app.project_state.entity_meta["2"][OVERRIDES];
        assert!(overrides.get("scale").is_none());
        assert!(overrides.get("rotation").is_none());
    }

    #[test]
    fn parent_physics_and_scripts_propagate_to_instances() {
        let mut app = app_with_blueprint();
        app.project_state.entity_meta.get_mut("1").unwrap()["scripts"] =
            json!([{ "id": "scr_tree", "name": "tree.rhai", "source": "print(1);" }]);
        let mut commands = vec![
            json!({ "cmd": "set_physics", "id": 1, "enabled": false, "body_type": "dynamic" }),
            json!({
                "cmd": "load_script", "id": 1, "script_id": "scr_tree",
                "name": "tree.rhai", "source": "print(1);"
            }),
        ];

        process_commands(&mut app, &mut commands);

        let blueprint = &app.project_state.blueprints[0];
        assert_eq!(blueprint["physics_enabled"], json!(false));
        assert_eq!(blueprint["physics_type"], json!("dynamic"));
        assert_eq!(
            blueprint["scripts"],
            json!([{ "id": "scr_tree", "name": "tree.rhai", "source": "print(1);" }])
        );
        assert!(command_ids(&commands, "set_physics").contains(&2));
        assert!(command_ids(&commands, "unload_script").contains(&2));
        assert!(command_ids(&commands, "load_script").contains(&2));
    }

    #[test]
    fn instance_meta_registers_inherited_values() {
        let mut app = app_with_blueprint();
        app.project_state.blueprints[0]["scripts"] =
            json!([{ "id": "scr_tree", "name": "tree.rhai", "source": "print(1);" }]);

        ensure_instance_meta(&mut app, 4, "bp_tree");

        let meta = app.project_state.entity_meta_for(4).expect("meta");
        assert_eq!(meta["blueprintId"], json!("bp_tree"));
        assert_eq!(
            meta["scripts"],
            json!([{ "id": "scr_tree", "name": "tree.rhai", "source": "print(1);" }])
        );
        assert_eq!(meta[OVERRIDES], json!({}));
    }

    fn selected(id: u64, scale: [f32; 3]) -> crate::editor::app::SelectedEntity {
        crate::editor::app::SelectedEntity {
            box_shape: None,
            npc_ai: None,
            is_npc: false,
            ground_blend: None,
            id,
            name: "Entity".to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale,
            physics_enabled: true,
            physics_type: "static".to_string(),
            entity_category: None,
            entity_kind: None,
            model_path: None,
            blueprint_id: None,
            tooltip_id: None,
            interactable_enabled: false,
        }
    }

    #[test]
    fn instance_meta_copies_retarget_keys_from_blueprint() {
        let mut app = app_with_blueprint();
        app.project_state.blueprints[0]["retarget_clips"] =
            json!([{ "clip": "wave", "source_model_id": "model_source" }]);

        ensure_instance_meta(&mut app, 9, "bp_tree");

        let meta = app.project_state.entity_meta_for(9).expect("meta nueva");
        assert_eq!(meta["retarget_clips"][0]["clip"], json!("wave"));
    }

    #[test]
    fn scaling_the_source_from_the_gizmo_updates_the_blueprint_and_instances() {
        let mut app = app_with_blueprint();
        app.selected_entity = Some(selected(1, [2.0, 2.0, 2.0]));

        on_entity_selected(&mut app);

        assert_eq!(
            app.project_state.blueprints[0]["scale"],
            json!([2.0, 2.0, 2.0])
        );
        let synced = command_ids(&app.blueprint_sync_commands, "set_transform");
        assert!(synced.contains(&2));
        assert!(!synced.contains(&3));
    }

    #[test]
    fn scaling_an_instance_from_the_gizmo_marks_only_that_override() {
        let mut app = app_with_blueprint();
        app.selected_entity = Some(selected(2, [9.0, 9.0, 9.0]));

        on_entity_selected(&mut app);

        assert_eq!(
            app.project_state.blueprints[0]["scale"],
            json!([1.0, 1.0, 1.0])
        );
        assert!(app.blueprint_sync_commands.is_empty());
        assert_eq!(
            app.project_state.entity_meta["2"][OVERRIDES]["scale"],
            json!(true)
        );
    }
}
