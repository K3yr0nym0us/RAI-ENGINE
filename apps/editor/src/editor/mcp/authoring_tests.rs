use super::*;
use crate::editor::cli::Cli;
use crate::editor::mcp::caps;

fn app() -> EditorApp {
    EditorApp::new(Cli::default())
}

#[test]
fn menu_screen_keeps_script_and_open_key() {
    let mut app = app();
    let created = run(
        &mut app,
        "create_screen",
        &json!({"scope":"menu","name":"Victory"}),
    )
    .unwrap();
    let id = created["id"].clone();
    run(
        &mut app,
        "update_screen",
        &json!({"id": id, "script":"fn on_ui_start() {}", "open_key":"f5"}),
    )
    .unwrap();
    let screen = app.ui_screens.menu.iter().find(|s| s.name == "Victory");
    let screen = screen.expect("screen");
    assert_eq!(screen.open_key, "F5");
    assert_eq!(screen.script_rhai, "fn on_ui_start() {}");
    run(&mut app, "delete_screen", &json!({"id": id})).unwrap();
    assert!(app.ui_screens.menu.iter().all(|s| s.name != "Victory"));
}

#[test]
fn tooltip_crud_reaches_project_state() {
    let mut app = app();
    let first = run(
        &mut app,
        "create_tooltip",
        &json!({"name":"Door","entity_id":4}),
    )
    .unwrap();
    let second = run(
        &mut app,
        "create_tooltip",
        &json!({"name":"Key","entity_id":4}),
    )
    .unwrap();
    assert_ne!(first["id"], second["id"]);
    run(
        &mut app,
        "update_tooltip",
        &json!({"id": first["id"], "key":"e", "max_distance": 2.5}),
    )
    .unwrap();
    let door = app
        .project_state
        .interaction_tooltips
        .iter()
        .find(|t| t["id"] == first["id"])
        .expect("tooltip");
    assert_eq!(door["name"], "Door");
    assert_eq!(door["key"], "E");
    assert_eq!(door["max_distance"], "2.5");
    run(&mut app, "delete_tooltip", &json!({"id": first["id"]})).unwrap();
    assert!(run(&mut app, "delete_tooltip", &json!({"id": first["id"]})).is_err());
}

#[test]
fn list_tooltips_filters_owner_and_reports_active_state() {
    let mut app = app();
    let before = app.project_state.interaction_tooltips.len();
    let door = run(
        &mut app,
        "create_tooltip",
        &json!({
            "name": "Door",
            "entity_id": 4,
            "action": "animation",
            "animation_id": "open",
            "max_distance": 2.5,
        }),
    )
    .unwrap();
    let _key = run(
        &mut app,
        "create_tooltip",
        &json!({"name": "Key", "entity_id": 5}),
    )
    .unwrap();
    app.project_state.entity_meta.insert(
        "4".into(),
        json!({"interactable": {"enabled": true, "tooltip_id": door["id"]}}),
    );

    let listed = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 4})).unwrap();
    let tooltips = listed["tooltips"].as_array().unwrap();
    assert_eq!(tooltips.len(), 1);
    let tooltip = &tooltips[0];
    assert_eq!(tooltip["id"], door["id"]);
    assert_eq!(tooltip["owner_entity_id"], 4);
    assert_eq!(tooltip["name"], "Door");
    assert_eq!(tooltip["action"], "animation");
    assert_eq!(tooltip["animation_id"], "open");
    assert_eq!(tooltip["max_distance"], "2.5");
    assert_eq!(tooltip["active"], true);

    let alias = run(
        &mut app,
        "list_tooltips",
        &json!({"entity_id": 4, "compact": true}),
    )
    .unwrap();
    assert_eq!(alias["tooltips"], listed["tooltips"]);
    let other = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 5})).unwrap();
    assert_eq!(other["tooltips"].as_array().unwrap().len(), 1);
    assert_eq!(other["tooltips"][0]["active"], false);

    app.project_state
        .entity_meta
        .get_mut("4")
        .expect("entity 4")["interactable"]["enabled"] = json!(false);
    let inactive = run(&mut app, "list_tooltips", &json!({"owner_entity_id": 4})).unwrap();
    assert_eq!(inactive["tooltips"][0]["active"], false);

    let all = run(&mut app, "list_tooltips", &json!({})).unwrap();
    assert_eq!(all["tooltips"].as_array().unwrap().len(), before + 2);
}

#[test]
fn actions_without_args_say_so() {
    let mut app = app();
    let err = run(&mut app, "list_screens", &json!({"compact": true})).unwrap_err();
    assert!(err.contains("list_screens takes no arguments"), "{err}");
    assert!(!err.contains("expected:"), "{err}");
}

#[test]
fn blueprint_update_and_delete_unlink_entities() {
    let mut app = app();
    app.project_state.blueprints = vec![json!({"id":"bp_1","name":"a"})];
    app.project_state
        .entity_meta
        .insert("4".into(), json!({"blueprintId":"bp_1"}));
    run(
        &mut app,
        "update_blueprint",
        &json!({"id":"bp_1","name":"b"}),
    )
    .unwrap();
    assert_eq!(app.project_state.blueprints[0]["name"], "b");
    run(&mut app, "delete_blueprint", &json!({"id":"bp_1"})).unwrap();
    assert!(app.project_state.blueprints.is_empty());
    assert!(
        app.project_state.entity_meta["4"]
            .get("blueprintId")
            .is_none()
    );
}

#[test]
fn generated_blueprints_are_listed_and_updated_through_mcp() {
    let mut app = app();
    app.worldgen.apply_engine_blueprints(&json!({
        "blueprints": [{
            "id": "worldgen:biome:forest:fir_tree_01:0",
            "name": "Fir Tree",
            "category": "environment",
            "colision": false,
            "physics_enabled": false,
            "physics_type": "static",
            "scale": [1.0, 1.0, 1.0],
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "worldgen": true
        }]
    }));
    let listed = run(&mut app, "list_blueprints", &json!({})).unwrap();
    assert!(listed["blueprints"].as_array().unwrap().iter().any(|bp| {
        bp["id"] == "worldgen:biome:forest:fir_tree_01:0" && bp["generated"] == true
    }));
    run(
        &mut app,
        "update_blueprint",
        &json!({
            "id": "worldgen:biome:forest:fir_tree_01:0",
            "name": "Pine",
            "scale": [2.0, 2.0, 2.0],
            "physics_enabled": true
        }),
    )
    .unwrap();
    let commands = app.pending_engine.borrow();
    let command = commands.last().expect("command");
    assert_eq!(command["cmd"], json!("update_blueprint"));
    assert_eq!(
        command["blueprint_id"],
        json!("worldgen:biome:forest:fir_tree_01:0")
    );
    assert_eq!(command["name"], json!("Pine"));
    assert_eq!(command["scale"], json!([2.0, 2.0, 2.0]));
    assert_eq!(command["physics_enabled"], json!(true));
    drop(commands);
    let entry = app
        .worldgen
        .find_engine_blueprint("worldgen:biome:forest:fir_tree_01:0")
        .expect("entry");
    assert_eq!(entry["name"], json!("Pine"));
    assert_eq!(entry["physics_enabled"], json!(true));
    assert_eq!(entry["colision"], json!(true));
}

#[test]
fn unknown_arguments_are_rejected() {
    let error = run(&mut app(), "create_screen", &json!({"scop":"menu"})).unwrap_err();
    assert!(error.contains("scop"));
}

#[test]
fn list_actions_cap_output_and_hint_truncation() {
    let mut app = app();
    app.project_state.interaction_tooltips.clear();
    for i in 0..(caps::DEFAULT_PAGE_LIMIT + 3) {
        app.project_state
            .interaction_tooltips
            .push(json!({"id": format!("tt_{i}"), "owner_entity_id": 4, "name": format!("T{i}")}));
    }
    let tooltips = run(&mut app, "list_tooltips", &json!({})).unwrap();
    assert_eq!(
        tooltips["tooltips"].as_array().unwrap().len(),
        caps::DEFAULT_PAGE_LIMIT
    );
    assert_eq!(tooltips["total"], json!(caps::DEFAULT_PAGE_LIMIT + 3));
    assert_eq!(tooltips["truncated"], true);
    assert_eq!(tooltips["hint"], caps::TRUNCATED_HINT);

    for i in 0..(caps::DEFAULT_PAGE_LIMIT + 2) {
        run(
            &mut app,
            "create_screen",
            &json!({"scope":"menu","name":format!("Screen_{i}")}),
        )
        .unwrap();
        app.project_state
            .blueprints
            .push(json!({"id": format!("bp_{i}"), "name": format!("BP_{i}")}));
    }
    let screens = run(&mut app, "list_screens", &json!({})).unwrap();
    assert_eq!(
        screens["menu"].as_array().unwrap().len(),
        caps::DEFAULT_PAGE_LIMIT
    );
    assert_eq!(screens["hint"], caps::TRUNCATED_HINT);
    let blueprints = run(&mut app, "list_blueprints", &json!({})).unwrap();
    assert_eq!(
        blueprints["blueprints"].as_array().unwrap().len(),
        caps::DEFAULT_PAGE_LIMIT
    );
    assert_eq!(blueprints["hint"], caps::TRUNCATED_HINT);
}
