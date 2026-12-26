use super::*;
use crate::editor::project_state::ProjectState;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn scene_state() -> Value {
    json!({
        "id": 1,
        "name": "Nivel 1",
        "world": { "worldWidth": 10 },
        "entities": [],
        "player": null,
        "sprites": [],
        "models": [{ "path": "C:/old.glb" }]
    })
}

fn state() -> ProjectState {
    ProjectState {
        project_type: Some("3D".into()),
        game_style: Some("third-person".into()),
        i18n: rai_engine_core::i18n::I18nConfig {
            default_language: "es".parse().unwrap(),
            fallback_language: "en".parse().unwrap(),
            catalog_paths: Vec::new(),
        },
        scenes: vec![scene_state()],
        active_scene_id: Some(1),
        blueprints: vec![json!({ "id": "bp_1", "model": "C:/models/hero.glb" })],
        entity_meta: BTreeMap::from([(
            "7".to_string(),
            json!({ "scripts": [{ "name": "a", "source": "let x = 1;" }] }),
        )]),
        models: vec![json!({
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "model_id": "model_hero",
            "state": "ready"
        })],
        sounds: vec![json!({ "name": "hit", "path": "C:/sfx/hit.wav" })],
        fonts: vec![json!({ "name": "ui", "path": "C:/fonts/ui.ttf" })],
        hud_images: Vec::new(),
        backgrounds: Vec::new(),
        player_ui_screens: vec![json!({ "id": "main", "name": "Main" })],
        menu_ui_screens: Vec::new(),
        interaction_tooltips: Vec::new(),
        worldgen_biome_textures: std::array::from_fn(|_| None),
        worldgen_biome_scatter: None,
    }
}

fn engine_scene() -> Value {
    json!({
        "world": {
            "world_width": 20.0,
            "world_height": 20.0,
            "world_depth": 20.0,
            "world_radius": 10.0,
            "grid_visible": true,
            "grid_cell_size": 1.0,
            "gravity": 9.81,
            "target_fps": 60,
            "light_ambient": 0.06,
            "msaa_tier": "high"
        },
        "background_path": null,
        "entities": [{
            "id": 7,
            "name": "Player",
            "category": "character",
            "model": "model_hero",
            "model_id": "model_hero",
            "retarget_source_model_id": null,
            "retarget_clip": null,
            "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "colision": true,
            "animations": [{ "name": "idle", "loop_": true }]
        }],
        "camera2d": null,
        "sprites": [],
        "models": [{
            "name": "Hero",
            "path": "C:/models/hero.glb",
            "category": "character",
            "model_id": "model_hero",
            "asset": "imported/models/model_hero.raiasset"
        }],
        "fonts": [{ "name": "ui", "path": "C:/fonts/ui.ttf" }],
        "player_ui_text_boxes": [{ "scope": "player", "screen_id": "main", "id": 1 }]
    })
}

#[test]
fn manifest_keeps_scene_metadata_and_engine_scene() {
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });

    assert!(manifest.get("version").is_none());
    assert!(manifest.get("language").is_none());
    assert_eq!(manifest["type"], json!("3D"));
    assert_eq!(
        manifest["i18n"],
        json!({
            "defaultLanguage": "es",
            "fallbackLanguage": "en",
            "catalogPaths": []
        })
    );
    let scenes = manifest["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 1);
    let scene = &scenes[0];
    assert_eq!(scene["name"], json!("Nivel 1"));
    assert_eq!(scene["world"]["worldWidth"], json!(20.0));
    assert_eq!(scene["models"], json!([]));
    assert_eq!(manifest["world"], Value::Null);
    assert_eq!(manifest["playerUiScreens"][0]["id"], json!("main"));
    assert_eq!(manifest["playerUiTextBoxes"][0]["id"], json!(1));
}

#[test]
fn manifest_copies_common_hud_element_lists() {
    let mut scene = engine_scene();
    scene["player_ui_text_inputs"] = json!([{
        "scope": "player",
        "screen_id": "main",
        "id": 3,
        "key": "player_name",
        "visible": true,
        "text": { "kind": "literal", "value": "Ana" },
        "placeholder": "Name",
        "max_length": 12,
        "read_only": false,
        "font_path": "",
        "font_name": "",
        "font_size": 28.0,
        "padding_x": 8.0,
        "padding_y": 8.0,
        "center_x": 0.0,
        "center_y": 0.0,
        "width": 0.36,
        "height": 0.09,
        "source_aspect": 4.0,
        "z_index": 3,
        "locked": false
    }]);
    scene["player_ui_ranges"] = json!([{
        "scope": "player",
        "screen_id": "main",
        "id": 4,
        "key": "volume",
        "visible": true,
        "value": 40.0,
        "min": 0.0,
        "max": 100.0,
        "step": 5.0,
        "center_x": 0.0,
        "center_y": 0.0,
        "width": 0.36,
        "height": 0.09,
        "source_aspect": 4.0,
        "z_index": 4,
        "locked": false
    }]);
    scene["player_ui_selects"] = json!([{
        "scope": "player",
        "screen_id": "main",
        "id": 5,
        "key": "difficulty",
        "visible": true,
        "options": ["easy", "hard"],
        "selected": 1,
        "font_path": "",
        "font_name": "",
        "font_size": 24.0,
        "padding_x": 8.0,
        "padding_y": 6.0,
        "center_x": 0.1,
        "center_y": 0.2,
        "width": 0.3,
        "height": 0.08,
        "source_aspect": 3.75,
        "z_index": 5,
        "locked": false
    }]);
    scene["player_ui_radios"] = json!([{
        "scope": "player",
        "screen_id": "main",
        "id": 6,
        "key": "quality",
        "visible": true,
        "options": ["low", "high"],
        "selected": 0,
        "font_path": "",
        "font_name": "",
        "font_size": 24.0,
        "padding_x": 8.0,
        "padding_y": 6.0,
        "center_x": -0.1,
        "center_y": -0.2,
        "width": 0.3,
        "height": 0.16,
        "source_aspect": 1.875,
        "z_index": 6,
        "locked": true
    }]);

    scene["player_ui_life_bars"] = json!([{
        "scope": "player",
        "screen_id": "main",
        "id": 7,
        "key": "life_7",
        "visible": true,
        "script_rhai": "",
        "max_health": 100.0,
        "current_health": 75.0,
        "show_text": true,
        "background_color": [0.09, 0.1, 0.14, 1.0],
        "transparency_background": 1.0,
        "fill_color": [0.16, 0.75, 0.35, 1.0],
        "transparency_fill": 1.0,
        "text_color": [1.0, 1.0, 1.0, 1.0],
        "transparency_text": 1.0,
        "border_color": [0.25, 0.52, 0.92, 1.0],
        "border_weight": 1.4,
        "round": 4.0,
        "font_path": "",
        "font_name": "",
        "font_size": 30.0,
        "center_x": 0.0,
        "center_y": 0.12,
        "width": 0.36,
        "height": 0.09,
        "source_aspect": 4.0,
        "z_index": 7,
        "locked": false
    }]);

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });

    for (engine_key, manifest_key) in [
        ("player_ui_text_inputs", "playerUiTextInputs"),
        ("player_ui_ranges", "playerUiRanges"),
        ("player_ui_selects", "playerUiSelects"),
        ("player_ui_radios", "playerUiRadios"),
        ("player_ui_life_bars", "playerUiLifeBars"),
    ] {
        assert_eq!(manifest[manifest_key], scene[engine_key], "{manifest_key}");
    }

    // Las listas del manifiesto decodifican a los structs snapshot del motor.
    let inputs: Vec<rai_engine_2d::ipc::SavePlayerUiTextInputSnapshot> =
        serde_json::from_value(manifest["playerUiTextInputs"].clone()).unwrap();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].key, "player_name");
    assert_eq!(inputs[0].max_length, 12);

    let ranges: Vec<rai_engine_2d::ipc::SavePlayerUiRangeSnapshot> =
        serde_json::from_value(manifest["playerUiRanges"].clone()).unwrap();
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].key, "volume");
    assert_eq!(ranges[0].value, 40.0);

    let selects: Vec<rai_engine_2d::ipc::SavePlayerUiSelectSnapshot> =
        serde_json::from_value(manifest["playerUiSelects"].clone()).unwrap();
    assert_eq!(selects.len(), 1);
    assert_eq!(selects[0].key, "difficulty");
    assert_eq!(selects[0].options, ["easy", "hard"]);
    assert_eq!(selects[0].selected, 1);

    let radios: Vec<rai_engine_2d::ipc::SavePlayerUiRadioGroupSnapshot> =
        serde_json::from_value(manifest["playerUiRadios"].clone()).unwrap();
    assert_eq!(radios.len(), 1);
    assert_eq!(radios[0].key, "quality");
    assert_eq!(radios[0].options, ["low", "high"]);
    assert!(radios[0].locked);

    let life_bars: Vec<rai_engine_2d::ipc::SavePlayerUiLifeBarSnapshot> =
        serde_json::from_value(manifest["playerUiLifeBars"].clone()).unwrap();
    assert_eq!(life_bars.len(), 1);
    assert_eq!(life_bars[0].key, "life_7");
    assert_eq!(life_bars[0].max_health, 100.0);
    assert_eq!(life_bars[0].current_health, 75.0);

    // Sin elementos comunes el manifiesto omite las claves: los loaders
    // del motor parten de `#[serde(default)]` y decodifican a vacío.
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    for manifest_key in [
        "playerUiTextInputs",
        "playerUiRanges",
        "playerUiSelects",
        "playerUiRadios",
        "playerUiLifeBars",
    ] {
        assert!(manifest.get(manifest_key).is_none(), "{manifest_key}");
    }
}

#[test]
fn manifest_maps_model_lod_world_fields() {
    let mut scene = engine_scene();
    scene["world"]["model_lod_enabled"] = json!(true);
    scene["world"]["model_lod1_distance_m"] = json!(35.0);
    scene["world"]["model_lod2_distance_m"] = json!(90.0);
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    let world = &manifest["scenes"][0]["world"];
    assert_eq!(world["lodEnabled"], json!(true));
    assert_eq!(world["lod1Distance"], json!(35.0));
    assert_eq!(world["lod2Distance"], json!(90.0));
}

#[test]
fn manifest_maps_sun_cycle_world_fields() {
    let mut scene = engine_scene();
    scene["world"]["sun_cycle_enabled"] = json!(true);
    scene["world"]["sun_rise_cardinal"] = json!("north");
    scene["world"]["sun_cycle_day"] = json!(1200.0);
    scene["world"]["sun_cycle_night"] = json!(800.0);
    scene["world"]["sun_cycle_phase"] = json!(0.42);
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    let world = &manifest["scenes"][0]["world"];
    assert_eq!(world["sunCycleEnabled"], json!(true));
    assert_eq!(world["sunRiseCardinal"], json!("north"));
    assert_eq!(world["sunCycleDay"], json!(1200.0));
    assert_eq!(world["sunCycleNight"], json!(800.0));
    assert_eq!(world["sunCyclePhase"], json!(0.42));
}

#[test]
fn merged_entity_gets_scripts_and_loop_flag() {
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    let entity = &manifest["scenes"][0]["entities"][0];
    assert_eq!(entity["scripts"][0]["name"], json!("a"));
    assert_eq!(entity["animations"][0]["loop"], json!(true));
    assert!(entity["animations"][0].get("loop_").is_none());
}

#[test]
fn manifest_keeps_root_motion_from_editor_meta() {
    let mut project = state();
    project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto")
        .insert(
            "animations".into(),
            json!([{ "name": "idle", "root_motion": true }]),
        );
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &project,
        project_type: "3D",
        game_style: "third-person",
    });
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["animations"][0]["root_motion"],
        json!(true)
    );
}

#[test]
fn manifest_keeps_retarget_source_from_editor_meta() {
    let mut project = state();
    project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto")
        .insert(
            "retarget_source_model_id".into(),
            json!("model_male_base_mesh"),
        );
    project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto")
        .insert("retarget_clip".into(), json!("wave"));
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &project,
        project_type: "3D",
        game_style: "third-person",
    });
    // Snapshot del motor (sin la clave) + meta del editor: la clave
    // durable sobrevive snapshot → manifest, junto al clip enviado.
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["retarget_source_model_id"],
        json!("model_male_base_mesh")
    );
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["retarget_clip"],
        json!("wave")
    );
}

#[test]
fn manifest_keeps_accumulated_retarget_clips_from_editor_meta() {
    let mut project = state();
    project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto")
        .insert(
            "retarget_clips".into(),
            json!([
                { "clip": "wave", "source_model_id": "model_male_base_mesh" },
                { "clip": "jump", "source_model_id": "model_male_base_mesh" }
            ]),
        );
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &project,
        project_type: "3D",
        game_style: "third-person",
    });
    let clips = manifest["scenes"][0]["entities"][0]["retarget_clips"]
        .as_array()
        .expect("retarget_clips en manifest");
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0]["clip"], json!("wave"));
    assert_eq!(clips[1]["clip"], json!("jump"));
}

#[test]
fn manifest_keeps_retarget_source_from_engine_snapshot_without_meta() {
    let mut scene = engine_scene();
    scene["entities"][0]["retarget_source_model_id"] = json!("model_hero");
    scene["entities"][0]["retarget_clip"] = json!("run");
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["retarget_source_model_id"],
        json!("model_hero")
    );
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["retarget_clip"],
        json!("run")
    );
}

#[test]
fn manifest_normalizes_missing_retarget_keys_to_null() {
    // Si el snapshot no trae el par singular, el manifiesto escribe
    // `null` (clave presente y carga válida en el schema del motor).
    let mut scene = engine_scene();
    scene["entities"][0]
        .as_object_mut()
        .expect("entidad es objeto")
        .remove("retarget_source_model_id");
    scene["entities"][0]
        .as_object_mut()
        .expect("entidad es objeto")
        .remove("retarget_clip");
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    let entity = &manifest["scenes"][0]["entities"][0];
    assert_eq!(entity.get("retarget_source_model_id"), Some(&Value::Null));
    assert_eq!(entity.get("retarget_clip"), Some(&Value::Null));
}

#[test]
fn manifest_explicit_retarget_removal_overrides_engine_snapshot() {
    let mut scene = engine_scene();
    scene["entities"][0]["retarget_source_model_id"] = json!("model_hero");
    scene["entities"][0]["retarget_clip"] = json!("wave");
    scene["entities"][0]["retarget_clips"] = json!([
        { "clip": "wave", "source_model_id": "model_hero" }
    ]);
    scene["entities"][0]["retarget_model_wide_source_model_id"] = json!("model_hero");
    let mut project = state();
    let meta = project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto");
    meta.insert("retarget_source_model_id".into(), Value::Null);
    meta.insert("retarget_clip".into(), Value::Null);
    meta.insert("retarget_clips".into(), json!([]));
    meta.insert("retarget_model_wide_source_model_id".into(), Value::Null);
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &project,
        project_type: "3D",
        game_style: "third-person",
    });
    let entity = &manifest["scenes"][0]["entities"][0];
    assert_eq!(entity["retarget_source_model_id"], Value::Null);
    assert_eq!(entity["retarget_clip"], Value::Null);
    assert!(entity.get("retarget_clips").is_none());
    assert!(entity.get("retarget_model_wide_source_model_id").is_none());
}

#[test]
fn manifest_keeps_control_bindings_from_editor_meta() {
    let mut project = state();
    project
        .entity_meta
        .get_mut("7")
        .expect("meta de la entidad 7")
        .as_object_mut()
        .expect("meta es objeto")
        .insert(
            "controlBindings".into(),
            json!({
                "keyboard_mouse": { "W": { "name": "walk", "source": "let x = 1;" } },
                "gamepad": {}
            }),
        );
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &project,
        project_type: "3D",
        game_style: "third-person",
    });
    let controls = &manifest["scenes"][0]["entities"][0]["controls"];
    assert_eq!(controls["keyboard_mouse"]["W"]["name"], json!("walk"));
}

#[test]
fn resources_use_engine_asset_and_ready_models() {
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &state(),
        project_type: "3D",
        game_style: "third-person",
    });
    let models = manifest["resources"]["models"].as_array().unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0]["id"], json!("model_hero"));
    assert_eq!(
        models[0]["asset"],
        json!("imported/models/model_hero.raiasset")
    );
    assert_eq!(models[0]["importer_version"], json!(4));
}

#[test]
fn globalized_model_keeps_global_routing_on_save() {
    // `model_tree` es exclusivo de la escena 2, pero el usuario lo globalizó:
    // debe guardarse como global (sin scene_id) y con el override `global`.
    let scenes = vec![
        json!({ "id": 1, "entities": [], "player": null }),
        json!({
            "id": 2,
            "entities": [{ "model_id": "model_tree" }],
            "player": null
        }),
    ];
    let engine_models = json!([
        {
            "model_id": "model_tree",
            "asset": "imported/models/model_tree.raiasset",
            "global": true
        },
    ]);

    let models = build_resources_models(Some(&engine_models), &[], &scenes, &state());
    let tree = models
        .iter()
        .find(|entry| entry["id"] == json!("model_tree"))
        .expect("falta model_tree");

    assert_eq!(tree["asset"], json!("imported/models/model_tree.raiasset"));
    assert!(tree.get("scene_id").is_none());
    assert_eq!(tree["global"], json!(true));
}

#[test]
fn resources_route_models_per_scene_and_promote_shared() {
    // Multi-escena: `model_hero` compartido (→ global), `model_tree`
    // exclusivo de la escena 2 (→ per-scene), `model_npc` usado por
    // blueprint (→ global aunque solo lo referencie la escena 1).
    let scenes = vec![
        json!({
            "id": 1,
            "entities": [
                { "model_id": "model_hero" },
                { "model_id": "model_npc" }
            ],
            "player": null
        }),
        json!({
            "id": 2,
            "entities": [
                { "model_id": "model_hero" },
                { "model_id": "model_tree" }
            ],
            "player": { "model_id": "model_tree" }
        }),
    ];
    let engine_models = json!([
        { "model_id": "model_hero", "asset": "imported/models/model_hero.raiasset" },
        { "model_id": "model_tree", "asset": "imported/models/model_tree.raiasset" },
        { "model_id": "model_npc", "asset": "imported/models/model_npc.raiasset" },
    ]);
    let mut project_state = state();
    project_state.blueprints = vec![json!({ "model_id": "model_npc" })];

    let models = build_resources_models(Some(&engine_models), &[], &scenes, &project_state);

    let find = |id: &str| {
        models
            .iter()
            .find(|entry| entry["id"] == json!(id))
            .unwrap_or_else(|| panic!("falta el recurso {id}"))
            .clone()
    };

    let hero = find("model_hero");
    assert_eq!(hero["asset"], json!("imported/models/model_hero.raiasset"));
    assert!(hero.get("scene_id").is_none());

    let tree = find("model_tree");
    assert_eq!(tree["asset"], json!("scene-2/assets/model_tree.raiasset"));
    assert_eq!(tree["scene_id"], json!(2));

    let npc = find("model_npc");
    assert_eq!(npc["asset"], json!("imported/models/model_npc.raiasset"));
    assert!(npc.get("scene_id").is_none());
}

#[test]
fn resources_keep_single_scene_project_global() {
    // Proyecto de una sola escena: todo global (compatible con saves antiguos).
    let scenes = vec![json!({
        "id": 1,
        "entities": [{ "model_id": "model_hero" }],
        "player": null
    })];
    let engine_models = json!([
        { "model_id": "model_hero", "asset": "imported/models/model_hero.raiasset" },
    ]);
    let models = build_resources_models(Some(&engine_models), &[], &scenes, &state());
    assert_eq!(models.len(), 1);
    assert_eq!(
        models[0]["asset"],
        json!("imported/models/model_hero.raiasset")
    );
    assert!(models[0].get("scene_id").is_none());
}

#[test]
fn two_d_blueprints_pass_through_unchanged() {
    let blueprint = json!({
        "id": "bp_1",
        "name": "Hero",
        "category": "character",
        "kind": "character",
        "path": "C:/sprites/hero.png",
        "scale": [1.0, 1.0, 1.0]
    });
    let state = ProjectState {
        project_type: Some("2D".into()),
        game_style: Some("top-down".into()),
        scenes: vec![json!({ "id": 1, "name": "Nivel" })],
        active_scene_id: Some(1),
        blueprints: vec![blueprint.clone()],
        ..ProjectState::default()
    };
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &json!({}),
        state: &state,
        project_type: "2D",
        game_style: "top-down",
    });
    assert_eq!(manifest["blueprints"], json!([blueprint]));
}

#[test]
fn two_d_entities_are_normalized() {
    let engine = json!({
        "world": { "world_width": 100.0, "world_height": 100.0, "world_depth": 0.0,
                   "grid_visible": true, "grid_cell_size": 32.0, "gravity": 0.0,
                   "target_fps": 60 },
        "entities": [{
            "id": 3,
            "name": "Hero",
            "kind": "character",
            "path": "C:/sprites/hero.png",
            "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "physics_enabled": true,
            "control_bindings": { "keyboard_mouse": {} }
        }],
        "sprites": [],
        "models": [],
        "sounds": [],
        "backgrounds": []
    });
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine,
        state: &ProjectState {
            project_type: Some("2D".into()),
            game_style: Some("top-down".into()),
            ..ProjectState::default()
        },
        project_type: "2D",
        game_style: "top-down",
    });
    let entity = &manifest["scenes"][0]["entities"][0];
    assert_eq!(entity["model"], json!("C:/sprites/hero.png"));
    assert_eq!(entity["category"], json!("character"));
    assert_eq!(entity["colision"], json!(true));
    assert_eq!(entity["controls"]["keyboard_mouse"], json!({}));
    assert!(manifest.get("resources").is_none());
}

#[test]
fn demo_entities_never_reach_the_manifest() {
    let mut scene = engine_scene();
    let demo_paths = [
        "[EditorBox]",
        "[Ball]",
        "[MatComparison]",
        "[MatVal]",
        "[MatValLabel]",
        "[ParticleDemoLabel]",
        "[InteractDemo]",
        "[InteractDemoLabel]",
        "[DemoInvisibleWall]",
        "[DemoTriggerWall]",
    ];
    let mut entities = Vec::new();
    for (index, path) in demo_paths.iter().enumerate() {
        entities.push(json!({
            "id": 100 + index,
            "name": path,
            "model": path,
            "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
        }));
    }
    entities.push(json!({
        "id": 200,
        "name": "Roca",
        "model": "model_rock",
        "position": [1.0, 0.0, 2.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
    }));
    scene["entities"] = json!(entities);

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "first-person",
    });
    let saved = manifest["scenes"][0]["entities"].as_array().unwrap();
    assert_eq!(
        saved.len(),
        1,
        "solo la entidad del usuario debe persistirse"
    );
    assert_eq!(saved[0]["model"], json!("model_rock"));
}

#[test]
fn user_command_box_persists_but_demo_editor_box_is_excluded() {
    let mut scene = engine_scene();
    scene["entities"] = json!([
        {
            "id": 10,
            "name": "Mi caja",
            "category": "object",
            "model": "[Box]",
            "position": [3.0, 1.0, -2.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [2.0, 3.0, 4.0],
            "physics": { "enabled": true, "type": "static" }
        },
        {
            "id": 11,
            "name": "Caja demo plantilla",
            "model": "[EditorBox]",
            "position": [0.0, 0.0, 0.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0]
        },
        {
            "id": 12,
            "name": "Probe usuario",
            "category": "object",
            "model": "[ReflectionProbe]",
            "position": [5.0, 2.0, 1.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [24.0, 24.0, 24.0]
        }
    ]);

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "first-person",
    });
    let saved = manifest["scenes"][0]["entities"].as_array().unwrap();
    assert_eq!(
        saved.len(),
        2,
        "la caja de usuario y la sonda deben persistir"
    );
    assert_eq!(saved[0]["model"], json!("[Box]"));
    assert_eq!(saved[0]["name"], json!("Mi caja"));
    assert_eq!(saved[0]["position"], json!([3.0, 1.0, -2.0]));
    assert_eq!(saved[0]["scale"], json!([2.0, 3.0, 4.0]));
    assert_eq!(saved[0]["physics"]["type"], json!("static"));
    assert_eq!(saved[1]["model"], json!("[ReflectionProbe]"));
}

#[test]
fn demo_raptor_with_visual_model_path_never_reaches_the_manifest() {
    // El snapshot real del raptor demo serializa `model` como la ruta del
    // GLB bundled (no el marcador `[InteractDemo]`): el strip por marcador
    // no lo veía y el raptor reaparecía al reabrir el proyecto. Un raptor
    // del usuario con el mismo mesh bundled sí debe persistirse.
    let mut scene = engine_scene();
    scene["entities"] = json!([
        {
            "id": 301,
            "name": "InteractDemo · Velociraptor",
            "category": "animal",
            "model": "C:/engine/Models/pbr_velociraptor_animated.glb",
            "model_id": rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID,
            "position": [8.0, 0.0, -4.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
            "interactable": { "tooltip_id": "demo_anim" }
        },
        {
            "id": 302,
            "name": "Mi Raptor",
            "category": "animal",
            "model": "C:/engine/Models/pbr_velociraptor_animated.glb",
            "model_id": rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID,
            "position": [2.0, 0.0, 3.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0]
        }
    ]);

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "first-person",
    });
    let saved = manifest["scenes"][0]["entities"].as_array().unwrap();
    assert_eq!(saved.len(), 1, "solo el raptor del usuario sobrevive");
    assert_eq!(saved[0]["name"], json!("Mi Raptor"));
}

#[test]
fn player_entity_is_preserved_verbatim_in_the_manifest() {
    // El jugador nunca es contenido demo: viaja en `player` (no en
    // `entities`) y su transform guardado (pies en mundo) se persiste
    // intacto, aunque su mesh sea el bundled por defecto.
    let bundled_id = rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_MODEL_ID;
    let half_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    let mut scene = engine_scene();
    scene["player"] = json!({
        "id": 9,
        "name": "Player",
        "category": "player",
        "model": "C:/engine/Models/player_demo_model.fbx",
        "model_id": bundled_id,
        "position": [-3.25, 0.0, 7.5],
        "rotation": [0.0, half_sqrt2, 0.0, half_sqrt2],
        "scale": [1.0, 1.0, 1.0],
        "colision": true
    });

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "first-person",
    });
    let player = &manifest["scenes"][0]["player"];
    assert_eq!(player["position"], json!([-3.25, 0.0, 7.5]));
    assert_eq!(
        player["rotation"],
        json!([0.0, half_sqrt2, 0.0, half_sqrt2])
    );
    assert_eq!(player["model_id"], json!(bundled_id));
}

#[test]
fn demo_particle_emitters_never_reach_the_manifest() {
    let mut scene = engine_scene();
    let mut emitters = Vec::new();
    for index in 0..5 {
        emitters.push(json!({
            "id": rai_engine_3d::particles::demo_emitter_id(index),
            "material": "fire",
            "position": [10.0, 0.35, -1.0 + index as f32 * 2.0],
        }));
    }
    // Id de usuario pero pose de la fila demo: también debe descartarse.
    emitters.push(json!({
        "id": 9000,
        "material": "fire",
        "position": [13.8, 0.35, -7.6],
    }));
    emitters.push(json!({
        "id": 9001,
        "material": "smoke",
        "position": [2.0, 0.5, 3.0],
    }));
    scene["world"]["particles"] = json!({
        "weather": { "kind": "rain", "intensity": 0.5, "fall_speed": 1.0, "wind_x": 0.0 },
        "emitters": emitters,
    });

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &scene,
        state: &state(),
        project_type: "3D",
        game_style: "first-person",
    });
    let particles = &manifest["scenes"][0]["world"]["particles"];
    let saved = particles["emitters"].as_array().unwrap();
    assert_eq!(
        saved.len(),
        1,
        "solo el emisor del usuario debe persistirse"
    );
    assert_eq!(saved[0]["id"], json!(9001));
    assert!(particles["weather"].is_object());
}

#[test]
fn demo_entities_in_inactive_scene_tabs_are_stripped() {
    let mut s = state();
    s.scenes.push(json!({
        "id": 2,
        "name": "Nivel 2",
        "world": { "worldWidth": 10 },
        "entities": [
            { "id": 1, "name": "Demo", "model": "[EditorBox]",
              "position": [0,0,0], "rotation": [0,0,0,1], "scale": [1,1,1] },
            { "id": 2, "name": "Roca", "model": "model_rock",
              "position": [0,0,0], "rotation": [0,0,0,1], "scale": [1,1,1] },
        ],
        "player": null,
        "sprites": [],
        "models": [],
    }));
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &s,
        project_type: "3D",
        game_style: "third-person",
    });
    let scenes = manifest["scenes"].as_array().unwrap();
    let scene2 = scenes.iter().find(|scene| scene["id"] == 2).unwrap();
    let saved = scene2["entities"].as_array().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["model"], json!("model_rock"));
}

#[test]
fn demo_interaction_tooltips_never_reach_the_manifest() {
    let mut s = state();
    s.interaction_tooltips = crate::editor::ui::sidebar_left::demo_tooltips();
    s.interaction_tooltips
        .push(json!({ "id": "my_tooltip", "name": "Custom" }));

    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene(),
        state: &s,
        project_type: "3D",
        game_style: "first-person",
    });
    let saved = manifest["interactionTooltips"].as_array().unwrap();
    assert_eq!(
        saved.len(),
        1,
        "solo el tooltip del usuario debe persistirse"
    );
    assert_eq!(saved[0]["id"], json!("my_tooltip"));
}

#[test]
fn global_player_life_is_saved_at_the_project_root() {
    let engine_scene = json!({ "player_life": { "max_health": 250.0 } });
    let state = ProjectState::default();
    let manifest = build_manifest(&ManifestInput {
        engine_scene: &engine_scene,
        state: &state,
        project_type: "3D",
        game_style: "fp",
    });
    assert_eq!(manifest["playerLife"]["max_health"], json!(250.0));
    assert!(manifest["scenes"][0].get("playerLife").is_none());
}

#[test]
fn non_active_scenes_are_written_with_their_engine_content() {
    let mut state = state();
    // Tabs as the editor creates them for scenes added after loading.
    state.scenes = vec![
        json!({ "id": 1, "name": "Intro" }),
        json!({ "id": 2, "name": "Level" }),
    ];
    state.active_scene_id = Some(2);
    let mut engine_scene = engine_scene();
    engine_scene["other_scenes"] = json!([{
        "id": 1,
        "name": "Intro",
        "world": { "worldWidth": 30.0, "worldHeight": 56.0, "gridCellSize": 1.0, "targetFps": 0.0 },
        "entities": [{ "id": 9, "name": "Ground", "category": "ground", "model": "[Ground]",
                       "position": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0] }],
        "player": null
    }]);
    let document = build_manifest(&ManifestInput {
        engine_scene: &engine_scene,
        state: &state,
        project_type: "3D",
        game_style: "third-person",
    });
    let intro = &document["scenes"][0];
    assert_eq!(intro["name"], "Intro");
    assert_eq!(intro["world"]["worldWidth"], 30.0);
    assert_eq!(intro["entities"][0]["name"], "Ground");
}

#[test]
fn an_untouched_scene_keeps_the_manifest_tab_and_fills_a_bare_one() {
    let captured = json!([
        { "id": 1, "untouched": true, "world": { "worldWidth": 30.0 }, "entities": [] },
        { "id": 2, "untouched": true, "world": { "worldWidth": 40.0 }, "entities": [] }
    ]);
    let mut state = state();
    state.scenes = vec![
        json!({ "id": 1, "name": "Loaded", "world": { "worldWidth": 99.0 }, "extra": true }),
        json!({ "id": 2, "name": "Bare" }),
        json!({ "id": 3, "name": "Active" }),
    ];
    state.active_scene_id = Some(3);
    let mut engine_scene = engine_scene();
    engine_scene["other_scenes"] = captured;
    let document = build_manifest(&ManifestInput {
        engine_scene: &engine_scene,
        state: &state,
        project_type: "3D",
        game_style: "third-person",
    });
    assert_eq!(document["scenes"][0]["world"]["worldWidth"], 99.0);
    assert_eq!(document["scenes"][0]["extra"], true);
    assert_eq!(document["scenes"][1]["world"]["worldWidth"], 40.0);
    assert!(document["scenes"][1].get("untouched").is_none());
}
