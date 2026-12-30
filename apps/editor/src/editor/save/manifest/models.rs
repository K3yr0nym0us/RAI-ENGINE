use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::editor::project_state::ProjectState;

use super::build::scene_id;

const ENTITY_MARKERS: [&str; 8] = [
    "[EditorBox]",
    "[Ground]",
    "[Player]",
    "[EditorCamera]",
    "[Sun]",
    "[Ball]",
    "[Colisionador]",
    "[ExecutionArea]",
];

const RAIASSET_IMPORTER_VERSION: u16 = rai_engine_core::assets::RAI_IMPORTER_VERSION;

pub(super) fn merge_library_assets(
    from_editor: &[Value],
    from_engine: Option<&Value>,
) -> Vec<Value> {
    let mut entries: Vec<(String, Value)> = Vec::new();
    for item in from_editor {
        let key = item
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        upsert(&mut entries, key, item.clone());
    }
    if let Some(from_engine) = from_engine.and_then(Value::as_array) {
        // New imports are appended by path: the engine lists come from hash maps.
        let mut from_engine: Vec<&Value> = from_engine.iter().collect();
        from_engine.sort_by_key(|item| item.get("path").and_then(Value::as_str));
        for item in from_engine {
            let key = item
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            upsert(&mut entries, key, item.clone());
        }
    }
    entries.into_iter().map(|(_, value)| value).collect()
}

pub(super) fn merged_models(from_editor: &[Value], engine_scene: &Value) -> Vec<Value> {
    let mut entries: Vec<(String, Value)> = Vec::new();
    for item in from_editor {
        let key = item
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        upsert(&mut entries, key, item.clone());
    }
    if let Some(from_engine) = engine_scene.get("models").and_then(Value::as_array) {
        for item in from_engine {
            let path = item
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let previous = entries
                .iter()
                .find(|(key, _)| key == &path)
                .map(|(_, value)| value);
            let mut merged = Map::new();
            merged.insert(
                "name".into(),
                item.get("name").cloned().unwrap_or(json!(path)),
            );
            merged.insert("path".into(), json!(path));
            copy_first(&mut merged, "category", previous, item);
            copy_first(&mut merged, "model_id", previous, item);
            copy_first(&mut merged, "asset", previous, item);
            copy_first(&mut merged, "global", previous, item);
            if let Some(state) = previous.and_then(|prev| prev.get("state")) {
                merged.insert("state".into(), state.clone());
            }
            upsert(&mut entries, path, Value::Object(merged));
        }
    }
    entries.into_iter().map(|(_, value)| value).collect()
}

fn copy_first(target: &mut Map<String, Value>, key: &str, previous: Option<&Value>, item: &Value) {
    let value = previous
        .and_then(|prev| prev.get(key))
        .filter(|value| !value.is_null())
        .or_else(|| item.get(key).filter(|value| !value.is_null()));
    if let Some(value) = value {
        target.insert(key.to_string(), value.clone());
    }
}

fn imported_model_asset_path(model_id: &str, asset: Option<&str>) -> String {
    asset
        .map(str::to_string)
        .unwrap_or_else(|| format!("imported/models/{model_id}.raiasset"))
}

/// Ruta relativa de un recurso por escena dentro del proyecto.
fn scene_model_asset_path(scene_id: u64, model_id: &str) -> String {
    format!("scene-{scene_id}/assets/{model_id}.raiasset")
}

/// Uso de cada `model_id` por escena: `entities[].model_id` + `player.model_id`.
fn collect_scene_model_usage(scenes: &[Value]) -> HashMap<String, Vec<u64>> {
    let mut usage: HashMap<String, Vec<u64>> = HashMap::new();
    for scene in scenes {
        let Some(scene_id) = scene_id(scene) else {
            continue;
        };
        let mut push = |model_id: Option<&str>| {
            if let Some(id) = model_id.map(str::trim).filter(|id| !id.is_empty()) {
                let list = usage.entry(id.to_string()).or_default();
                if !list.contains(&scene_id) {
                    list.push(scene_id);
                }
            }
        };
        if let Some(entities) = scene.get("entities").and_then(Value::as_array) {
            for entity in entities {
                push(entity.get("model_id").and_then(Value::as_str));
            }
        }
        push(
            scene
                .get("player")
                .and_then(|player| player.get("model_id"))
                .and_then(Value::as_str),
        );
    }
    usage
}

/// Las blueprints son plantillas globales: si usan un modelo, vive en la
/// biblioteca global aunque solo lo referencie una escena.
fn value_uses_model(value: &Value, model_id: &str) -> bool {
    value
        .get("model_id")
        .and_then(Value::as_str)
        .is_some_and(|id| id == model_id)
        || value
            .get("model")
            .and_then(Value::as_str)
            .is_some_and(|id| id == model_id)
}

fn blueprints_use_model(state: &ProjectState, model_id: &str) -> bool {
    state.blueprints.iter().any(|bp| {
        value_uses_model(bp, model_id)
            || bp
                .get("parts")
                .and_then(Value::as_array)
                .is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|part| value_uses_model(part, model_id))
                })
    })
}

/// Decisión de alcance de un modelo: `Some(None)` = global (compartido entre
/// escenas, usado por blueprint o biblioteca sin uso), `Some(Some(id))` =
/// recurso exclusivo de la escena `id` en proyecto multi-escena.
fn model_scene_scope(
    usage: &HashMap<String, Vec<u64>>,
    scene_count: usize,
    state: &ProjectState,
    model_id: &str,
) -> Option<Option<u64>> {
    let owners = usage.get(model_id).map(Vec::as_slice).unwrap_or(&[]);
    if owners.len() >= 2 || blueprints_use_model(state, model_id) {
        // Promoción a biblioteca global (recurso compartido entre escenas).
        return Some(None);
    }
    if owners.len() == 1 && scene_count > 1 {
        return Some(Some(owners[0]));
    }
    None
}

fn make_resource_entry(
    model_id: &str,
    name: &Value,
    model_type: &Value,
    scene_id: Option<u64>,
    asset: String,
    global: bool,
) -> Value {
    let mut entry = Map::new();
    entry.insert("id".into(), json!(model_id));
    entry.insert("name".into(), name.clone());
    entry.insert("type".into(), model_type.clone());
    entry.insert("asset".into(), Value::String(asset));
    entry.insert("importer_version".into(), json!(RAIASSET_IMPORTER_VERSION));
    if let Some(scene_id) = scene_id {
        entry.insert("scene_id".into(), json!(scene_id));
    }
    if global {
        // Override explícito del usuario («Globalizar modelo»): se conserva al
        // recargar para que el enrutado automático no vuelva a atarlo a una escena.
        entry.insert("global".into(), json!(true));
    }
    Value::Object(entry)
}

/// Biblioteca 3D `resources.models[]` con rutas por escena:
/// - Compartido entre escenas / blueprint / proyecto de una escena → global
///   (`imported/models/{id}.raiasset`, sin `scene_id`).
/// - Exclusivo de una escena en proyecto multi-escena → `scene-{id}/assets/{id}.raiasset`
///   con `scene_id` (carga lazy y liberación al cambiar de escena).
pub(super) fn build_resources_models(
    engine_models: Option<&Value>,
    merged_models: &[Value],
    scenes: &[Value],
    state: &ProjectState,
) -> Vec<Value> {
    let scene_count = scenes.len();
    let usage = collect_scene_model_usage(scenes);
    let mut entries: Vec<(String, Value)> = Vec::new();

    for item in engine_models
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(model_id) = item
            .get("model_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let Some(asset) = item
            .get("asset")
            .and_then(Value::as_str)
            .filter(|asset| !asset.is_empty())
        else {
            continue;
        };
        let forced_global = item.get("global").and_then(Value::as_bool).unwrap_or(false);
        let (scene_id, asset) = if forced_global {
            (
                None,
                if asset.starts_with("scene-") {
                    imported_model_asset_path(model_id, None)
                } else {
                    asset.to_string()
                },
            )
        } else {
            match model_scene_scope(&usage, scene_count, state, model_id) {
                Some(None) => (
                    None,
                    // Conserva rutas no por escena (global relativa o absoluta de sesión).
                    if asset.starts_with("scene-") {
                        imported_model_asset_path(model_id, None)
                    } else {
                        asset.to_string()
                    },
                ),
                Some(Some(scene_id)) => {
                    (Some(scene_id), scene_model_asset_path(scene_id, model_id))
                }
                None => (None, imported_model_asset_path(model_id, Some(asset))),
            }
        };
        let entry = make_resource_entry(
            model_id,
            &item.get("name").cloned().unwrap_or(json!(model_id)),
            &item.get("category").cloned().unwrap_or(json!("object")),
            scene_id,
            asset,
            forced_global,
        );
        upsert(&mut entries, model_id.to_string(), entry);
    }

    for item in merged_models {
        let Some(model_id) = item
            .get("model_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if matches!(
            item.get("state").and_then(Value::as_str),
            Some("importing" | "failed")
        ) {
            continue;
        }
        if entries.iter().any(|(key, _)| key == model_id) {
            continue;
        }
        let provided_asset = item
            .get("asset")
            .and_then(Value::as_str)
            .filter(|asset| !asset.is_empty());
        let forced_global = item.get("global").and_then(Value::as_bool).unwrap_or(false);
        let (scene_id, asset) = if forced_global {
            (
                None,
                provided_asset
                    .filter(|asset| !asset.starts_with("scene-"))
                    .map(str::to_string)
                    .unwrap_or_else(|| imported_model_asset_path(model_id, None)),
            )
        } else {
            match model_scene_scope(&usage, scene_count, state, model_id) {
                Some(None) => (
                    None,
                    provided_asset
                        .filter(|asset| !asset.starts_with("scene-"))
                        .map(str::to_string)
                        .unwrap_or_else(|| imported_model_asset_path(model_id, None)),
                ),
                Some(Some(scene_id)) => {
                    (Some(scene_id), scene_model_asset_path(scene_id, model_id))
                }
                None => (None, imported_model_asset_path(model_id, provided_asset)),
            }
        };
        let entry = make_resource_entry(
            model_id,
            &item.get("name").cloned().unwrap_or(json!(model_id)),
            &item.get("category").cloned().unwrap_or(json!("object")),
            scene_id,
            asset,
            forced_global,
        );
        upsert(&mut entries, model_id.to_string(), entry);
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.into_iter().map(|(_, value)| value).collect()
}

pub(super) fn attach_model_ids_to_scene(scene: &mut Value, models: &[Value]) {
    if let Some(entities) = scene.get_mut("entities").and_then(Value::as_array_mut) {
        attach_model_ids(entities, models);
    }
    if let Some(player) = scene.get_mut("player")
        && player.is_object()
    {
        let mut one = vec![std::mem::take(player)];
        attach_model_ids(&mut one, models);
        *player = one.pop().unwrap_or(Value::Null);
    }
}

pub(super) fn attach_model_ids(entities: &mut [Value], models: &[Value]) {
    let mut by_path: HashMap<String, String> = HashMap::new();
    let mut by_id: HashMap<String, String> = HashMap::new();

    for model in models {
        let Some(model_id) = model
            .get("model_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        by_id.insert(model_id.to_string(), model_id.to_string());
        if let Some(path) = model.get("path").and_then(Value::as_str) {
            by_path.insert(path.to_string(), model_id.to_string());
        }
    }

    for entity in entities {
        let Some(obj) = entity.as_object_mut() else {
            continue;
        };
        attach_model_id_to_object(obj, &by_path, &by_id);
        if let Some(parts) = obj.get_mut("parts").and_then(Value::as_array_mut) {
            for part in parts.iter_mut().filter_map(Value::as_object_mut) {
                attach_model_id_to_object(part, &by_path, &by_id);
            }
        }
    }
}

fn attach_model_id_to_object(
    obj: &mut serde_json::Map<String, Value>,
    by_path: &HashMap<String, String>,
    by_id: &HashMap<String, String>,
) {
    if obj.get("model_id").is_some_and(|value| !value.is_null()) {
        return;
    }
    let Some(model) = obj.get("model").and_then(Value::as_str) else {
        return;
    };
    let resolved = by_id.get(model).or_else(|| by_path.get(model));
    if let Some(model_id) = resolved {
        obj.insert("model_id".into(), Value::String(model_id.clone()));
    }
}

pub(super) fn rewrite_imported_paths(entities: &mut [Value]) {
    for entity in entities {
        let Some(obj) = entity.as_object_mut() else {
            continue;
        };
        rewrite_imported_path_object(obj);
        if let Some(parts) = obj.get_mut("parts").and_then(Value::as_array_mut) {
            for part in parts.iter_mut().filter_map(Value::as_object_mut) {
                rewrite_imported_path_object(part);
            }
        }
    }
}

fn rewrite_imported_path_object(obj: &mut serde_json::Map<String, Value>) {
    let model_id = obj
        .get("model_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if model_id.is_empty() {
        return;
    }
    let model = obj.get("model").and_then(Value::as_str).unwrap_or("");
    if is_entity_marker(model) {
        return;
    }
    obj.insert("model".into(), Value::String(model_id.to_string()));
}

fn is_entity_marker(path: &str) -> bool {
    ENTITY_MARKERS.contains(&model_basename(path))
}

pub(super) fn model_basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn upsert(entries: &mut Vec<(String, Value)>, key: String, value: Value) {
    if let Some(position) = entries.iter().position(|(entry, _)| entry == &key) {
        entries[position].1 = value;
    } else {
        entries.push((key, value));
    }
}
