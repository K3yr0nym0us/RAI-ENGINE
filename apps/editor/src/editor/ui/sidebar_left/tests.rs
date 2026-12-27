use super::actions::{apply_action, begin_entity_placement_command};
use super::helpers::{belt_first_slot_id, belt_removal_ids};
use super::state::Section;
use super::*;
use crate::editor::app::EditorApp;
use serde_json::json;

#[test]
fn activating_a_screen_reprobes_its_hud_list() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.ui_screens
        .player
        .push(crate::editor::ui_screens::UiScreenEntry {
            id: "hud-2".to_string(),
            name: "HUD 2".to_string(),
            active: false,
            enabled: true,
            script_rhai: String::new(),
            open_key: String::new(),
            scene_id: None,
        });

    apply_action(
        &mut app,
        LeftAction::SetActiveUiScreen(Some("hud-2".to_string())),
    );

    // Tras activar, la lista de la nueva pantalla se repide (probe):
    // sin él, la caché sigue con la anterior y «Life»/«Belt» no listan.
    let pending = app.pending_engine.borrow();
    assert!(
        pending.iter().any(|cmd| {
            cmd["cmd"] == "set_player_ui_edit_mode"
                && cmd["active"] == true
                && cmd["screen_id"] == "hud-2"
        }),
        "pending: {pending:?}"
    );
}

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

/// Lista HUD mínima de un cinturón de plantilla (ids entrelazados
/// botón/texto, como `belt_hud_elements`) más señuelos: un texto «1»
/// ajeno y un botón que no es casilla.
fn belt_test_items() -> Vec<crate::editor::hud_editor::HudElement> {
    let mut buttons = Vec::new();
    let mut boxes = Vec::new();
    for number in (1..=rai_engine_core::player_ui::BELT_SLOT_COUNT).rev() {
        let button_id = 100 + 2 * (number as u32 - 1);
        buttons.push(json!({
            "id": button_id,
            "key": format!("belt_{number}"),
            "text": {"kind": "literal", "value": ""},
            "shape_type": "rect",
            "round": 4.0,
            "background_color": [0.1, 0.1, 0.1, 0.9],
            "transparency_background": 1.0,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "font_size": 20.0,
            "padding_x": 8.0,
            "padding_y": 8.0,
            "border_color": [0.5, 0.5, 0.5, 1.0],
            "border_weight": 1.0,
            "z_index": 0,
            "locked": false
        }));
        boxes.push(json!({
            "id": button_id + 1,
            "font_path": "",
            "font_name": "",
            "text": {"kind": "literal", "value": number.to_string()},
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "font_size": 16.0,
            "z_index": 0,
            "locked": false
        }));
    }
    // Señuelos: texto «1» sin casilla adyacente y botón no-cinturón.
    boxes.push(json!({
        "id": 900,
        "font_path": "",
        "font_name": "",
        "text": {"kind": "literal", "value": "1"},
        "text_color": [1.0, 1.0, 1.0, 1.0],
        "font_size": 16.0,
        "z_index": 0,
        "locked": false
    }));
    buttons.push(json!({
        "id": 901,
        "key": "slot_1",
        "text": {"kind": "literal", "value": ""},
        "shape_type": "rect",
        "round": 4.0,
        "background_color": [0.1, 0.1, 0.1, 0.9],
        "transparency_background": 1.0,
        "text_color": [1.0, 1.0, 1.0, 1.0],
        "transparency_text": 1.0,
        "font_size": 20.0,
        "padding_x": 8.0,
        "padding_y": 8.0,
        "border_color": [0.5, 0.5, 0.5, 1.0],
        "border_weight": 1.0,
        "z_index": 0,
        "locked": false
    }));
    crate::editor::hud_editor::HudElements::from_event(&json!({
        "scope": "player",
        "screen_id": "hud-main",
        "boxes": boxes,
        "buttons": buttons,
    }))
    .items
}

#[test]
fn belt_group_resolves_first_slot_and_all_removal_ids() {
    use crate::editor::hud_editor::HudElementKind;
    let items = belt_test_items();

    assert_eq!(belt_slot_number("belt_1"), Some(1));
    assert_eq!(belt_slot_number("belt_9"), Some(9));
    assert_eq!(belt_slot_number("belt_10"), None);
    assert_eq!(belt_slot_number("slot_1"), None);

    // Primera casilla por número, no por orden de lista (viene al revés).
    assert_eq!(belt_first_slot_id(&items), Some(100));

    // Botón + texto-número por casilla ascendente; sin señuelos.
    let mut expected = Vec::new();
    for number in 1..=rai_engine_core::player_ui::BELT_SLOT_COUNT as u32 {
        let button_id = 100 + 2 * (number - 1);
        expected.push((HudElementKind::Button, button_id));
        expected.push((HudElementKind::Text, button_id + 1));
    }
    assert_eq!(belt_removal_ids(&items), expected);
}

#[test]
fn belt_group_is_absent_without_slots() {
    assert_eq!(belt_first_slot_id(&[]), None);
    assert!(belt_removal_ids(&[]).is_empty());
    assert!(!belt_group_active(&[]));
}

#[test]
fn belt_group_active_derives_from_slots_and_number_texts() {
    use crate::editor::hud_editor::HudElementKind;
    let mut items = belt_test_items();
    // Recién parseado: casillas visibles (sin campo = visible) y numeros
    // con alfa 1 ⇒ grupo activado.
    assert!(belt_group_active(&items));

    // Una casilla oculta ⇒ mixto ⇒ apagado.
    {
        let slot = items
            .iter_mut()
            .find(|e| e.kind == HudElementKind::Button && e.key == "belt_3")
            .expect("belt_3");
        slot.visible = false;
    }
    assert!(!belt_group_active(&items));
    {
        let slot = items
            .iter_mut()
            .find(|e| e.kind == HudElementKind::Button && e.key == "belt_3")
            .expect("belt_3");
        slot.visible = true;
    }
    assert!(belt_group_active(&items));

    // Un texto-número con alfa 0 ⇒ apagado aunque las casillas estén.
    {
        let text = items
            .iter_mut()
            .find(|e| e.kind == HudElementKind::Text && e.id == 103)
            .expect("texto belt_2");
        if let Some(color) = &mut text.text_color {
            color[3] = 0.0;
        }
    }
    assert!(!belt_group_active(&items));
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
