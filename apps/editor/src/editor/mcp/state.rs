use serde_json::{Value, json};

use crate::editor::app::{EditorApp, EditorStatus};

use super::{caps, events};

/// Largest list any `state` section may return; extra items are cut and the
/// section carries `truncated` plus the shared hint.
const MAX_SECTION_ITEMS: usize = caps::MAX_RESULT_ITEMS;

pub(crate) fn snapshot(app: &EditorApp, engine_ready: bool, sections: Option<&[String]>) -> Value {
    // With no sections only a tiny editor summary is returned: a conversation
    // start must not dump the project. Every section is opt-in and bounded.
    let Some(sections) = sections.filter(|sections| !sections.is_empty()) else {
        return json!({
            "editor": editor_summary(app, engine_ready),
            "hint": "state default is an editor summary; pass sections only for what the task needs; entities via get_entity/list_entities",
        });
    };
    let wants = |name: &str| sections.iter().any(|v| v == name);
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

    let mut value = Value::Object(out);
    if caps::cap_value(&mut value) {
        caps::add_hint(&mut value);
    }
    value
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

fn status_str(status: EditorStatus) -> &'static str {
    match status {
        EditorStatus::Starting => "starting",
        EditorStatus::Ready => "ready",
        EditorStatus::Error => "error",
    }
}

fn editor_summary(app: &EditorApp, engine_ready: bool) -> Value {
    json!({
        "projectType": app.cli.context.project_type.as_str(),
        "gameStyle": app.cli.context.game_style.as_str(),
        "locale": app.cli.locale.as_str(),
        "status": status_str(app.status),
        "engineReady": engine_ready,
        "engineLoading": app.engine_loading,
        "previewPlaying": app.preview_playing,
        "saving": app.saving,
        "activeTool": app.left_sidebar.active_tool,
    })
}

fn editor_section(app: &EditorApp, engine_ready: bool) -> Value {
    let status = status_str(app.status);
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
    let all: Vec<Value> = app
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
    let (scenes, total, truncated) = caps::take_limit(all, MAX_SECTION_ITEMS);
    let mut out = json!({
        "activeSceneId": app.scenes.active_scene_id,
        "loading": app.scenes.loading,
        "switchingTo": app.scenes.switching_to,
        "switchBlockedNotice": app.scenes.switch_blocked_notice,
        "demoEntities": app.scenes.demo_entities,
        "scenes": scenes,
        "scenesCount": total,
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    out
}

fn scene_entity_count(scene: &Value) -> usize {
    let entities = scene
        .get("entities")
        .and_then(Value::as_array)
        .map_or(0, |list| list.iter().filter(|e| e.is_object()).count());
    let player = match scene.get("player") {
        Some(Value::Array(list)) => list.iter().filter(|e| e.is_object()).count(),
        Some(Value::Object(_)) => 1,
        _ => 0,
    };
    entities + player
}

fn project_scene_summary(scene: &Value) -> Value {
    json!({
        "id": scene.get("id").cloned().unwrap_or(Value::Null),
        "name": scene.get("name").cloned().unwrap_or(Value::Null),
        "entityCount": scene_entity_count(scene),
    })
}

fn assets_section(app: &EditorApp) -> Value {
    fn sprites(items: &[crate::editor::assets::AssetEntry]) -> Vec<Value> {
        items
            .iter()
            .take(MAX_SECTION_ITEMS)
            .map(|a| json!({"name": a.name, "path": a.path, "asset": a.asset}))
            .collect()
    }
    fn models(items: &[crate::editor::assets::AssetEntry]) -> Vec<Value> {
        items
            .iter()
            .take(MAX_SECTION_ITEMS)
            .map(|m| {
                json!({
                    "name": m.name, "path": m.path, "modelId": m.model_id, "category": m.category,
                    "state": m.state, "sceneId": m.scene_id,
                })
            })
            .collect()
    }
    let a = &app.assets;
    let lengths = [
        a.sprites.len(),
        a.sounds.len(),
        a.fonts.len(),
        a.hud_images.len(),
        a.backgrounds.len(),
        a.models.len(),
    ];
    let truncated = lengths.iter().any(|&len| len > MAX_SECTION_ITEMS);
    let mut out = json!({
        "sprites": sprites(&a.sprites),
        "sounds": sprites(&a.sounds),
        "fonts": sprites(&a.fonts),
        "hudImages": sprites(&a.hud_images),
        "backgrounds": sprites(&a.backgrounds),
        "models": models(&a.models),
        "counts": {
            "sprites": lengths[0],
            "sounds": lengths[1],
            "fonts": lengths[2],
            "hudImages": lengths[3],
            "backgrounds": lengths[4],
            "models": lengths[5],
        },
        "textureReviews": app.texture_upscale.reviews.len(),
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    out
}

fn ui_section(app: &EditorApp) -> Value {
    let map_screens = |items: &[crate::editor::ui_screens::UiScreenEntry]| -> Vec<Value> {
        items
            .iter()
            .take(MAX_SECTION_ITEMS)
            .map(|s| {
                json!({
                    "id": s.id, "name": s.name, "sceneId": s.scene_id,
                    "scriptRhai": s.script_rhai, "openKey": s.open_key,
                    "openSound": s.open_sound, "backSound": s.back_sound,
                })
            })
            .collect()
    };
    let u = &app.ui_screens;
    let active: Vec<_> = u
        .selections
        .iter()
        .take(MAX_SECTION_ITEMS)
        .cloned()
        .collect();
    let lengths = [u.player.len(), u.menu.len(), u.belt.len(), u.life.len()];
    let truncated = u.selections.len() > MAX_SECTION_ITEMS
        || lengths.iter().any(|&len| len > MAX_SECTION_ITEMS);
    let mut out = json!({
        "playerScreens": map_screens(&u.player),
        "menuScreens": map_screens(&u.menu),
        "belts": map_screens(&u.belt),
        "lifeBars": map_screens(&u.life),
        "activePerScene": active,
        "counts": {
            "player": lengths[0],
            "menu": lengths[1],
            "belt": lengths[2],
            "life": lengths[3],
            "activePerScene": u.selections.len(),
        },
        "hudEditor": {
            "open": app.hud_editor.open,
            "scope": app.hud_editor.scope,
            "screenId": app.hud_editor.screen_id,
        }
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    out
}

fn project_section(app: &EditorApp) -> Value {
    let scenes: Vec<Value> = app
        .project_state
        .scenes
        .iter()
        .map(project_scene_summary)
        .collect();
    let (scenes, scenes_total, scenes_truncated) = caps::take_limit(scenes, MAX_SECTION_ITEMS);
    let blueprints: Vec<Value> = app
        .project_state
        .blueprints
        .iter()
        .map(|bp| {
            json!({
                "id": bp.get("id").cloned().unwrap_or(Value::Null),
                "name": bp.get("name").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let (blueprints, blueprints_total, blueprints_truncated) =
        caps::take_limit(blueprints, MAX_SECTION_ITEMS);
    let mut out = json!({
        "activeSceneId": app.project_state.active_scene_id,
        "scenes": scenes,
        "scenesCount": scenes_total,
        "blueprints": blueprints,
        "blueprintsCount": blueprints_total,
        "entityMetaCount": app.project_state.entity_meta.len(),
        "interactionTooltipCount": app.project_state.interaction_tooltips.len(),
        "sceneScriptCount": app.scene_scripts.len(),
        "counts": {
            "sounds": app.project_state.sounds.len(),
            "fonts": app.project_state.fonts.len(),
            "hudImages": app.project_state.hud_images.len(),
            "models": app.project_state.models.len(),
            "backgrounds": app.project_state.backgrounds.len(),
        }
    });
    if scenes_truncated || blueprints_truncated {
        caps::add_hint(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{MAX_SECTION_ITEMS, parse_sections, project_section, snapshot};
    use crate::editor::app::EditorApp;
    use crate::editor::assets::AssetEntry;
    use crate::editor::cli::Cli;
    use crate::editor::mcp::caps::TRUNCATED_HINT;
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
    fn default_snapshot_is_only_a_tiny_editor_summary() {
        let value = snapshot(&EditorApp::new(Cli::default()), false, None);
        let editor = value["editor"].as_object().expect("editor summary");
        assert!(editor.contains_key("projectType"));
        assert!(editor.contains_key("engineReady"));
        assert!(!editor.contains_key("savePath"));
        assert!(value.get("hint").is_some());
        for section in [
            "selection",
            "world",
            "scenes",
            "assets",
            "ui",
            "project",
            "events",
        ] {
            assert!(value.get(section).is_none(), "unexpected section {section}");
        }
    }

    #[test]
    fn parse_sections_from_value() {
        let value = json!(["editor", "world"]);
        let parsed = parse_sections(Some(&value)).unwrap();
        assert_eq!(parsed, vec!["editor".to_string(), "world".to_string()]);
    }

    #[test]
    fn project_section_is_counts_and_compact_summaries_only() {
        let mut app = EditorApp::new(Cli::default());
        app.project_state.interaction_tooltips.clear();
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
            json!({"merged_mesh": {"positions": [1.0]}, "scripts": [{"source": "steal"}]}),
        );
        app.project_state.blueprints = vec![json!({"id": "bp_house", "name": "House"})];
        app.scene_scripts.insert(1, "let secret = 1;".into());
        let value = project_section(&app);
        let scene = &value["scenes"][0];
        assert_eq!(scene["entityCount"], 2);
        assert_eq!(scene["name"], "House");
        assert!(scene.get("entities").is_none());
        assert!(value.get("entityMeta").is_none());
        assert_eq!(value["entityMetaCount"], 1);
        assert_eq!(value["interactionTooltipCount"], 0);
        assert_eq!(value["sceneScriptCount"], 1);
        assert_eq!(value["blueprints"][0]["id"], "bp_house");
        let text = value.to_string();
        assert!(!text.contains("positions"));
        assert!(!text.contains("Wall_1"));
        assert!(!text.contains("secret"));
        assert!(!text.contains("source"));
    }

    #[test]
    fn explicit_sections_cap_lists_and_hint_truncation() {
        let mut app = EditorApp::new(Cli::default());
        app.scenes.scenes = (0..(MAX_SECTION_ITEMS + 5))
            .map(|i| crate::editor::scenes::SceneEntry {
                id: i as u64 + 1,
                name: format!("Scene_{i}"),
                dirty: false,
            })
            .collect();
        app.assets.sprites = (0..(MAX_SECTION_ITEMS + 3))
            .map(|i| AssetEntry {
                id: Some(format!("s{i}")),
                name: format!("Sprite_{i}"),
                path: format!("s{i}.png"),
                model_id: None,
                asset: None,
                category: None,
                state: None,
                scene_id: None,
            })
            .collect();
        app.project_state.blueprints = (0..(MAX_SECTION_ITEMS + 2))
            .map(|i| json!({"id": format!("bp_{i}"), "name": format!("BP_{i}"), "parts": []}))
            .collect();
        let value = snapshot(
            &app,
            false,
            Some(&["scenes".into(), "assets".into(), "project".into()]),
        );
        assert_eq!(
            value["scenes"]["scenes"].as_array().unwrap().len(),
            MAX_SECTION_ITEMS
        );
        assert_eq!(value["scenes"]["truncated"], true);
        assert_eq!(value["scenes"]["hint"], TRUNCATED_HINT);
        assert_eq!(
            value["assets"]["sprites"].as_array().unwrap().len(),
            MAX_SECTION_ITEMS
        );
        assert_eq!(
            value["assets"]["counts"]["sprites"],
            json!(MAX_SECTION_ITEMS + 3)
        );
        assert_eq!(value["assets"]["hint"], TRUNCATED_HINT);
        assert_eq!(
            value["project"]["blueprints"].as_array().unwrap().len(),
            MAX_SECTION_ITEMS
        );
        assert_eq!(
            value["project"]["blueprintsCount"],
            json!(MAX_SECTION_ITEMS + 2)
        );
        assert_eq!(value["project"]["hint"], TRUNCATED_HINT);
    }
}
