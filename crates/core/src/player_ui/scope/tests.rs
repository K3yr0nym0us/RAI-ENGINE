use super::*;
use crate::player_ui::{belt_hud_elements, default_life_bar};

fn screen(id: &str, name: &str, scene_id: Option<u32>, active: bool) -> PlayerUiScreenInfo {
    PlayerUiScreenInfo {
        id: id.to_string(),
        name: name.to_string(),
        active,
        enabled: true,
        script_rhai: String::new(),
        open_key: String::new(),
        scene_id,
    }
}

fn life(id: u32, key: &str) -> PlayerUiLifeBar {
    default_life_bar(id, 0, key)
}

/// Scopes showing `scene` with the project HUD `hud` and a HUD local to scene 2.
fn two_scenes(scene: u32) -> UiScopes {
    let mut scopes = UiScopes {
        scene,
        ..UiScopes::default()
    };
    let mut live = UiElements::default();
    scopes.set_catalog(
        "player",
        &[
            screen("hud", "HUD", None, true),
            screen("cave", "Cave", Some(2), true),
        ],
        &mut live,
    );
    scopes
}

fn shown_bars(live: &UiElements, key: &str) -> Vec<u32> {
    let mut ids: Vec<u32> = live
        .life_bars
        .get(key)
        .into_iter()
        .flatten()
        .map(|bar| bar.id)
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn local_elements_wait_outside_their_scene_and_come_back() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "life"), life(2, "boss")]);
    scopes.keep_in_scene("player:hud", &[2]);

    scopes.scene = 3;
    scopes.arrange(&mut live, Some("player:hud"));
    assert_eq!(shown_bars(&live, "player:hud"), [1]);
    assert_eq!(shown_bars(&scopes.all(&live), "player:hud"), [1, 2]);

    scopes.scene = 1;
    scopes.arrange(&mut live, Some("player:hud"));
    assert_eq!(shown_bars(&live, "player:hud"), [1, 2]);
    assert_eq!(
        scopes.export(&scopes.all(&live)),
        [UiElementScope {
            id: 2,
            scene_id: Some(1)
        }]
    );
}

#[test]
fn a_pinned_element_is_drawn_on_the_hud_of_each_scene_and_saved_at_home() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "stamina")]);
    scopes.keep_in_scene("player:hud", &[1]);
    scopes.set_global(&[1], true, &live);

    scopes.scene = 2;
    scopes.arrange(&mut live, Some("player:cave"));
    assert_eq!(shown_bars(&live, "player:cave"), [1]);
    assert_eq!(shown_bars(&scopes.all(&live), "player:hud"), [1]);

    // Edited where it is seen, changed everywhere.
    live.life_bars.get_mut("player:cave").unwrap()[0].round = 12.0;
    scopes.scene = 1;
    scopes.arrange(&mut live, Some("player:hud"));
    assert_eq!(live.life_bars["player:hud"][0].round, 12.0);
}

#[test]
fn making_local_keeps_the_element_in_the_current_scene() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "stamina")]);
    scopes.set_global(&[1], true, &live);
    scopes.scene = 2;
    scopes.arrange(&mut live, Some("player:cave"));

    scopes.set_global(&[1], false, &live);
    scopes.arrange(&mut live, Some("player:cave"));
    assert_eq!(shown_bars(&live, "player:cave"), [1]);

    scopes.scene = 1;
    scopes.arrange(&mut live, Some("player:hud"));
    assert!(shown_bars(&live, "player:hud").is_empty());
}

#[test]
fn a_scene_belt_hides_the_whole_project_belt() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    let (mine, my_texts) = belt_hud_elements(1);
    let (shared, shared_texts) = belt_hud_elements(100);
    live.buttons
        .insert("player:hud".into(), [mine, shared].concat());
    live.text_boxes
        .insert("player:hud".into(), [my_texts, shared_texts].concat());
    let shared_ids: Vec<u32> = live
        .belt_ids("player:hud")
        .into_iter()
        .filter(|id| *id >= 100)
        .collect();
    let all_ids = live.ids();
    for id in &all_ids {
        if *id < 100 {
            scopes.elements.insert(*id, Some(1));
        }
    }
    scopes.set_global(&shared_ids, true, &live);

    scopes.arrange(&mut live, Some("player:hud"));
    assert!(live.ids().iter().all(|id| *id < 100));

    scopes.scene = 3;
    scopes.arrange(&mut live, Some("player:hud"));
    assert!(live.ids().iter().all(|id| *id >= 100));
    assert_eq!(scopes.all(&live).ids(), all_ids);
}

#[test]
fn deleting_a_screen_or_a_scene_deletes_its_content_everywhere() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "a"), life(2, "b")]);
    live.life_bars
        .insert("player:cave".into(), vec![life(3, "c")]);
    scopes.elements.insert(2, Some(2));
    scopes.arrange(&mut live, Some("player:hud"));

    scopes.drop_scene(2, &mut live);
    assert_eq!(scopes.all(&live).ids(), HashSet::from([1]));
    assert_eq!(scopes.player.as_ref().unwrap().len(), 1);

    scopes.set_catalog("player", &[], &mut live);
    assert!(scopes.all(&live).ids().is_empty());
}

#[test]
fn deleting_a_global_element_deletes_it_from_every_scene() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "stamina")]);
    scopes.set_global(&[1], true, &live);
    scopes.scene = 2;
    scopes.arrange(&mut live, Some("player:cave"));

    // Deleted where it is seen, which is not its own screen.
    live.life_bars.get_mut("player:cave").unwrap().clear();
    for (scene, hud) in [(1, "player:hud"), (2, "player:cave")] {
        scopes.scene = scene;
        scopes.arrange(&mut live, Some(hud));
        assert!(scopes.all(&live).ids().is_empty(), "scene {scene}");
    }
    assert!(scopes.export(&scopes.all(&live)).is_empty());
}

#[test]
fn a_screen_made_local_keeps_only_what_that_scene_sees() {
    let mut scopes = two_scenes(1);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "a"), life(2, "b")]);
    scopes.elements.insert(2, Some(2));
    scopes.arrange(&mut live, Some("player:hud"));

    let catalog = [screen("hud", "HUD", Some(1), true)];
    scopes.set_catalog("player", &catalog, &mut live);
    assert_eq!(scopes.all(&live).ids(), HashSet::from([1]));
}

#[test]
fn a_screen_copy_is_independent_and_keeps_the_belt_labels_paired() {
    let scopes = two_scenes(1);
    let mut live = UiElements::default();
    let (buttons, texts) = belt_hud_elements(1);
    let slots = buttons.len();
    live.buttons.insert("player:hud".into(), buttons);
    live.text_boxes.insert("player:hud".into(), texts);
    let mut next_id = 500;

    let copy = scopes.copy_screen(&live, "player:hud", "player:ui_9", &mut next_id);

    assert!(copy.ids().is_disjoint(&live.ids()));
    assert_eq!(copy.ids().len(), live.ids().len());
    assert_eq!(copy.buttons["player:ui_9"].len(), slots);
    assert_eq!(copy.belt_ids("player:ui_9").len(), live.ids().len());
}

#[test]
fn a_scene_screen_shadows_a_project_screen_by_name_and_open_key() {
    let mut bag = screen("g", "Inventory", None, false);
    bag.open_key = "TAB".into();
    let mut other = screen("o", "Bag", None, false);
    other.open_key = "B".into();
    let mut mine = screen("l", "Pockets", Some(1), false);
    mine.open_key = "TAB".into();
    let same_name = screen("n", "bag", Some(1), false);

    let shown = visible_screens(&[bag, other, mine, same_name], 1);

    let ids: Vec<&str> = shown.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["g", "l", "n"]);
    assert!(shown[0].open_key.is_empty());
    assert_eq!(shown[1].open_key, "TAB");
}

#[test]
fn each_scene_shows_its_own_hud_or_the_project_one() {
    let mut all = vec![
        screen("hud", "HUD", None, true),
        screen("cave", "Cave", Some(2), false),
    ];
    assert_eq!(effective_active(&all, 2).as_deref(), Some("hud"));

    activate_screen(&mut all, 2, Some("cave"));
    assert_eq!(effective_active(&all, 2).as_deref(), Some("cave"));
    assert_eq!(effective_active(&all, 1).as_deref(), Some("hud"));

    set_screen_scope(&mut all, "cave", None);
    assert_eq!(effective_active(&all, 1).as_deref(), Some("cave"));
}

#[test]
fn unique_keys_are_numbered() {
    let taken = HashSet::from(["life (copy)".to_string()]);
    assert_eq!(unique_key("life (copy)", &taken), "life (copy) 2");
    assert_eq!(unique_key("mana", &taken), "mana");
}

#[test]
fn a_restored_play_snapshot_does_not_rehome_a_pinned_element() {
    let mut scopes = two_scenes(2);
    let mut live = UiElements::default();
    live.life_bars
        .insert("player:hud".into(), vec![life(1, "stamina")]);
    scopes.elements.insert(1, None);
    scopes.arrange(&mut live, Some("player:cave"));
    let snapshot = live.clone();

    scopes.arrange(&mut live, Some("player:hud"));
    let restored = snapshot;

    assert_eq!(shown_bars(&scopes.all(&restored), "player:hud"), [1]);
}
