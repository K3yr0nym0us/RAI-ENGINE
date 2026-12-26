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
fn locale_changed_updates_project_language_without_inventing_editor_translations() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());

    app.handle_engine_event(&json!({
        "event": "locale_changed",
        "activeLanguage": "es-MX",
        "formattingLocale": "es-MX",
        "epoch": 1,
    }));
    assert_eq!(app.project_state.i18n.default_language.to_string(), "es-MX");
    assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("es"));

    app.handle_engine_event(&json!({
        "event": "locale_changed",
        "activeLanguage": "ar",
        "formattingLocale": "ar-EG",
        "epoch": 2,
    }));
    assert_eq!(app.project_state.i18n.default_language.to_string(), "ar");
    assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("es"));

    app.handle_engine_event(&json!({
        "event": "locale_changed",
        "activeLanguage": "en-US",
        "formattingLocale": "en-US",
        "epoch": 3,
    }));
    assert_eq!(app.project_state.i18n.default_language.to_string(), "en-US");
    assert_eq!(app.cli.locale, crate::editor::cli::Locale::parse("en"));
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
fn project_load_probes_hud_list_without_entering_edit() {
    let mut app = EditorApp::new(Cli::default());
    let active_id = app
        .ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .expect("la app siembra una pantalla HUD activa")
        .id
        .clone();

    app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));

    // Probe: entrar/salir del modo edición en la misma cola, sin
    // abrir el editor HUD ni marcar su espejo.
    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
    assert_eq!(pending[0]["active"], true);
    assert_eq!(pending[0]["scope"], "player");
    assert_eq!(pending[0]["screen_id"], active_id);
    assert_eq!(pending[1]["cmd"], "set_player_ui_edit_mode");
    assert_eq!(pending[1]["active"], false);
    drop(pending);
    assert!(!app.hud_editor.open);
    assert!(!app.hud_editor.engine_edit_active);

    // La respuesta del motor (defaults de LifeBar + cinturón) pobla la
    // caché que leen los subs, sin edición activa del editor.
    app.handle_engine_event(&json!({
        "event": "player_ui_text_boxes_list",
        "scope": "player",
        "screen_id": active_id,
        "buttons": [{
            "id": 20,
            "key": "belt_1",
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
        }],
        "life_bars": [{
            "id": 12,
            "key": "life_bar",
            "fill_color": [0.2, 0.8, 0.2, 1.0],
            "round": 4.0,
            "background_color": [0.1, 0.1, 0.1, 0.9],
            "transparency_background": 1.0,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "border_color": [0.5, 0.5, 0.5, 1.0],
            "border_weight": 1.0,
            "font_size": 20.0,
            "max_health": 100.0,
            "current_health": 100.0,
            "transparency_fill": 1.0,
            "z_index": 0,
            "locked": false
        }],
    }));
    assert_eq!(app.hud_elements.scope, "player");
    assert_eq!(app.hud_elements.screen_id, active_id);
    assert!(
        app.hud_elements
            .items
            .iter()
            .any(|e| e.kind == crate::editor::hud_editor::HudElementKind::LifeBar)
    );
    assert!(
        app.hud_elements.items.iter().any(|e| e.kind
            == crate::editor::hud_editor::HudElementKind::Button
            && e.key == "belt_1")
    );
    assert!(!app.hud_editor.open);
}

#[test]
fn hud_probe_skips_while_editing_playing_or_without_active_screen() {
    let mut app = EditorApp::new(Cli::default());

    // Edición HUD en curso: el probe la cerraría; manda `begin_edit`.
    // (`ready` sí encola su `sync_ui_menus`, pero ningún probe.)
    app.hud_editor.engine_edit_active = true;
    app.handle_engine_event(&json!({ "event": "ready" }));
    assert!(
        app.pending_engine
            .borrow()
            .iter()
            .all(|cmd| cmd["cmd"] != "set_player_ui_edit_mode")
    );
    app.pending_engine.borrow_mut().clear();
    app.hud_editor.engine_edit_active = false;

    // En play tampoco se pide la lista de edición.
    app.preview_playing = true;
    app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));
    assert!(app.pending_engine.borrow().is_empty());
    app.preview_playing = false;

    // Sin pantalla HUD activa no hay lista que poblar.
    for screen in &mut app.ui_screens.player {
        screen.active = false;
    }
    app.handle_engine_event(&json!({ "event": "project_loaded_2d" }));
    assert!(app.pending_engine.borrow().is_empty());
}

#[test]
fn project_load_probes_after_the_edit_mirror_resets() {
    let mut app = EditorApp::new(Cli::default());
    let active_id = app
        .ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .expect("la app siembra una pantalla HUD activa")
        .id
        .clone();

    // Editando HUD al llegar la carga: el brazo apaga el espejo y el
    // probe posterior al match sí pide la lista de la activa.
    app.hud_editor.engine_edit_active = true;
    app.handle_engine_event(&json!({ "event": "project_loaded_3d" }));

    assert!(!app.hud_editor.engine_edit_active);
    let pending = app.pending_engine.borrow();
    assert!(
        pending.iter().any(|cmd| {
            cmd["cmd"] == "set_player_ui_edit_mode"
                && cmd["active"] == true
                && cmd["screen_id"] == active_id
        }),
        "pending: {pending:?}"
    );
}

#[test]
fn active_screen_changed_reprobes_the_new_active_screen() {
    let mut app = EditorApp::new(Cli::default());
    app.ui_screens
        .player
        .push(crate::editor::ui_screens::UiScreenEntry {
            id: "hud-2".to_string(),
            name: "HUD 2".to_string(),
            active: false,
            enabled: true,
            script_rhai: String::new(),
            open_key: String::new(),
        });

    app.handle_engine_event(&json!({
        "event": "player_ui_active_screen_changed",
        "screen_id": "hud-2",
    }));

    // Catálogo espejado y probe entrar/salir para la nueva activa:
    // sin él, la caché sigue con la pantalla anterior y los subs
    // «Life»/«Belt» dejan de listar.
    assert!(
        app.ui_screens
            .player
            .iter()
            .find(|screen| screen.id == "hud-2")
            .expect("pantalla 2")
            .active
    );
    let pending = app.pending_engine.borrow();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0]["cmd"], "set_player_ui_edit_mode");
    assert_eq!(pending[0]["active"], true);
    assert_eq!(pending[0]["screen_id"], "hud-2");
    assert_eq!(pending[1]["active"], false);
}

#[test]
fn menu_list_emission_keeps_active_player_belt_and_life_cached() {
    let mut app = EditorApp::new(Cli::default());
    let active_id = app
        .ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .expect("la app siembra una pantalla HUD activa")
        .id
        .clone();
    let menu_list = |app: &mut EditorApp| {
        app.handle_engine_event(&json!({
            "event": "player_ui_text_boxes_list",
            "scope": "menu",
            "screen_id": "menu-main",
            "buttons": [{
                "id": 30,
                "key": "menu_btn",
                "text": {"kind": "literal", "value": "Menu"},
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
            }],
        }));
    };

    // Solo lista de menú: la activa aún no tiene slot (caption honesto).
    menu_list(&mut app);
    assert_eq!(app.hud_elements.scope, "menu");
    assert!(crate::editor::hud_editor::active_player_hud_elements(&app).is_none());

    // Lista de la Player activa con cinturón + barra de vida.
    app.handle_engine_event(&json!({
        "event": "player_ui_text_boxes_list",
        "scope": "player",
        "screen_id": active_id,
        "buttons": [{
            "id": 20,
            "key": "belt_1",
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
        }],
        "life_bars": [{
            "id": 12,
            "key": "life_bar",
            "fill_color": [0.2, 0.8, 0.2, 1.0],
            "round": 4.0,
            "background_color": [0.1, 0.1, 0.1, 0.9],
            "transparency_background": 1.0,
            "text_color": [1.0, 1.0, 1.0, 1.0],
            "transparency_text": 1.0,
            "border_color": [0.5, 0.5, 0.5, 1.0],
            "border_weight": 1.0,
            "font_size": 20.0,
            "max_health": 100.0,
            "current_health": 100.0,
            "transparency_fill": 1.0,
            "z_index": 0,
            "locked": false
        }],
    }));

    // Editar el menú emite SU lista y sobrescribe la última emisión…
    menu_list(&mut app);
    assert_eq!(app.hud_elements.scope, "menu");
    assert_eq!(app.hud_elements.screen_id, "menu-main");

    // …pero el slot de la Player activa sigue listando cinturón y vida.
    let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
        .expect("el menú en edición no expulsa la lista de la activa");
    assert_eq!(resolved.screen_id, active_id);
    assert!(
        resolved.items.iter().any(
            |e| e.kind == crate::editor::hud_editor::HudElementKind::Button && e.key == "belt_1"
        )
    );
    assert!(
        resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        })
    );
}

#[test]
fn active_screen_switch_resolves_the_new_screens_cached_list() {
    let mut app = EditorApp::new(Cli::default());
    let first_id = app
        .ui_screens
        .player
        .iter()
        .find(|screen| screen.active)
        .expect("la app siembra una pantalla HUD activa")
        .id
        .clone();
    app.ui_screens
        .player
        .push(crate::editor::ui_screens::UiScreenEntry {
            id: "hud-2".to_string(),
            name: "HUD 2".to_string(),
            active: false,
            enabled: true,
            script_rhai: String::new(),
            open_key: String::new(),
        });
    let life_list = |app: &mut EditorApp, screen_id: &str, id: u32| {
        app.handle_engine_event(&json!({
            "event": "player_ui_text_boxes_list",
            "scope": "player",
            "screen_id": screen_id,
            "life_bars": [{
                "id": id,
                "key": "life_bar",
                "fill_color": [0.2, 0.8, 0.2, 1.0],
                "round": 4.0,
                "background_color": [0.1, 0.1, 0.1, 0.9],
                "transparency_background": 1.0,
                "text_color": [1.0, 1.0, 1.0, 1.0],
                "transparency_text": 1.0,
                "border_color": [0.5, 0.5, 0.5, 1.0],
                "border_weight": 1.0,
                "font_size": 20.0,
                "max_health": 100.0,
                "current_health": 100.0,
                "transparency_fill": 1.0,
                "z_index": 0,
                "locked": false
            }],
        }));
    };
    life_list(&mut app, &first_id, 12);
    life_list(&mut app, "hud-2", 99);

    // Con hud-2 aún inactiva, la resolución sigue siendo la primera.
    let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
        .expect("lista de la primera pantalla activa");
    assert_eq!(resolved.screen_id, first_id);

    // El motor confirma el cambio de activa: resuelve la SEGUNDA
    // pantalla desde su slot (antes de que llegue el probe).
    app.handle_engine_event(&json!({
        "event": "player_ui_active_screen_changed",
        "screen_id": "hud-2",
    }));
    let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
        .expect("lista cacheada de la nueva activa");
    assert_eq!(resolved.screen_id, "hud-2");
    assert!(
        resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 99
        })
    );
    assert!(
        !resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        })
    );

    // Volver a la primera restaura SU slot, sin emisión nueva.
    app.handle_engine_event(&json!({
        "event": "player_ui_active_screen_changed",
        "screen_id": first_id,
    }));
    let resolved = crate::editor::hud_editor::active_player_hud_elements(&app)
        .expect("slot de la primera pantalla conservado");
    assert_eq!(resolved.screen_id, first_id);
    assert!(
        resolved.items.iter().any(|e| {
            e.kind == crate::editor::hud_editor::HudElementKind::LifeBar && e.id == 12
        })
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
