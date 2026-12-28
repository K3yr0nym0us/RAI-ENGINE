use serde_json::json;

use super::{delete, open, save};
use crate::editor::app::EditorApp;
use crate::editor::cli::Cli;

fn app() -> EditorApp {
    let mut app = EditorApp::new(Cli::default());
    app.project_state.blueprints = vec![json!({ "id": "bp", "sourceEntityId": 1 })];
    for id in ["1", "2", "3"] {
        app.project_state
            .entity_meta
            .insert(id.into(), json!({ "blueprintId": "bp" }));
    }
    app.project_state.entity_meta.insert(
        "3".into(),
        json!({ "blueprintId": "bp", "blueprintOverrides": { "scripts": true } }),
    );
    app
}

#[test]
fn blueprint_scripts_set_by_an_agent_are_editable_and_inherited() {
    let mut app = app();
    crate::editor::mcp::authoring::run(
        &mut app,
        "update_blueprint",
        &json!({ "id": "bp", "scripts": [{ "name": "a", "source": "1" }] }),
    )
    .expect("update");

    let script_id = app.project_state.blueprints[0]["scripts"][0]["id"]
        .as_str()
        .expect("script id")
        .to_string();
    assert!(script_id.starts_with("scr_"));
    for id in ["1", "2"] {
        assert_eq!(
            app.project_state.entity_meta[id]["scripts"][0]["id"],
            json!(script_id)
        );
        assert_eq!(
            app.project_state.entity_meta[id]["scripts"][0]["source"],
            "1"
        );
    }
    assert!(app.project_state.entity_meta["3"].get("scripts").is_none());
    assert!(app.blueprint_sync_commands.iter().any(|command| {
        command["cmd"] == "load_script"
            && command["id"] == 1
            && command["script_id"] == json!(script_id)
    }));

    open(&mut app, "bp");
    let draft = app.left_sidebar.blueprint_script.as_mut().expect("draft");
    assert_eq!((draft.name.as_str(), draft.source.as_str()), ("a", "1"));
    draft.name = "b".into();
    draft.source = "2".into();
    save(&mut app).expect("saved");
    // Renaming keeps the id: references to the script do not break.
    assert_eq!(
        app.project_state.blueprints[0]["scripts"],
        json!([{ "id": script_id, "name": "b", "source": "2" }])
    );
    let mut state = app.project_state.clone();
    app.collect_editor_state(&mut state);
    assert_eq!(state.blueprints[0]["scripts"][0]["name"], "b");

    delete(&mut app);
    assert_eq!(app.project_state.blueprints[0]["scripts"], json!([]));
}
