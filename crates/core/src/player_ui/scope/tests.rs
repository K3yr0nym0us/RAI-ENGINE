use super::*;
use crate::player_ui::{belt_hud_elements, default_life_bar};

fn screen(id: &str, name: &str, scene_id: Option<u32>) -> PlayerUiScreenInfo {
    PlayerUiScreenInfo {
        id: id.to_string(),
        name: name.to_string(),
        script_rhai: String::new(),
        open_key: String::new(),
        open_sound: String::new(),
        back_sound: String::new(),
        scene_id,
    }
}

fn two_belts(scene: u32) -> (UiScopes, UiElements) {
    let mut scopes = UiScopes {
        scene,
        ..UiScopes::default()
    };
    let mut live = UiElements::default();
    for (id, start) in [("shared", 1), ("cave", 100)] {
        let (buttons, texts) = belt_hud_elements(start);
        live.buttons.insert(format!("belt:{id}"), buttons);
        live.text_boxes.insert(format!("belt:{id}"), texts);
    }
    scopes.set_catalog(
        "belt",
        &[
            screen("shared", "Belt", None),
            screen("cave", "Cave", Some(2)),
        ],
        &mut live,
    );
    (scopes, live)
}

#[test]
fn only_one_entry_per_slot_is_active_in_each_scene() {
    let mut all = Vec::new();
    activate(&mut all, 1, UiSlot::Belt, Some("a"));
    activate(&mut all, 1, UiSlot::Life, Some("l"));
    activate(&mut all, 2, UiSlot::Belt, Some("a"));
    activate(&mut all, 1, UiSlot::Belt, Some("b"));

    assert_eq!(selection_of(&all, 1).belt.as_deref(), Some("b"));
    assert_eq!(selection_of(&all, 1).life.as_deref(), Some("l"));
    assert_eq!(selection_of(&all, 2).belt.as_deref(), Some("a"));
    assert_eq!(selection_of(&all, 3), UiSelection::default());

    deactivate_elsewhere(&mut all, "a", Some(1));
    assert_eq!(selection_of(&all, 2).belt, None);
}

#[test]
fn only_inventory_menus_are_single_instance() {
    assert_eq!(UiSlot::of("menu", "inv_3"), Some(UiSlot::Inventory));
    assert_eq!(
        UiSlot::of("menu", "menu-inventory"),
        Some(UiSlot::Inventory)
    );
    // Renaming an inventory or naming another menu "Inventory" changes nothing.
    assert_eq!(UiSlot::of("menu", "inv_3"), Some(UiSlot::Inventory));
    assert_eq!(UiSlot::of("menu", "ui_4"), None);
    assert_eq!(UiSlot::of("belt", "ui_5"), Some(UiSlot::Belt));
}

#[test]
fn local_entries_wait_outside_their_scene_and_come_back() {
    let (mut scopes, mut live) = two_belts(1);
    let ids = live.ids();

    scopes.arrange(&mut live);
    assert!(!live.buttons.contains_key("belt:cave"));
    assert_eq!(scopes.all(&live).ids(), ids);

    scopes.set_scene(2);
    scopes.arrange(&mut live);
    assert!(live.buttons.contains_key("belt:cave"));
    assert_eq!(live.ids(), ids);
}

#[test]
fn only_the_active_belt_is_addressed_and_scripts_can_switch_it() {
    let (mut scopes, live) = two_belts(2);
    activate(&mut scopes.selections, 2, UiSlot::Belt, Some("shared"));
    scopes.restore_selection();
    assert_eq!(
        scopes.inactive_keys(live.buttons.keys()),
        HashSet::from(["belt:cave".to_string()])
    );

    scopes.current.belt = scopes.find_by_id(UiSlot::Belt, "cave");
    assert_eq!(
        scopes.inactive_keys(live.buttons.keys()),
        HashSet::from(["belt:shared".to_string()])
    );

    scopes.restore_selection();
    assert_eq!(scopes.current.belt.as_deref(), Some("shared"));
}

#[test]
fn deleting_an_entry_or_a_scene_deletes_its_content_everywhere() {
    let (mut scopes, mut live) = two_belts(1);
    activate(&mut scopes.selections, 2, UiSlot::Belt, Some("cave"));
    scopes.arrange(&mut live);

    scopes.drop_scene(2, &mut live);
    assert!(scopes.parked.ids().is_empty());
    assert!(scopes.selections.is_empty());
    assert_eq!(scopes.screens("belt").len(), 1);

    scopes.set_catalog("belt", &[], &mut live);
    assert!(scopes.all(&live).ids().is_empty());
}

#[test]
fn a_copy_is_independent_and_keeps_the_belt_labels_paired() {
    let (scopes, live) = two_belts(1);
    let mut next_id = 500;

    let copy = copy_content(&scopes.all(&live), "belt:shared", "belt:new", &mut next_id);

    assert!(copy.ids().is_disjoint(&live.ids()));
    assert_eq!(
        copy.buttons["belt:new"].len(),
        live.buttons["belt:shared"].len()
    );
    for button in &copy.buttons["belt:new"] {
        assert!(
            copy.text_boxes["belt:new"]
                .iter()
                .any(|text| text.id == button.id + 1)
        );
    }
}

#[test]
fn a_scene_menu_takes_over_a_shared_open_key_and_names_shadow_nothing() {
    let mut bag = screen("inv_1", "Inventory", None);
    bag.open_key = "TAB".into();
    let mut mine = screen("ui_2", "Pockets", Some(1));
    mine.open_key = "TAB".into();
    let same_name = screen("ui_3", "inventory", Some(1));

    let shown = visible_screens(&[bag.clone(), mine.clone()], 1);
    assert!(shown[0].open_key.is_empty());
    assert_eq!(shown[1].open_key, "TAB");

    // Two screens with the same display name both stay reachable by id.
    let ids: Vec<String> = visible_screens(&[bag, same_name], 1)
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, ["inv_1", "ui_3"]);
}

#[test]
fn life_bars_are_entries_too() {
    let mut scopes = UiScopes {
        scene: 1,
        ..UiScopes::default()
    };
    let mut live = UiElements::default();
    live.life_bars
        .insert("life:a".into(), vec![default_life_bar(1, 0, "life")]);
    scopes.set_catalog("life", &[screen("a", "Life bar", None)], &mut live);
    assert_eq!(scopes.inactive_keys(live.life_bars.keys()).len(), 1);

    scopes.current.life = Some("a".into());
    assert!(scopes.inactive_keys(live.life_bars.keys()).is_empty());
}
