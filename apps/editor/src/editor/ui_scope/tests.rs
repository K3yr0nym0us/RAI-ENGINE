use serde_json::json;

use super::*;

fn app_in_scene(scene: u64) -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.scenes.apply_event(&json!({
        "event": "editor_scenes_updated",
        "active_scene_id": scene,
        "scenes": [{ "id": 1, "name": "One" }, { "id": 2, "name": "Two" }],
    }));
    app.ui_screens = UiScreenLists::default();
    app
}

fn entry(id: &str, name: &str, scene_id: Option<u32>) -> UiScreenEntry {
    UiScreenEntry {
        id: id.into(),
        name: name.into(),
        enabled: true,
        scene_id,
        ..UiScreenEntry::default()
    }
}

#[test]
fn a_local_screen_is_listed_only_in_its_scene_until_globalized() {
    let mut app = app_in_scene(1);
    app.ui_screens.menu = vec![entry("ui_1", "Pause", Some(1))];
    app.scenes.active_scene_id = 2;
    assert!(app.shown_ui_screens().menu.is_empty());

    app.scenes.active_scene_id = 1;
    set_scope(
        &mut app,
        &UiScopeDraft {
            target: UiTarget::Screen("ui_1".into()),
            name: "Pause".into(),
            global: true,
        },
    );
    app.scenes.active_scene_id = 2;
    assert_eq!(app.shown_ui_screens().menu.len(), 1);

    set_scope(
        &mut app,
        &UiScopeDraft {
            target: UiTarget::Screen("ui_1".into()),
            name: "Pause".into(),
            global: false,
        },
    );
    assert_eq!(app.ui_screens.menu[0].scene_id, Some(2));
}

#[test]
fn a_duplicate_is_local_unnamed_key_free_and_independent() {
    let mut app = app_in_scene(2);
    let mut bag = entry("ui_1", "Inventory", None);
    bag.open_key = "TAB".into();
    bag.script_rhai = "fn on_ui_start() {}".into();
    app.ui_screens.menu = vec![bag.clone()];

    let first = duplicate_screen(&mut app, "ui_1").unwrap();
    let second = duplicate_screen(&mut app, "ui_1").unwrap();

    assert_ne!(first, second);
    assert_eq!(app.ui_screens.menu[0], bag, "the original is untouched");
    let copy = &app.ui_screens.menu[1];
    assert_eq!(copy.name, "Inventory (copy)");
    assert_eq!(app.ui_screens.menu[2].name, "Inventory (copy) 2");
    assert_eq!(copy.scene_id, Some(2));
    assert!(copy.open_key.is_empty());
    assert_eq!(copy.script_rhai, bag.script_rhai);
}

#[test]
fn a_deleted_scene_takes_its_screens_with_it() {
    let mut app = app_in_scene(1);
    app.ui_screens.player = vec![entry("ui_1", "HUD", None), entry("ui_2", "Cave", Some(2))];
    app.scenes.apply_event(&json!({
        "event": "editor_scenes_updated",
        "scenes": [{ "id": 1, "name": "One" }],
    }));

    app.prune_ui_screens();

    assert_eq!(app.ui_screens.player.len(), 1);
}

#[test]
fn undoing_a_duplicate_removes_its_entry() {
    let mut app = app_in_scene(1);
    let id = {
        app.ui_screens.player = vec![entry("ui_1", "HUD", None)];
        duplicate_screen(&mut app, "ui_1").unwrap()
    };

    apply_screen_copy_changed(&mut app, &json!({ "kind": "player", "screen_id": id }));

    assert_eq!(app.ui_screens.player.len(), 1);
}
