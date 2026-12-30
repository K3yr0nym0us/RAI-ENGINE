use serde_json::{Value, json};

use crate::editor::app::{EditorApp, EditorStatus};

use super::events;

pub(crate) fn snapshot(app: &EditorApp, engine_ready: bool, sections: Option<&[String]>) -> Value {
    // `project` and `events` grow without bound, so they are only sent on request.
    let wants = |name: &str| match sections {
        Some(sections) => sections.iter().any(|v| v == name),
        None => !matches!(name, "project" | "events"),
    };
    let mut out = serde_json::Map::new();

    if wants("editor") {
        out.insert("editor".into(), editor_section(app, engine_ready));
    }
    if wants("selection") {
        out.insert("selection".into(), selection_section(app));
    }
    if wants("world") {
        out.insert("world".into(), world_section(app));
    }
    if wants("scenes") {
        out.insert("scenes".into(), scenes_section(app));
    }
    if wants("assets") {
        out.insert("assets".into(), assets_section(app));
    }
    if wants("ui") {
        out.insert("ui".into(), ui_section(app));
    }
    if wants("project") {
        out.insert("project".into(), project_section(app));
    }
    if wants("events") {
        let limit = events::default_limit();
        out.insert("events".into(), events::snapshot(0, limit, None));
    }

    Value::Object(out)
}

pub(crate) fn parse_sections(value: Option<&Value>) -> Option<Vec<String>> {
    let arr = value?.as_array()?;
    let mut out = Vec::new();
    for item in arr {
        if let Some(s) = item.as_str() {
            out.push(s.to_string());
        }
    }
    Some(out)
}

fn editor_section(app: &EditorApp, engine_ready: bool) -> Value {
    let status = match app.status {
        EditorStatus::Starting => "starting",
        EditorStatus::Ready => "ready",
        EditorStatus::Error => "error",
    };
    json!({
        "projectType": app.cli.context.project_type.as_str(),
        "gameStyle": app.cli.context.game_style.as_str(),
        "locale": app.cli.locale.as_str(),
        "status": status,
        "engineReady": engine_ready,
        "engineLoading": app.engine_loading,
        "engineError": app.engine_error,
        "previewPlaying": app.preview_playing,
        "saving": app.saving,
        "hasSavedOnce": app.has_saved_once,
        "autoSaveEnabled": app.auto_save_enabled,
        "savePath": app.project_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
        "saveError": app.save_error,
        "debugMode": app.debug_mode,
        "activeTool": app.left_sidebar.active_tool,
    })
}

fn selection_section(app: &EditorApp) -> Value {
    match &app.selected_entity {
        Some(e) => json!({
            "id": e.id,
            "name": e.name,
            "position": e.position,
            "rotation": e.rotation,
            "scale": e.scale,
            "physicsEnabled": e.physics_enabled,
            "physicsType": e.physics_type,
            "entityCategory": e.entity_category,
            "entityKind": e.entity_kind,
            "modelPath": e.model_path,
            "blueprintId": e.blueprint_id,
            "tooltipId": e.tooltip_id,
            "interactableEnabled": e.interactable_enabled,
        }),
        None => Value::Null,
    }
}

fn world_section(app: &EditorApp) -> Value {
    let w = &app.world;
    json!({
        "worldWidth": w.world_width,
        "worldHeight": w.world_height,
        "worldDepth": w.world_depth,
        "worldRadius": w.world_radius,
        "north": w.north,
        "south": w.south,
        "east": w.east,
        "west": w.west,
        "gridVisible": w.grid_visible,
        "gridCellSize": w.grid_cell_size,
        "gravity": w.gravity,
        "targetFps": w.target_fps,
        "lightAmbient": w.light_ambient,
        "lightIntensity": w.light_intensity,
        "shadowDarkness": w.shadow_darkness,
        "sunHidden": w.sun_hidden,
        "sunCycle": {
            "enabled": w.sun_cycle_enabled,
            "riseCardinal": w.sun_rise_cardinal,
            "day": w.sun_cycle_day,
            "night": w.sun_cycle_night,
            "phase": w.sun_cycle_phase,
        },
        "graphicsTextureTier": w.graphics_texture_tier.as_str(),
        "reflectionMode": w.reflection_mode,
        "reflectionTier": w.reflection_tier.as_str(),
        "reflectionRtTier": w.rt_tier.as_str(),
        "reflectionProbes": w.reflection_probes,
        "reflectionDebugView": w.reflection_debug_view,
        "shadowTier": w.shadow_tier.as_str(),
        "msaaTier": w.msaa_tier.as_str(),
        "msaaSampleCount": w.msaa_sample_count,
        "ssaaTier": w.ssaa_tier.as_str(),
        "ssaaScale": w.ssaa_scale,
        "taaEnabled": w.taa_enabled,
        "taaBlend": w.taa_blend,
        "taaJitterScale": w.taa_jitter_scale,
        "modelLodEnabled": w.model_lod_enabled,
        "modelLodDistances": [w.model_lod1_distance, w.model_lod2_distance],
        "camera2d": w.camera2d.map(|c| json!({"x": c.x, "y": c.y, "halfH": c.half_h})),
    })
}

fn scenes_section(app: &EditorApp) -> Value {
    let scenes: Vec<Value> = app
        .scenes
        .scenes
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "dirty": s.dirty,
            })
        })
        .collect();
    json!({
        "activeSceneId": app.scenes.active_scene_id,
        "loading": app.scenes.loading,
        "switchingTo": app.scenes.switching_to,
        "switchBlockedNotice": app.scenes.switch_blocked_notice,
        "demoEntities": app.scenes.demo_entities,
        "scenes": scenes,
    })
}

/// Baked meshes are far too large for a state dump: remove them recursively.
fn strip_geometry(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("merged_mesh");
            map.remove("mergedMesh");
            for child in map.values_mut() {
                strip_geometry(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_geometry(item);
            }
        }
        _ => {}
    }
}

const MAX_PROJECT_SCENE_ENTITIES: usize = 300;

fn compact_scene_entity(entity: &Value, player: bool) -> Value {
    let mut out = serde_json::Map::new();
    for key in [
        "id",
        "name",
        "category",
        "model_id",
        "blueprint_id",
        "blueprintPart",
    ] {
        if let Some(value) = entity.get(key).filter(|value| !value.is_null()) {
            out.insert(key.to_string(), value.clone());
        }
    }
    if let Some(model) = entity
        .get("model")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        out.insert("model".to_string(), json!(model));
    }
    if let Some(shape) = entity
        .get("box_shape")
        .and_then(|shape| shape.get("shape"))
        .and_then(Value::as_str)
    {
        out.insert("shape".to_string(), json!(shape));
    }
    if entity
        .get("merged_mesh")
        .is_some_and(|value| !value.is_null())
        || entity
            .get("mergedMesh")
            .is_some_and(|value| !value.is_null())
    {
        out.insert("merged".to_string(), Value::Bool(true));
    }
    if entity
        .get("scripts")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty())
    {
        out.insert("has_script".to_string(), Value::Bool(true));
    }
    if entity.get("interactable").is_some_and(Value::is_object) {
        out.insert("interactable".to_string(), Value::Bool(true));
    }
    if player {
        out.insert("player".to_string(), Value::Bool(true));
    }
    Value::Object(out)
}

fn push_scene_entity(entities: &mut Vec<Value>, total: &mut usize, entity: &Value, player: bool) {
    *total += 1;
    if entities.len() < MAX_PROJECT_SCENE_ENTITIES {
        entities.push(compact_scene_entity(entity, player));
    }
}

fn project_scene_summary(scene: &Value) -> Value {
    let mut entities = Vec::new();
    let mut total = 0usize;
    if let Some(list) = scene.get("entities").and_then(Value::as_array) {
        for entity in list.iter().filter(|entity| entity.is_object()) {
            push_scene_entity(&mut entities, &mut total, entity, false);
        }
    }
    match scene.get("player") {
        Some(Value::Array(list)) => {
            for entity in list.iter().filter(|entity| entity.is_object()) {
                push_scene_entity(&mut entities, &mut total, entity, true);
            }
        }
        Some(player @ Value::Object(_)) => {
            push_scene_entity(&mut entities, &mut total, player, true);
        }
        _ => {}
    }
    json!({
        "id": scene.get("id").cloned().unwrap_or(Value::Null),
        "name": scene.get("name").cloned().unwrap_or(Value::Null),
        "entityCount": total,
        "entities": entities,
        "entitiesTruncated": total > MAX_PROJECT_SCENE_ENTITIES,
    })
}

fn assets_section(app: &EditorApp) -> Value {
    fn sprites(items: &[crate::editor::assets::AssetEntry]) -> Vec<Value> {
        items
            .iter()
            .map(|a| json!({"name": a.name, "path": a.path, "asset": a.asset}))
            .collect()
    }
    fn models(items: &[crate::editor::assets::AssetEntry]) -> Vec<Value> {
        items
            .iter()
            .map(|m| {
                json!({
                    "name": m.name, "path": m.path, "modelId": m.model_id, "category": m.category,
                    "state": m.state, "sceneId": m.scene_id,
                })
            })
            .collect()
    }
    json!({
        "sprites": sprites(&app.assets.sprites),
        "sounds": sprites(&app.assets.sounds),
        "fonts": sprites(&app.assets.fonts),
        "hudImages": sprites(&app.assets.hud_images),
        "backgrounds": sprites(&app.assets.backgrounds),
        "models": models(&app.assets.models),
        "textureReviews": app.texture_upscale.reviews.len(),
    })
}

fn ui_section(app: &EditorApp) -> Value {
    let map_screens = |items: &[crate::editor::ui_screens::UiScreenEntry]| -> Vec<Value> {
        items
            .iter()
            .map(|s| {
                json!({
                    "id": s.id, "name": s.name, "sceneId": s.scene_id,
                    "scriptRhai": s.script_rhai, "openKey": s.open_key,
                    "openSound": s.open_sound, "backSound": s.back_sound,
                })
            })
            .collect()
    };
    json!({
        "playerScreens": map_screens(&app.ui_screens.player),
        "menuScreens": map_screens(&app.ui_screens.menu),
        "belts": map_screens(&app.ui_screens.belt),
        "lifeBars": map_screens(&app.ui_screens.life),
        "activePerScene": app.ui_screens.selections,
        "hudEditor": {
            "open": app.hud_editor.open,
            "scope": app.hud_editor.scope,
            "screenId": app.hud_editor.screen_id,
        }
    })
}

fn project_section(app: &EditorApp) -> Value {
    let scene_scripts: serde_json::Map<String, Value> = app
        .scene_scripts
        .iter()
        .map(|(id, src)| (id.to_string(), Value::String(src.clone())))
        .collect();
    let scenes: Vec<Value> = app
        .project_state
        .scenes
        .iter()
        .map(project_scene_summary)
        .collect();
    let mut blueprints = Value::Array(app.project_state.blueprints.clone());
    strip_geometry(&mut blueprints);
    let mut entity_meta = Value::Object(
        app.project_state
            .entity_meta
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    );
    strip_geometry(&mut entity_meta);
    let mut tooltips = Value::Array(app.project_state.interaction_tooltips.clone());
    strip_geometry(&mut tooltips);
    json!({
        "activeSceneId": app.project_state.active_scene_id,
        "scenes": scenes,
        "blueprints": blueprints,
        "entityMeta": entity_meta,
        "interactionTooltips": tooltips,
        "sceneScripts": Value::Object(scene_scripts),
        "counts": {
            "sounds": app.project_state.sounds.len(),
            "fonts": app.project_state.fonts.len(),
            "hudImages": app.project_state.hud_images.len(),
            "models": app.project_state.models.len(),
            "backgrounds": app.project_state.backgrounds.len(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_sections, project_section, snapshot};
    use crate::editor::app::EditorApp;
    use crate::editor::cli::Cli;
    use serde_json::json;

    #[test]
    fn snapshot_sections_subset() {
        let app = EditorApp::new(Cli::default());
        let sections = vec!["editor".to_string(), "selection".to_string()];
        let value = snapshot(&app, false, Some(&sections));
        assert!(value.get("editor").is_some());
        assert!(value.get("selection").is_some());
        assert!(value.get("world").is_none());
    }

    #[test]
    fn unbounded_sections_are_opt_in() {
        let value = snapshot(&EditorApp::new(Cli::default()), false, None);
        assert!(value.get("scenes").is_some());
        assert!(value.get("project").is_none() && value.get("events").is_none());
    }

    #[test]
    fn parse_sections_from_value() {
        let value = json!(["editor", "world"]);
        let parsed = parse_sections(Some(&value)).unwrap();
        assert_eq!(parsed, vec!["editor".to_string(), "world".to_string()]);
    }

    #[test]
    fn project_section_summarizes_scenes_without_geometry() {
        let mut app = EditorApp::new(Cli::default());
        app.project_state.scenes = vec![json!({
            "id": 1,
            "name": "House",
            "entities": [
                {
                    "id": 7,
                    "name": "Wall_1",
                    "category": "object",
                    "model": "[Merged]",
                    "model_id": "model_wall",
                    "blueprint_id": "bp_house",
                    "box_shape": {"shape": "cube", "width": 4.0},
                    "merged_mesh": {"submeshes": [{"positions": [[0.0, 0.0, 0.0]]}]}
                },
                {"id": 8, "name": "Floor", "category": "environment", "model": "model_floor"}
            ]
        })];
        app.project_state.entity_meta.insert(
            "7".to_string(),
            json!({"merged_mesh": {"positions": [1.0]}}),
        );
        let value = project_section(&app);
        let scene = &value["scenes"][0];
        assert_eq!(scene["entityCount"], 2);
        assert_eq!(scene["entities"][0]["name"], "Wall_1");
        assert_eq!(scene["entities"][0]["shape"], "cube");
        assert_eq!(scene["entities"][0]["merged"], true);
        assert!(scene["entities"][0].get("merged_mesh").is_none());
        assert!(value["entityMeta"]["7"].get("merged_mesh").is_none());
        assert!(!value.to_string().contains("positions"));
    }
}
