use serde_json::{Value, json};

use crate::editor::app::SCRIPTS_CLEARED;
use crate::editor::project_state::ProjectState;

/// Normaliza las claves de retarget de una entidad 3D para que el manifiesto
/// sea siempre cargable: el schema del motor admite el par singular como
/// `null` (sin retarget) y las claves opcionales ausentes cuando están vacías.
/// Si el snapshot no traía el par singular se escribe `null` en vez de dejar
/// la clave ausente. En 2D no aplica (su esquema no lleva retarget).
pub(super) fn normalize_retarget_keys(entity: &mut Value, is_3d: bool) {
    if !is_3d {
        return;
    }
    let Some(obj) = entity.as_object_mut() else {
        return;
    };
    for key in ["retarget_source_model_id", "retarget_clip"] {
        let valid = obj
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty());
        if !valid {
            obj.insert(key.to_string(), Value::Null);
        }
    }
    let clips_valid = obj
        .get("retarget_clips")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    if !clips_valid {
        obj.remove("retarget_clips");
    }
    let wide_valid = obj
        .get("retarget_model_wide_source_model_id")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty());
    if !wide_valid {
        obj.remove("retarget_model_wide_source_model_id");
    }
}

pub(super) fn map_engine_entity(raw: &Value, state: &ProjectState, is_3d: bool) -> Value {
    let mut entity = normalize_engine_entity(raw);
    let Some(id) = entity.get("id").and_then(Value::as_u64) else {
        normalize_retarget_keys(&mut entity, is_3d);
        return entity;
    };
    let Some(meta) = state.entity_meta_for(id) else {
        normalize_retarget_keys(&mut entity, is_3d);
        return entity;
    };

    let engine_animations = entity
        .get("animations")
        .and_then(Value::as_array)
        .cloned()
        .filter(|list| !list.is_empty());
    let meta_animations = meta
        .get("animations")
        .and_then(Value::as_array)
        .cloned()
        .filter(|list| !list.is_empty());
    let animations = merge_animation_editor_meta(engine_animations, meta_animations);

    let Some(obj) = entity.as_object_mut() else {
        normalize_retarget_keys(&mut entity, is_3d);
        return entity;
    };
    if let Some(animations) = animations {
        obj.insert("animations".into(), Value::Array(animations));
    }
    if let Some(scripts) = meta
        .get("scripts")
        .and_then(Value::as_array)
        .filter(|list| !list.is_empty())
    {
        obj.insert("scripts".into(), Value::Array(scripts.clone()));
    } else if meta.get(SCRIPTS_CLEARED).and_then(Value::as_bool) == Some(true) {
        obj.remove("scripts");
    }
    // Los bindings los edita el editor nativo en `entity_meta`; cópielos al
    // entity del manifest para que se persistan sin depender del snapshot.
    if let Some(controls) = meta
        .get("controlBindings")
        .or_else(|| meta.get("controls"))
        .filter(|value| !value.is_null())
    {
        obj.insert("controls".into(), controls.clone());
    }
    if let Some(graph) = meta.get("visualGraph").filter(|value| !value.is_null()) {
        obj.insert("visualGraph".into(), graph.clone());
    }
    // Retarget: la PRESENCIA de la clave en el meta del editor es
    // autoritativa. Un `null` / lista vacía borra el valor que traiga el
    // snapshot del motor (semántica de limpieza explícita al quitar un
    // envío); si la clave no está en el meta se conserva la del snapshot.
    for key in ["retarget_source_model_id", "retarget_clip"] {
        if meta.get(key).is_some() {
            let value = meta
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| Value::String(value.to_string()))
                .unwrap_or(Value::Null);
            obj.insert(key.into(), value);
        }
    }
    if meta.get("retarget_clips").is_some() {
        if let Some(clips) = meta
            .get("retarget_clips")
            .and_then(Value::as_array)
            .filter(|list| !list.is_empty())
        {
            obj.insert("retarget_clips".into(), Value::Array(clips.clone()));
        } else {
            obj.remove("retarget_clips");
        }
    }
    if meta.get("retarget_model_wide_source_model_id").is_some() {
        if let Some(source) = meta
            .get("retarget_model_wide_source_model_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            obj.insert(
                "retarget_model_wide_source_model_id".into(),
                Value::String(source.to_string()),
            );
        } else {
            obj.remove("retarget_model_wide_source_model_id");
        }
    }
    if let Some(source) = meta
        .get("visualScriptRhai")
        .filter(|value| !value.is_null())
    {
        obj.insert("visualScriptRhai".into(), source.clone());
    }
    let blueprint_id = obj
        .get("blueprint_id")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| {
            meta.get("blueprintId")
                .filter(|value| !value.is_null())
                .cloned()
        });
    if let Some(blueprint_id) = blueprint_id {
        obj.insert("blueprint_id".into(), blueprint_id);
    }
    if let Some(overrides) = meta
        .get("blueprintOverrides")
        .filter(|value| value.as_object().is_some_and(|object| !object.is_empty()))
    {
        obj.insert("blueprintOverrides".into(), overrides.clone());
    }
    if meta.get("blueprintSource").and_then(Value::as_bool) == Some(true) {
        obj.insert("blueprintSource".into(), Value::Bool(true));
    }

    normalize_retarget_keys(&mut entity, is_3d);
    entity
}

fn merge_animation_editor_meta(
    engine_animations: Option<Vec<Value>>,
    meta_animations: Option<Vec<Value>>,
) -> Option<Vec<Value>> {
    let Some(meta_animations) = meta_animations else {
        return engine_animations;
    };
    let Some(mut engine_animations) = engine_animations else {
        return Some(meta_animations);
    };

    for anim in &mut engine_animations {
        let name = anim.get("name").and_then(Value::as_str);
        let Some(from_meta) = name.and_then(|name| {
            meta_animations
                .iter()
                .find(|meta| meta.get("name").and_then(Value::as_str) == Some(name))
        }) else {
            continue;
        };
        let Some(target) = anim.as_object_mut() else {
            continue;
        };
        for key in [
            "selection_mode",
            "grid_size",
            "cell_offset_x",
            "cell_offset_y",
            "root_motion",
        ] {
            if let Some(value) = from_meta.get(key) {
                target.insert(key.to_string(), value.clone());
            }
        }
    }

    Some(engine_animations)
}

/// Normaliza entidades 2D (`kind`, `path`, `control_bindings`, `physics_enabled`)
/// al contrato `Entity3D` del manifest.
fn normalize_engine_entity(raw: &Value) -> Value {
    let mut entity = raw.clone();
    let Some(obj) = entity.as_object_mut() else {
        return entity;
    };

    let model = obj
        .get("model")
        .and_then(Value::as_str)
        .or_else(|| obj.get("path").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let category = obj
        .get("category")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| kind_to_category(obj.get("kind").and_then(Value::as_str)))
        .unwrap_or_else(|| "object".to_string());
    let colision = obj
        .get("colision")
        .and_then(Value::as_bool)
        .or_else(|| obj.get("physics_enabled").and_then(Value::as_bool))
        .unwrap_or(false);

    let controls = obj
        .get("controls")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| {
            obj.get("control_bindings")
                .filter(|value| !value.is_null())
                .cloned()
        });

    obj.insert("model".into(), Value::String(model));
    obj.insert("category".into(), Value::String(category));
    obj.insert("colision".into(), Value::Bool(colision));
    match controls {
        Some(controls) => {
            obj.insert("controls".into(), controls);
        }
        None => {
            obj.remove("controls");
        }
    }

    if let Some(animations) = obj.get_mut("animations") {
        normalize_loop_flag(animations);
    }

    entity
}

fn normalize_loop_flag(animations: &mut Value) {
    let Some(list) = animations.as_array_mut() else {
        return;
    };
    for anim in list {
        let Some(obj) = anim.as_object_mut() else {
            continue;
        };
        let loop_value = obj.remove("loop_");
        if let Some(loop_value) = loop_value {
            obj.insert("loop".into(), loop_value);
        } else if !obj.contains_key("loop") {
            obj.insert("loop".into(), json!(false));
        }
    }
}

fn kind_to_category(kind: Option<&str>) -> Option<String> {
    let category = match kind? {
        "character" => "character",
        "scenario" => "environment",
        "projectile" => "projectile",
        "collider" | "execution_area" | "model" => "object",
        _ => return None,
    };
    Some(category.to_string())
}
