use super::actions::begin_entity_placement_command;
use super::state::Section;
use super::*;

#[test]
fn section_toggles_open_and_closed() {
    let mut state = SidebarLeftState::default();

    state.toggle_section(Section::Scenes);
    assert_eq!(state.open_section, Some(Section::Scenes));

    state.toggle_section(Section::Scenes);
    assert_eq!(state.open_section, None);
}

#[test]
fn sub_accordion_toggles_open_and_closed() {
    let mut state = SidebarLeftState::default();

    state.toggle_sub("scenes_programming");
    assert_eq!(state.open_sub, Some("scenes_programming"));

    state.toggle_sub("scenes_programming");
    assert_eq!(state.open_sub, None);
}

#[test]
fn switching_section_resets_open_sub() {
    let mut state = SidebarLeftState::default();

    state.toggle_section(Section::Scenes);
    state.toggle_sub("scenes_programming");
    state.toggle_section(Section::Camera);

    assert_eq!(state.open_section, Some(Section::Camera));
    assert_eq!(state.open_sub, None);
}

#[test]
fn assistant_keys_open_the_documented_sections() {
    let mut state = SidebarLeftState::default();

    assert!(state.open_section_key("scenes"));
    assert_eq!(state.open_section, Some(Section::Scenes));

    assert!(state.open_section_key("herramientas"));
    assert_eq!(state.open_section, Some(Section::Tools));

    assert!(!state.open_section_key("shell"));
    assert_eq!(state.open_section, Some(Section::Tools));
}

#[test]
fn assistant_entities_key_opens_the_create_entity_modal() {
    let mut state = SidebarLeftState::default();

    assert!(state.open_section_key("entities"));
    assert!(state.create_entity_open);
    assert_eq!(state.open_section, None);
}

#[test]
fn create_entity_uses_one_shot_ghost_placement() {
    let cmd = begin_entity_placement_command(EntityKind::Character, "model_hero".into());

    assert_eq!(cmd["cmd"], "set_active_tool");
    assert_eq!(cmd["tool"], "quick_build_place");
    assert_eq!(cmd["preview_path"], "model_hero");
    assert_eq!(cmd["preview_kind"], "model");
    assert_eq!(cmd["preview_entity_category"], "character");
    assert_eq!(cmd["preview_spawn_kind"], "character");
    assert_eq!(cmd["preview_place_once"], true);
}

#[test]
fn each_entity_kind_keeps_its_spawn_kind_and_category() {
    let cases = [
        (EntityKind::Character, "character", "character"),
        (EntityKind::Environment, "scenario", "environment"),
        (EntityKind::Object, "model", "object"),
        (EntityKind::Weapon, "model", "weapon"),
        (EntityKind::Projectile, "projectile", "projectile"),
        (EntityKind::Animal, "model", "animal"),
        (EntityKind::Creature, "model", "creature"),
    ];
    for (kind, spawn_kind, category) in cases {
        let cmd = begin_entity_placement_command(kind, "asset".into());
        assert_eq!(cmd["preview_spawn_kind"], spawn_kind);
        assert_eq!(cmd["preview_entity_category"], category);
    }
}
