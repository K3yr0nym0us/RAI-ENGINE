use super::super::*;
use super::types::play_state_assignment;
use super::*;
use serde_json::json;

#[test]
fn play_state_assignment_only_applies_to_the_props_entity() {
    // Misma entidad reproduciendo: STOP visible con ese nombre.
    assert_eq!(
        play_state_assignment(7, Some(7), true, Some("Walk")),
        Some(Some("Walk".to_string()))
    );
    // Misma entidad parada: sin stop.
    assert_eq!(play_state_assignment(7, Some(7), false, None), Some(None));
    // Otra entidad: no tocar (su preview no hereda este inspector).
    assert_eq!(play_state_assignment(9, Some(7), true, Some("Run")), None);
    // Sin entidad en el inspector: no tocar.
    assert_eq!(play_state_assignment(7, None, true, Some("Walk")), None);
    // Nombre vacío en reproducción: sin stop fantasma.
    assert_eq!(
        play_state_assignment(7, Some(7), true, Some("")),
        Some(None)
    );
}

#[test]
fn a_footstep_command_updates_what_the_project_saves() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.apply_engine_command(
        &json!({ "cmd": "set_footstep_setting", "key": "stride", "value": 2.0 }),
    );
    assert_eq!(app.footstep_settings.stride, 2.0);
    assert_eq!(app.project_state.footsteps, app.footstep_settings);
    let mut saved = app.project_state.clone();
    app.collect_editor_state(&mut saved);
    assert_eq!(saved.footsteps.stride, 2.0);
}

#[test]
fn the_play_state_event_assigns_the_animation_id() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.handle_engine_event(&json!({
        "event": "entity_selected",
        "id": 9,
        "name": "Box",
        "position": [0.0, 0.0, 0.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
    }));
    app.handle_engine_event(&json!({
        "event": "entity_animation_play_state",
        "entity_id": 9,
        "playing": true,
        "animation_id": "anim_walk",
        "loop_": true,
    }));
    assert_eq!(
        app.entity_properties.playing_animation_id.as_deref(),
        Some("anim_walk")
    );
}

#[test]
fn game_language_and_editor_language_are_independent() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let editor = app.cli.locale;

    app.apply_engine_command(&json!({ "cmd": "set_language", "language": "ar" }));
    assert_eq!(app.project_state.i18n.default_language.to_string(), "ar");
    assert_eq!(app.cli.locale, editor);

    // A language change at runtime (scripts in play) is not authoring.
    app.handle_engine_event(&json!({
        "event": "locale_changed",
        "activeLanguage": "es-MX",
        "formattingLocale": "es-MX",
        "epoch": 1,
    }));
    assert_eq!(app.project_state.i18n.default_language.to_string(), "ar");
    assert_eq!(app.cli.locale, editor);
}

#[test]
fn right_click_on_hud_element_opens_its_mini_modal() {
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;

    app.handle_engine_event(&json!({
        "event": "player_ui_element_right_clicked",
        "element_kind": "button",
        "id": 7,
    }));

    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::Button, 7))
    );
    assert!(
        app.hud_editor
            .open_cards
            .contains(&(crate::editor::hud_editor::HudElementKind::Button, 7))
    );
    // Con la modal grande abierta, la mini abre conviviendo: la grande
    // NO se cierra (slots independientes).
    assert!(app.hud_editor.open);

    // Otro elemento: la mini cambia a ese.
    app.handle_engine_event(&json!({
        "event": "player_ui_element_right_clicked",
        "element_kind": "range",
        "id": 3,
    }));
    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::Range, 3))
    );

    // Barra de vida: abre su mini-modal como el resto de tipos.
    app.handle_engine_event(&json!({
        "event": "player_ui_element_right_clicked",
        "element_kind": "life_bar",
        "id": 4,
    }));
    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::LifeBar, 4))
    );

    // Tipo desconocido: sin cambios.
    app.handle_engine_event(&json!({
        "event": "player_ui_element_right_clicked",
        "element_kind": "nope",
        "id": 1,
    }));
    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::LifeBar, 4))
    );
}

#[test]
fn left_click_selection_only_retargets_an_open_mini_modal() {
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.open = true;

    // Sin mini abierta: el foco por clic izquierdo NO la abre (la
    // apertura sigue siendo el clic derecho) y la grande no se toca.
    app.handle_engine_event(&json!({
        "event": "player_ui_element_selected",
        "element_kind": "button",
        "id": 7,
    }));
    assert_eq!(app.hud_editor.mini_element, None);
    assert!(app.hud_editor.open);

    // Mini abierta por clic derecho: el clic izquierdo en otro elemento
    // cambia su contenido en vivo, sin cerrar ni reabrir la grande.
    app.hud_editor.mini_element = Some((crate::editor::hud_editor::HudElementKind::Button, 7));
    app.handle_engine_event(&json!({
        "event": "player_ui_element_selected",
        "element_kind": "range",
        "id": 3,
    }));
    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::Range, 3))
    );
    assert!(app.hud_editor.open);

    // Tipo desconocido: sin cambios.
    app.handle_engine_event(&json!({
        "event": "player_ui_element_selected",
        "element_kind": "nope",
        "id": 1,
    }));
    assert_eq!(
        app.hud_editor.mini_element,
        Some((crate::editor::hud_editor::HudElementKind::Range, 3))
    );
}

#[test]
fn placement_hint_follows_the_ghost_lifecycle() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    assert!(app.placement_hint.is_none());

    app.handle_engine_event(&json!({
        "event": "quick_build_ghost_ready",
        "path": "model_hero",
        "name": "Hero",
    }));
    assert!(app.placement_hint.is_some());

    app.handle_engine_event(&json!({ "event": "tool_cancelled" }));
    assert!(app.placement_hint.is_none());
}

#[test]
fn debug_metrics_parse_water_counters_when_present_and_default_to_zero() {
    let metrics = DebugMetrics::from_event(&json!({
        "event": "debug_metrics",
        "fps": 60.0,
        "frame_time_ms": 16.6,
        "draw_calls": 7,
        "physics_bodies": 2,
        "cpu_percent": 1.0,
        "water_cells": 12,
        "water_steps": 34,
        "water_mesh_vertices": 56,
        "water_mesh_indices": 78,
    }));
    assert_eq!(metrics.water_cells, 12);
    assert_eq!(metrics.water_steps, 34);
    assert_eq!(metrics.water_mesh_vertices, 56);
    assert_eq!(metrics.water_mesh_indices, 78);

    // Sin agua (2D o sin sistema): todo a cero, el overlay no pinta la fila.
    let dry = DebugMetrics::from_event(&json!({
        "event": "debug_metrics",
        "fps": 60.0,
        "frame_time_ms": 16.6,
        "draw_calls": 7,
        "physics_bodies": 2,
        "cpu_percent": 1.0,
    }));
    assert_eq!(dry.water_cells, 0);
    assert_eq!(dry.water_steps, 0);
    assert_eq!(dry.water_mesh_vertices, 0);
    assert_eq!(dry.water_mesh_indices, 0);
}

#[test]
fn project_load_2d_complete_resets_editor_state() {
    let mut app = EditorApp::new(Cli::default());
    app.hud_editor.engine_edit_active = true;
    app.pending_properties = Some(7);

    app.handle_engine_event(&json!({
        "event": "project_load_2d_complete",
    }));

    assert!(!app.hud_editor.engine_edit_active);
    assert_eq!(app.pending_properties, None);
}

#[test]
fn project_loaded_2d_reapplies_active_scene_script() {
    let mut app = EditorApp::new(Cli::default());
    app.scene_scripts.insert(1, "fn on_ready() {}".to_string());

    app.handle_engine_event(&json!({
        "event": "project_loaded_2d",
        "activeSceneId": 1
    }));

    let cmds = app.pending_engine.borrow();
    let sent = cmds
        .iter()
        .find(|cmd| cmd.get("cmd").and_then(Value::as_str) == Some("load_scene_visual_script"));
    let sent = sent.expect("load_scene_visual_script sent");
    assert_eq!(sent.get("scene_id").and_then(Value::as_u64), Some(1));
    assert_eq!(
        sent.get("source").and_then(Value::as_str),
        Some("fn on_ready() {}")
    );
}

#[test]
fn editor_scene_switched_reapplies_script_for_target_scene() {
    let mut app = EditorApp::new(Cli::default());
    app.scene_scripts.insert(2, "let x = 1;".to_string());

    app.handle_engine_event(&json!({
        "event": "editor_scene_switched",
        "active_scene_id": 2,
        "scenes": [{"id": 1, "name": "S1"}, {"id": 2, "name": "S2"}]
    }));

    let cmds = app.pending_engine.borrow();
    let sent = cmds
        .iter()
        .find(|cmd| cmd.get("cmd").and_then(Value::as_str) == Some("load_scene_visual_script"));
    let sent = sent.expect("load_scene_visual_script sent");
    assert_eq!(sent.get("scene_id").and_then(Value::as_u64), Some(2));
    assert_eq!(
        sent.get("source").and_then(Value::as_str),
        Some("let x = 1;")
    );
}

#[test]
fn scene_script_reapply_clears_when_scene_has_no_script() {
    let mut app = EditorApp::new(Cli::default());

    app.handle_engine_event(&json!({
        "event": "project_loaded_3d",
        "activeSceneId": 9
    }));

    let cmds = app.pending_engine.borrow();
    let sent = cmds
        .iter()
        .find(|cmd| cmd.get("cmd").and_then(Value::as_str) == Some("load_scene_visual_script"));
    let sent = sent.expect("load_scene_visual_script sent");
    assert_eq!(sent.get("scene_id").and_then(Value::as_u64), Some(9));
    assert_eq!(sent.get("source").and_then(Value::as_str), Some(""));
}

mod retarget;
mod viewport_menu;

#[test]
fn play_mode_neither_saves_nor_mirrors_the_running_game() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.status = EditorStatus::Ready;
    app.project_state.scenes = vec![json!({ "id": 1, "entities": [{ "id": 7 }] })];
    app.project_state.active_scene_id = Some(1);
    app.project_state
        .entity_meta
        .insert("7".to_string(), json!({ "name": "Key" }));

    app.preview_playing = true;
    assert!(!app.can_save());
    app.apply_world_snapshot(&json!({ "entities": [], "player": null }));
    assert!(app.project_state.entity_meta_for(7).is_some());
    assert_eq!(app.project_state.scenes[0]["entities"][0]["id"], 7);

    app.preview_playing = false;
    assert!(app.can_save());
}

#[test]
fn a_new_players_scripts_are_listed_once_and_deletions_stick() {
    let mut app = EditorApp::new(Cli::default());
    let script = serde_json::json!({ "id": "scr_fp_crouch", "name": "fp_crouch", "source": "x" });
    let scene = serde_json::json!({
        "player": {
            "id": 7,
            "name": "Player",
            "model": "[Player]",
            "controls": { "keyboard_mouse": { "CTRL": script }, "gamepad": {} },
            "scripts": [script],
        }
    });
    app.apply_world_snapshot(&scene);
    let meta = &app.project_state.entity_meta["7"];
    assert_eq!(meta["controlBindings"]["keyboard_mouse"]["CTRL"], script);
    assert_eq!(meta["scripts"][0], script);

    app.project_state.entity_meta.insert(
        "7".to_string(),
        serde_json::json!({ "controlBindings": { "keyboard_mouse": {}, "gamepad": {} } }),
    );
    app.apply_world_snapshot(&scene);
    let meta = &app.project_state.entity_meta["7"];
    assert_eq!(
        meta["controlBindings"]["keyboard_mouse"],
        serde_json::json!({})
    );
    assert!(meta.get("scripts").is_none());
}
