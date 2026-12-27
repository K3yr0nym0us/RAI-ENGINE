use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::resolve::{
    load_project_from_extract_dir, resolve_build_payload_dir, resolve_project_root,
};

fn manifest_dir(tag: &str, manifest: Value) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rai-load-2d-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create manifest test directory");
    let bytes = rai_engine_core::save_format::encode(&manifest).expect("encode manifest");
    std::fs::write(dir.join("manifest.json"), bytes).expect("write manifest test file");
    dir
}

fn build_root_dir(tag: &str, build_json: Value, with_payload_manifest: bool) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rai-build-2d-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(dir.join("game")).expect("create build test directory");
    std::fs::write(
        dir.join("build.json"),
        serde_json::to_string_pretty(&build_json).expect("build.json válido"),
    )
    .expect("write build test file");
    if with_payload_manifest {
        std::fs::write(dir.join("game").join("manifest.json"), b"RAISAVE\0")
            .expect("write payload manifest");
    }
    dir
}

#[test]
fn build_root_resolves_its_payload_dir() {
    let dir = build_root_dir(
        "match",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "game" }),
        true,
    );
    assert_eq!(
        resolve_build_payload_dir(&dir, "2D"),
        Some(dir.join("game")),
        "la raíz de build debe desembalar a su payload"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn build_root_rejects_wrong_engine_traversal_and_missing_payload() {
    let wrong_engine = build_root_dir(
        "engine",
        json!({ "formatVersion": 1, "engine": "3D", "payload": "game" }),
        true,
    );
    assert_eq!(resolve_build_payload_dir(&wrong_engine, "2D"), None);

    let traversal = build_root_dir(
        "traversal",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "../fuera" }),
        true,
    );
    assert_eq!(resolve_build_payload_dir(&traversal, "2D"), None);

    let missing = build_root_dir(
        "missing",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "game" }),
        false,
    );
    assert_eq!(resolve_build_payload_dir(&missing, "2D"), None);

    for dir in [wrong_engine, traversal, missing] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn plain_extract_dir_passes_through_unchanged() {
    let dir = manifest_dir(
        "plain",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
        }),
    );
    assert_eq!(resolve_project_root(&dir.to_string_lossy(), "2D"), dir);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn project_loader_rejects_the_legacy_json_manifest() {
    let dir = manifest_dir(
        "legacy",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
        }),
    );
    std::fs::write(dir.join("manifest.json"), b"{\"type\":\"2D\"}")
        .expect("write legacy json manifest");
    let error = load_project_from_extract_dir(&dir.to_string_lossy())
        .expect_err("el manifiesto JSON anterior debe rechazarse");
    assert!(error.contains("JSON anterior"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn embedded_demo_loads_without_legacy_compatibility() {
    let dir = crate::engine2d::bundled_demo::ensure_bundled_demo_2d_extract_dir()
        .expect("extract embedded demo");
    let project = load_project_from_extract_dir(&dir.to_string_lossy())
        .expect("embedded demo must load with the clean contract");

    assert_eq!(project.r#type, "2D");
    assert_eq!(project.i18n.default_language.to_string(), "en");
    assert_eq!(project.i18n.fallback_language.to_string(), "en");
}

#[test]
fn project_loader_rejects_legacy_or_missing_i18n_manifests() {
    let valid = manifest_dir(
        "valid",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": {
                "defaultLanguage": "en",
                "fallbackLanguage": "en",
                "catalogPaths": []
            }
        }),
    );
    assert!(load_project_from_extract_dir(&valid.to_string_lossy()).is_ok());
    let _ = std::fs::remove_dir_all(valid);

    for (tag, manifest) in [
        (
            "version",
            json!({
                "type": "2D",
                "gameStyle": "platformer",
                "version": 1,
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        ),
        (
            "language",
            json!({
                "type": "2D",
                "gameStyle": "platformer",
                "language": "es",
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        ),
        (
            "missing",
            json!({ "type": "2D", "gameStyle": "platformer" }),
        ),
        (
            "null",
            json!({ "type": "2D", "gameStyle": "platformer", "i18n": null }),
        ),
    ] {
        let dir = manifest_dir(tag, manifest);
        assert!(
            load_project_from_extract_dir(&dir.to_string_lossy()).is_err(),
            "el manifiesto {tag} debe rechazarse"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn embedded_demo_manifest_has_real_player_with_controls() {
    let bytes = include_bytes!("../../assets/DEMO_2d.save");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).expect("zip");
    let mut manifest_bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut archive.by_name("manifest.json").expect("manifest"),
        &mut manifest_bytes,
    )
    .expect("read");
    let manifest: serde_json::Value =
        rai_engine_core::save_format::decode_value(&manifest_bytes).expect("decode");

    let scene = &manifest["scenes"][0];
    let player = &scene["player"];
    assert!(
        player.is_object(),
        "demo scene must have a real player object"
    );
    assert_eq!(player["name"], "Player");
    assert_eq!(player["kind"], "character");
    assert_eq!(player["path"], "hud-images/packpjmovements.png");

    let km = &player["control_bindings"]["keyboard_mouse"];
    assert!(km.get("A").is_some(), "missing A binding");
    assert!(km.get("D").is_some(), "missing D binding");
    assert!(km.get("E").is_some(), "missing E binding");
    assert!(km.get("SPACE").is_some(), "missing SPACE binding");
    let gp = &player["control_bindings"]["gamepad"];
    assert!(gp.get("D-LEFT").is_some(), "missing D-LEFT binding");

    let entities = scene["entities"].as_array().expect("entities array");
    assert!(
        !entities.iter().any(|e| e["id"] == player["id"]),
        "player must not be duplicated inside entities"
    );
}

#[test]
fn legacy_character_entity_is_promoted_to_player() {
    let project: super::manifest::ProjectSaveData = serde_json::from_value(json!({
        "type": "2D",
        "gameStyle": "side",
        "activeSceneId": 1,
        "scenes": [{
            "id": 1,
            "name": "Escena 1",
            "world": {
                "worldWidth": 50.0, "worldHeight": 30.0, "gridVisible": true,
                "gridCellSize": 1.0, "gravity": 15.0, "targetFps": 60.0
            },
            "entities": [
                {
                    "id": 7, "name": "Hero", "kind": "character",
                    "path": "hud-images/hero.png",
                    "position": [1.0, 2.0, 0.0], "rotation": [0.0,0.0,0.0,1.0],
                    "scale": [1.0,1.0,1.0], "physics_enabled": true, "physics_type": "kinematic",
                    "control_bindings": {
                        "keyboard_mouse": { "A": {"name":"a","source":"fn on_keep(e,c){}"} },
                        "gamepad": { "D-LEFT": {"name":"gp","source":"fn on_press(e,c){}"} }
                    }
                },
                {
                    "id": 8, "name": "Floor", "kind": "scenario",
                    "path": "hud-images/floor.png",
                    "position": [0.0,0.0,0.0], "rotation": [0.0,0.0,0.0,1.0], "scale": [1.0,1.0,1.0]
                }
            ],
            "camera2d": { "x": 0.0, "y": 0.0, "halfH": 3.5 },
            "sprites": []
        }]
    }))
    .expect("project");

    let view = super::import::pick_active_save_view(&project).expect("view");
    let player = view
        .player
        .expect("legacy single character must be promoted");
    assert_eq!(player.id, 7);
    assert_eq!(player.name.as_deref(), Some("Hero"));
    assert!(
        view.entities.iter().all(|e| e.id != 7),
        "player removed from entities"
    );
    assert!(
        view.entities.iter().any(|e| e.id == 8),
        "non-player entity kept"
    );
}

#[test]
fn scene_snapshot_roundtrip_preserves_player() {
    let snapshot = crate::engine2d::ipc::SaveSceneSnapshotPayload {
        other_scenes: Vec::new(),
        world: crate::engine2d::ipc::SaveWorldSnapshot {
            world_width: 100.0,
            world_height: 50.0,
            world_depth: 0.0,
            grid_visible: true,
            grid_cell_size: 1.0,
            gravity: 15.0,
            target_fps: 60,
        },
        background_path: None,
        entities: vec![],
        player: Some(crate::engine2d::ipc::SaveEntitySnapshot {
            id: 42,
            name: Some("Player".to_string()),
            kind: "character".to_string(),
            path: "hud-images/packpjmovements.png".to_string(),
            position: [1.0, 2.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            physics_enabled: Some(true),
            physics_type: Some("kinematic".to_string()),
            points: None,
            animations: None,
            scripts: None,
            control_bindings: Some(rai_engine_core::ipc::ControlBindingsData {
                keyboard_mouse: std::collections::HashMap::from([
                    (
                        "A".to_string(),
                        rai_engine_core::ipc::ControlScriptData {
                            name: "a".to_string(),
                            source: "fn on_keep(e,c){}".to_string(),
                        },
                    ),
                    (
                        "D".to_string(),
                        rai_engine_core::ipc::ControlScriptData {
                            name: "d".to_string(),
                            source: "fn on_keep(e,c){}".to_string(),
                        },
                    ),
                    (
                        "E".to_string(),
                        rai_engine_core::ipc::ControlScriptData {
                            name: "e".to_string(),
                            source: "fn on_press(e,c){}".to_string(),
                        },
                    ),
                    (
                        "SPACE".to_string(),
                        rai_engine_core::ipc::ControlScriptData {
                            name: "space".to_string(),
                            source: "fn on_press(e,c){}".to_string(),
                        },
                    ),
                ]),
                gamepad: std::collections::HashMap::from([(
                    "D-LEFT".to_string(),
                    rai_engine_core::ipc::ControlScriptData {
                        name: "gp".to_string(),
                        source: "fn on_press(e,c){}".to_string(),
                    },
                )]),
            }),
            visual_model_path: None,
            projectile: None,
            hardness: 0,
        }),
        player_transform: None,
        camera2d: None,
        sprites: vec![],
        models: vec![],
        sounds: vec![],
        backgrounds: vec![],
        fonts: vec![],
        hud_images: vec![],
        player_ui_text_boxes: vec![],
        player_ui_buttons: vec![],
        player_ui_images: vec![],
        player_ui_objects: vec![],
        player_ui_text_inputs: vec![],
        player_ui_ranges: vec![],
        player_ui_selects: vec![],
        player_ui_radios: vec![],
        player_ui_life_bars: vec![],
        player_ui_element_scopes: vec![],
        player_life: None,
    };

    let scene = super::scene_store::saved_scene_from_snapshot_payload(&snapshot, 1, "Escena 1");
    assert!(scene.player.is_some());
    let p = scene.player.unwrap();
    assert_eq!(p.name.as_deref(), Some("Player"));
    let bindings = p.control_bindings.unwrap();
    assert!(bindings.keyboard_mouse.contains_key("A"));
    assert!(bindings.keyboard_mouse.contains_key("D"));
    assert!(bindings.keyboard_mouse.contains_key("E"));
    assert!(bindings.keyboard_mouse.contains_key("SPACE"));
    assert!(bindings.gamepad.contains_key("D-LEFT"));
}
