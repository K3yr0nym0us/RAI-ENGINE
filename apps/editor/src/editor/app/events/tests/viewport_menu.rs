use super::super::super::*;
use serde_json::json;

fn app_with_scripted_entity() -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.entity_meta.insert(
        "1".to_string(),
        json!({
            "path": "[Box]",
            "box_shape": { "shape": "cube" },
            "scripts": [{ "id": "scr_a", "name": "a.rhai", "source": "" }],
        }),
    );
    app
}

#[test]
fn pasted_copies_keep_the_metadata_even_if_the_source_is_gone() {
    let mut app = app_with_scripted_entity();
    app.handle_engine_event(&json!({ "event": "entities_copied", "ids": [1] }));
    app.project_state.entity_meta.clear();
    app.handle_engine_event(&json!({
        "event": "entities_pasted", "pairs": [[1, 9]], "from_clipboard": true
    }));
    let meta = app.project_state.entity_meta_for(9).expect("meta");
    assert_eq!(meta["scripts"][0]["name"], "a.rhai");
    assert_eq!(meta["box_shape"]["shape"], "cube");
}

#[test]
fn merge_backups_keep_the_source_metadata() {
    let mut app = app_with_scripted_entity();
    app.handle_engine_event(&json!({
        "event": "merge_backups_created", "pairs": [[1, 7]]
    }));
    let meta = app.project_state.entity_meta_for(7).expect("meta");
    assert_eq!(meta["scripts"][0]["name"], "a.rhai");
    assert_eq!(meta["box_shape"]["shape"], "cube");
}

#[test]
fn merged_entity_inherits_metadata_without_the_source_geometry() {
    let mut app = app_with_scripted_entity();
    app.handle_engine_event(&json!({ "event": "entity_removed", "id": 1, "kind": "model" }));
    app.handle_engine_event(&json!({
        "event": "entities_pasted", "pairs": [[1, 9]], "from_clipboard": false
    }));
    let meta = app.project_state.entity_meta_for(9).expect("meta");
    assert_eq!(meta["scripts"][0]["name"], "a.rhai");
    assert!(meta.get("box_shape").is_none());
    assert_eq!(meta["path"], "[Merged]");
}

#[test]
fn merged_entities_carry_the_merged_marker() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    // Sources without metadata still yield the marker.
    app.handle_engine_event(&json!({
        "event": "entities_pasted", "pairs": [[1, 9]], "from_clipboard": false
    }));
    assert_eq!(
        app.project_state.entity_meta_for(9).expect("meta")["path"],
        "[Merged]"
    );
    app.handle_engine_event(&json!({
        "event": "entity_selected", "id": 9, "name": "Merged",
        "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0], "physics_enabled": true, "physics_type": "static",
        "is_npc": false, "interactable_enabled": false
    }));
    let mut props = std::mem::take(&mut app.entity_properties);
    props.refresh(&app);
    assert!(!props.is_sun);
}

#[test]
fn right_clicked_target_opens_its_properties() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.open_entity_properties(9);
    assert_eq!(app.pending_properties, Some(9));
    app.handle_engine_event(&json!({
        "event": "entity_selected", "id": 9, "name": "Box",
        "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0], "physics_enabled": true, "physics_type": "static",
        "is_npc": false, "interactable_enabled": false
    }));
    assert!(app.entity_properties.open);
}

#[test]
fn blueprint_stores_the_captured_geometry() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state
        .blueprints
        .push(json!({ "id": "bp_1", "name": "Box_blueprint" }));
    app.handle_engine_event(&json!({
        "event": "blueprint_geometry", "blueprint_id": "bp_1",
        "box_shape": { "shape": "torus", "color": [1.0, 0.0, 0.0, 1.0] },
        "colision": false
    }));
    let blueprint = &app.project_state.blueprints[0];
    assert_eq!(blueprint["model"], "[Box]");
    assert_eq!(blueprint["box_shape"]["shape"], "torus");
    assert_eq!(blueprint["colision"], false);
    crate::editor::blueprint_inheritance::ensure_instance_meta(&mut app, 4, "bp_1");
    let meta = app.project_state.entity_meta_for(4).expect("meta");
    assert_eq!(meta["path"], "[Box]");
    assert!(meta.get("visualModelPath").is_none());
}

#[test]
fn sun_visibility_follows_the_engine() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.handle_engine_event(&json!({ "event": "sun_visibility", "hidden": true }));
    assert!(app.world.sun_hidden);
    app.handle_engine_event(&json!({ "event": "sun_visibility", "hidden": false }));
    assert!(!app.world.sun_hidden);
}

#[test]
fn a_sculpted_figure_loses_its_figure_meta() {
    let mut app = app_with_scripted_entity();
    app.handle_engine_event(&json!({ "event": "object_sculpted", "id": 1, "sculpted": true }));
    let meta = app.project_state.entity_meta_for(1).expect("meta");
    assert!(meta.get("box_shape").is_none());
    assert_eq!(meta["path"], "[Merged]");
    assert_eq!(meta["scripts"][0]["name"], "a.rhai");
}
