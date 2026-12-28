use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Cli;
use crate::editor::control_bindings::{self, ControlDeviceMode};
use crate::editor::hud_editor::HudElements;
use crate::editor::save::manifest::{ManifestInput, build_manifest};

fn app(project_type: &str) -> EditorApp {
    let mut app = EditorApp::new(Cli::parse_from([
        "rai_engine_editor",
        "--project-type",
        project_type,
    ]));
    app.project_state.active_scene_id = Some(1);
    app.project_state.scenes = vec![json!({
        "id": 1, "name": "Level",
        "entities": [{
            "id": 7, "name": "Door", "model": "door.glb", "category": "object",
            "scripts": [{ "id": "scr_old", "name": "old.rhai", "source": "old" }]
        }],
    })];
    app
}

fn run(app: &mut EditorApp, command: Value) {
    app.accept_agent_commands(&mut vec![command]);
}

/// The scene as the project would be written, from the engine's `entities`.
fn saved(app: &EditorApp, entities: Value) -> Value {
    let mut state = app.project_state.clone();
    app.collect_editor_state(&mut state);
    let scene = json!({ "entities": entities });
    build_manifest(&ManifestInput {
        state: &state,
        engine_scene: &scene,
        project_type: &app.project_type_string(&state),
        game_style: &app.game_style_string(&state),
    })
}

fn load(id: u64, script_id: &str, name: &str, source: &str) -> Value {
    json!({
        "cmd": "load_script", "id": id, "script_id": script_id,
        "name": name, "source": source
    })
}

#[test]
fn scripts_of_an_entity_without_meta_are_listed_and_saved() {
    for project_type in ["2D", "3D"] {
        let mut app = app(project_type);
        run(&mut app, load(7, "scr_open", "open.rhai", "not ( valid"));

        let meta = &app.project_state.entity_meta["7"];
        assert_eq!(meta["name"], "Door");
        assert_eq!(meta["path"], "door.glb");
        // Scripts the engine already had are kept beside the new one, and a
        // script that does not compile stays where the author can fix it.
        let expected = json!([
            { "id": "scr_old", "name": "old.rhai", "source": "old" },
            { "id": "scr_open", "name": "open.rhai", "source": "not ( valid" }
        ]);
        assert_eq!(meta["scripts"], expected);
        let manifest = saved(&app, json!([{ "id": 7, "name": "Door" }]));
        assert_eq!(manifest["scenes"][0]["entities"][0]["scripts"], expected);
    }
}

#[test]
fn removed_scripts_stay_removed_after_saving() {
    let mut app = app("3D");
    run(&mut app, json!({ "cmd": "unload_script", "id": 7 }));

    assert_eq!(app.project_state.entity_meta["7"]["scripts"], json!([]));
    let stale =
        json!([{ "id": 7, "scripts": [{ "id": "scr_old", "name": "old.rhai", "source": "old" }] }]);
    let manifest = saved(&app, stale);
    assert!(
        manifest["scenes"][0]["entities"][0]
            .get("scripts")
            .is_none()
    );

    run(&mut app, load(7, "scr_new", "new.rhai", "1"));
    let manifest = saved(&app, json!([{ "id": 7 }]));
    assert_eq!(
        manifest["scenes"][0]["entities"][0]["scripts"][0]["name"],
        "new.rhai"
    );
}

#[test]
fn control_bindings_reach_the_controls_window_and_the_save() {
    for project_type in ["2D", "3D"] {
        let mut app = app(project_type);
        run(
            &mut app,
            json!({ "cmd": "set_control_bindings", "id": 7, "bindings": {
                "keyboard_mouse": { "F": { "name": "fire", "source": "1" } }
            }}),
        );

        control_bindings::ensure_character(&mut app);
        assert_eq!(app.control_bindings.character_id, Some(7));
        let listed = control_bindings::bindings(&app, ControlDeviceMode::KeyboardMouse);
        assert_eq!(listed["F"], ("fire".to_string(), "1".to_string()));
        let manifest = saved(&app, json!([{ "id": 7 }]));
        assert_eq!(
            manifest["scenes"][0]["entities"][0]["controls"]["keyboard_mouse"]["F"]["source"],
            "1"
        );
    }
}

#[test]
fn scene_scripts_are_kept_for_any_scene() {
    let mut app = app("3D");
    app.project_state
        .scenes
        .push(json!({ "id": 2, "name": "Cave" }));
    app.left_sidebar.scene_script_open = Some(1);
    app.left_sidebar.scene_script_source = Some("template".into());
    crate::editor::script_editors::observe(
        &mut app,
        crate::editor::script_editors::ScriptKind::Scene,
    );
    for scene_id in [1, 2] {
        run(
            &mut app,
            json!({ "cmd": "load_scene_visual_script", "scene_id": scene_id, "source": "a" }),
        );
    }

    assert_eq!(app.scene_scripts[&2], "a");
    // The unedited window reloads instead of keeping the old text.
    assert_eq!(app.left_sidebar.scene_script_source, None);
    let manifest = saved(&app, json!([]));
    assert_eq!(manifest["scenes"][0]["sceneScriptRhai"], "a");
    assert_eq!(manifest["scenes"][1]["sceneScriptRhai"], "a");

    run(
        &mut app,
        json!({ "cmd": "load_scene_visual_script", "scene_id": 2, "source": "" }),
    );
    assert_eq!(saved(&app, json!([]))["scenes"][1]["sceneScriptRhai"], "");
}

#[test]
fn hud_element_scripts_refresh_the_editor_list() {
    let mut app = app("3D");
    let style = json!({
        "shape_type": "rect", "fill_color": [0.0, 0.0, 0.0, 1.0], "border_color": [0.0, 0.0, 0.0, 1.0], "text_color": [0.0, 0.0, 0.0, 1.0], "background_color": [0.0, 0.0, 0.0, 1.0], "round": 0.0, "font_size": 12.0,
        "padding_x": 1.0, "padding_y": 1.0, "border_weight": 0.0,
        "transparency_background": 1.0, "transparency_text": 1.0,
        "transparency_fill": 1.0
    });
    let entry = |id: u32| {
        let mut entry = style.clone();
        entry["id"] = json!(id);
        entry
    };
    app.hud_elements = HudElements::from_event(&json!({
        "scope": "player", "screen_id": "hud",
        "buttons": [entry(3)], "life_bars": [entry(4)]
    }));
    for (cmd, id) in [
        ("set_player_ui_button_script", 3),
        ("set_player_ui_life_bar_script", 4),
    ] {
        run(
            &mut app,
            json!({ "cmd": cmd, "scope": "player", "screen_id": "hud", "id": id, "source": cmd }),
        );
        let element = app.hud_elements.items.iter().find(|item| item.id == id);
        assert_eq!(element.expect("element").script_rhai, cmd);
    }
}

#[test]
fn one_off_executions_are_not_stored() {
    let mut app = app("3D");
    let scene_scripts_before = app.scene_scripts.clone();
    run(
        &mut app,
        json!({ "cmd": "eval_rhai_snippet", "source": "1" }),
    );
    run(
        &mut app,
        json!({ "cmd": "run_control_script", "id": 7, "control_key": "F", "name": "a", "source": "1" }),
    );

    assert!(app.project_state.entity_meta.is_empty());
    assert_eq!(app.scene_scripts, scene_scripts_before);
}

#[test]
fn a_restored_entity_keeps_the_scripts_of_the_command() {
    let mut app = app("3D");
    app.removed_entity_meta.insert(
        7,
        json!({ "scripts": [{ "id": "scr_a", "name": "a", "source": "1" }] }),
    );
    run(
        &mut app,
        json!({ "cmd": "apply_entity_restore", "id": 7,
            "scripts": [{ "id": "scr_a", "name": "a", "source": "2" }] }),
    );
    app.handle_engine_event(&json!({ "event": "entity_restored", "target_id": 7 }));

    assert_eq!(
        app.project_state.entity_meta["7"]["scripts"][0]["source"],
        "2"
    );
}
