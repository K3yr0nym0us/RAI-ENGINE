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
    assert!(meta.get("box_shape").is_none() && meta.get("path").is_none());
}
