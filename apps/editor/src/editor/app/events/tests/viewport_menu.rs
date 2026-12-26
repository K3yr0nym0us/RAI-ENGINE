use super::super::super::*;
use serde_json::json;

fn app_with_scripted_entity() -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.entity_meta.insert(
        "1".to_string(),
        json!({
            "path": "[Box]",
            "box_shape": { "shape": "cube" },
            "scripts": [{ "name": "a.rhai", "source": "" }],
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
fn merged_entities_are_flagged_so_they_cannot_become_blueprints() {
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
    assert!(props.is_merged);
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
