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
        scene_id,
        ..UiScreenEntry::default()
    }
}

fn draft(global: bool) -> UiScopeDraft {
    UiScopeDraft {
        id: "ui_1".into(),
        name: "Combat".into(),
        global,
    }
}

#[test]
fn a_local_entry_is_listed_only_in_its_scene_until_globalized() {
    let mut app = app_in_scene(1);
    app.ui_screens.belt = vec![entry("ui_1", "Combat", Some(1))];
    app.scenes.active_scene_id = 2;
    assert!(app.shown_ui_screens().belt.is_empty());

    app.scenes.active_scene_id = 1;
    set_scope(&mut app, &draft(true));
    app.activate_ui(UiSlot::Belt, Some("ui_1"));
    app.scenes.active_scene_id = 2;
    assert_eq!(app.shown_ui_screens().belt.len(), 1);
    app.activate_ui(UiSlot::Belt, Some("ui_1"));

    set_scope(&mut app, &draft(false));
    assert_eq!(app.ui_screens.belt[0].scene_id, Some(2));
    assert_eq!(app.ui_active(UiSlot::Belt).as_deref(), Some("ui_1"));
    app.scenes.active_scene_id = 1;
    assert_eq!(app.ui_active(UiSlot::Belt), None);
}

#[test]
fn activating_one_element_deactivates_the_other_of_its_type() {
    let mut app = app_in_scene(1);
    app.ui_screens.belt = vec![entry("ui_1", "A", None), entry("ui_2", "B", None)];
    app.ui_screens.life = vec![entry("ui_3", "Bar", None)];

    app.activate_ui(UiSlot::Belt, Some("ui_1"));
    app.activate_ui(UiSlot::Life, Some("ui_3"));
    app.activate_ui(UiSlot::Belt, Some("ui_2"));

    assert_eq!(app.ui_active(UiSlot::Belt).as_deref(), Some("ui_2"));
    assert_eq!(app.ui_active(UiSlot::Life).as_deref(), Some("ui_3"));
}

#[test]
fn deleting_the_active_element_leaves_none_active() {
    let mut app = app_in_scene(1);
    app.ui_screens.belt = vec![entry("ui_1", "A", None), entry("ui_2", "B", None)];
    app.activate_ui(UiSlot::Belt, Some("ui_1"));

    crate::editor::hud_editor::delete_screen(&mut app, "belt", "ui_1");
    app.prune_ui_screens();

    assert_eq!(app.ui_screens.belt.len(), 1);
    assert_eq!(app.ui_active(UiSlot::Belt), None);
}

#[test]
fn a_new_scene_starts_with_the_project_wide_choices() {
    let mut app = app_in_scene(1);
    app.ui_screens.belt = vec![entry("ui_1", "Shared", None)];
    app.ui_screens.life = vec![entry("ui_2", "Local", Some(1))];
    app.activate_ui(UiSlot::Belt, Some("ui_1"));
    app.activate_ui(UiSlot::Life, Some("ui_2"));

    app.prune_ui_screens();
    app.scenes.active_scene_id = 2;

    assert_eq!(app.ui_active(UiSlot::Belt).as_deref(), Some("ui_1"));
    assert_eq!(app.ui_active(UiSlot::Life), None);
}

#[test]
fn a_duplicate_is_local_inactive_key_free_and_independent() {
    let mut app = app_in_scene(2);
    let mut bag = entry("inv_1", "Inventory", None);
    bag.open_key = "TAB".into();
    bag.script_rhai = "fn on_ui_start() {}".into();
    bag.open_sound = "snd_open".into();
    bag.back_sound = "@none".into();
    app.ui_screens.menu = vec![bag.clone()];
    app.activate_ui(UiSlot::Inventory, Some("inv_1"));

    let first = duplicate_screen(&mut app, "inv_1").unwrap();
    let second = duplicate_screen(&mut app, "inv_1").unwrap();

    assert_ne!(first, second);
    assert!(first.starts_with("inv_"), "the copy stays an inventory");
    assert_eq!(app.ui_screens.menu[0], bag, "the original is untouched");
    let copy = &app.ui_screens.menu[1];
    assert_eq!(copy.name, "Inventory (copy)");
    assert_eq!(app.ui_screens.menu[2].name, "Inventory (copy) 2");
    assert_eq!(copy.scene_id, Some(2));
    assert!(copy.open_key.is_empty());
    assert_eq!(copy.script_rhai, bag.script_rhai);
    assert_eq!(copy.open_sound, bag.open_sound);
    assert_eq!(copy.back_sound, bag.back_sound);
    assert_eq!(app.ui_active(UiSlot::Inventory).as_deref(), Some("inv_1"));
    let _ = second;
}

#[test]
fn a_deleted_scene_takes_its_entries_with_it() {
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
    app.ui_screens.belt = vec![entry("ui_1", "A", None)];
    let id = duplicate_screen(&mut app, "ui_1").unwrap();

    apply_screen_copy_changed(&mut app, &json!({ "kind": "belt", "screen_id": id }));

    assert_eq!(app.ui_screens.belt.len(), 1);
}
