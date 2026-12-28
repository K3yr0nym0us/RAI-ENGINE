use super::*;
use rai_engine_core::player_ui::scope::UiSlot;
use serde_json::json;

fn test_app() -> EditorApp {
    EditorApp::new(Cli::default())
}

#[test]
fn new_3d_project_seeds_demo_tooltips_even_with_session_extract_dir() {
    let cli = Cli {
        extract_dir: Some("C:/does-not-exist/rai-session".to_string()),
        ..Default::default()
    };
    let app = EditorApp::new(cli);
    let ids: Vec<_> = app
        .project_state
        .interaction_tooltips
        .iter()
        .filter_map(|tooltip| tooltip.get("id").and_then(serde_json::Value::as_str))
        .collect();
    assert_eq!(
        ids,
        [
            "demo_move",
            "demo_vanish",
            "demo_drop",
            "demo_hold",
            "demo_anim"
        ]
    );
}

#[test]
fn new_project_with_a_session_directory_uses_the_editor_language() {
    let app = EditorApp::new(Cli {
        extract_dir: Some("C:/does-not-exist/rai-session".to_string()),
        locale: crate::editor::cli::Locale::parse("es"),
        ..Default::default()
    });

    assert_eq!(app.project_state.i18n.default_language.to_string(), "es");
}

#[test]
fn a_new_project_starts_with_one_active_element_of_each_type() {
    let app = test_app();
    for slot in UiSlot::ALL {
        assert!(app.ui_active(slot).is_some(), "{slot:?}");
    }
    assert_eq!(app.ui_screens.belt.len(), 1);
    assert_eq!(app.ui_screens.life.len(), 1);
}

#[test]
fn new_3d_project_seeds_default_crosshair_hud_screen() {
    let app = test_app();
    assert_eq!(app.ui_screens.player.len(), 1);
    assert_eq!(
        app.ui_screens.player[0].id,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_ID
    );
    assert_eq!(
        app.ui_screens.player[0].name,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_PLAYER_UI_SCREEN_NAME
    );
    assert_eq!(
        app.ui_active(UiSlot::Hud).as_deref(),
        Some(app.ui_screens.player[0].id.as_str())
    );
}

#[test]
fn new_3d_project_seeds_settings_menu_screen() {
    let app = test_app();
    assert_eq!(app.ui_screens.menu.len(), 2);
    assert_eq!(
        app.ui_screens.menu[0].id,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID
    );
    assert_eq!(
        app.ui_screens.menu[0].name,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_NAME
    );
    assert_eq!(app.ui_screens.menu[0].open_key, "ESC");
    assert!(!app.ui_screens.menu[0].script_rhai.is_empty());
    assert!(app.ui_screens.menu[0].script_rhai.contains("on_ui_click"));
    // La pantalla de inventario por defecto se siembra tras la demo.
    assert_eq!(
        app.ui_screens.menu[1].id,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID
    );
    assert_eq!(
        app.ui_screens.menu[1].name,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_NAME
    );
    assert_eq!(app.ui_screens.menu[1].open_key, "TAB");
    assert_eq!(
        app.ui_screens.menu[1].script_rhai,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCRIPT
    );
}

#[test]
fn new_2d_project_seeds_default_hud_screen() {
    let app = EditorApp::new(Cli::parse_from([
        "rai_engine_editor",
        "--project-type",
        "2D",
    ]));
    assert_eq!(app.ui_screens.player.len(), 1);
    assert_eq!(
        app.ui_screens.player[0].id,
        rai_engine_core::editor_defaults::player_ui::DEFAULT_2D_PLAYER_UI_SCREEN_ID
    );
    assert_eq!(
        app.ui_active(UiSlot::Hud).as_deref(),
        Some(app.ui_screens.player[0].id.as_str())
    );
    // The same settings and inventory menus as 3D.
    let menus: Vec<(&str, &str)> = app
        .ui_screens
        .menu
        .iter()
        .map(|screen| (screen.id.as_str(), screen.open_key.as_str()))
        .collect();
    assert_eq!(
        menus,
        [
            (
                rai_engine_core::editor_defaults::player_ui::DEFAULT_3D_MENU_SCREEN_ID,
                "ESC"
            ),
            (
                rai_engine_core::editor_defaults::player_ui::DEFAULT_INVENTORY_MENU_SCREEN_ID,
                "TAB"
            ),
        ]
    );
}

#[test]
fn log_keeps_only_the_last_entries() {
    let mut app = test_app();
    for index in 0..(MAX_LOG_ENTRIES + 20) {
        app.push_log(format!("line {index}"), false);
    }
    assert_eq!(app.log.len(), MAX_LOG_ENTRIES);
    let expected = format!("line {}", MAX_LOG_ENTRIES + 19);
    assert_eq!(
        app.log.last().map(|entry| entry.text.as_str()),
        Some(expected.as_str())
    );
}

#[test]
fn disabled_layers_stay_in_history_and_come_back_when_checked() {
    let mut app = test_app();
    // Física arranca apagada.
    app.log_engine_event(&json!({
        "event": "physics_changed",
        "entity_id": 7,
        "enabled": true
    }));
    assert!(app.log.is_empty());
    assert_eq!(app.log_history.len(), 1);
    assert_eq!(
        app.log_history[0].layer,
        rai_engine_core::logging::LogLayer::Physics
    );

    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Physics, true);
    app.rebuild_log_view();
    assert_eq!(app.log.len(), 1);
    assert!(app.log[0].text.contains("Física activada"));

    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Physics, false);
    app.rebuild_log_view();
    assert!(app.log.is_empty());
    // Filtrar no borra el historial.
    assert_eq!(app.log_history.len(), 1);
}

#[test]
fn verbosity_rebuilds_from_history_and_errors_ignore_filters() {
    let mut app = test_app();
    app.push_log_line(
        "[Teclas] tecla 32",
        log::Level::Debug,
        rai_engine_core::logging::LogLayer::PlayKeys,
    );
    assert!(app.log.is_empty());
    assert_eq!(app.log_history.len(), 1);

    app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
    app.rebuild_log_view();
    assert_eq!(app.log.len(), 1);

    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Engine, false);
    app.push_log_line(
        "[Motor] fallo crítico",
        log::Level::Error,
        rai_engine_core::logging::LogLayer::Engine,
    );
    // El error se muestra aunque su capa esté apagada.
    assert_eq!(app.log.len(), 2);
    assert!(app.log[1].is_error);
}

#[test]
fn editor_logs_infer_their_layer_from_the_tag() {
    let mut app = test_app();
    app.push_log("[Recursos] «hero» cargado", false);
    assert_eq!(
        app.log_history[0].layer,
        rai_engine_core::logging::LogLayer::Assets
    );
    app.push_log("[Física] activada", false);
    assert_eq!(
        app.log_history[1].layer,
        rai_engine_core::logging::LogLayer::Physics
    );
}

#[test]
fn noisy_events_are_ignored() {
    let mut app = test_app();
    app.log_engine_event(&json!({ "event": "debug_metrics", "fps": 60 }));
    app.log_engine_event(&json!({ "event": "autosave_tick" }));
    app.log_engine_event(&json!({ "event": "player_ui_text_boxes_list" }));
    assert!(app.log.is_empty());
}

#[test]
fn scene_switch_blocked_asks_for_save_without_logging() {
    let mut app = test_app();
    let blocked = json!({
        "event": "editor_scene_switch_blocked",
        "active_scene_id": 1,
        "target_scene_id": 2,
        "reason": "unsaved_changes"
    });
    app.log_engine_event(&blocked);
    app.handle_engine_event(&blocked);
    assert!(app.scenes.switch_blocked_notice);
    assert!(app.log.is_empty());
    assert!(app.log_history.is_empty());
}

#[test]
fn high_frequency_events_stay_silent_with_debug_level() {
    let mut app = test_app();
    app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
    app.log_engine_event(&json!({ "event": "debug_metrics", "fps": 60 }));
    app.log_engine_event(&json!({ "event": "entity_hovered", "id": 1 }));
    app.log_engine_event(&json!({ "event": "autosave_tick" }));
    app.log_engine_event(&json!({
        "event": "model_clips_ready",
        "id": 1,
        "path": "model",
        "clips": [{ "name": "Walk", "duration_s": 1.0, "fps": 30.0 }]
    }));
    assert!(app.log.is_empty());
}

#[test]
fn entity_selected_logs_once_until_the_id_changes() {
    let mut app = test_app();
    app.log_verbosity = rai_engine_core::logging::LogVerbosity::Debug;
    let selected = json!({
        "event": "entity_selected",
        "id": 12,
        "name": "RefProbe_01",
        "position": [1.0, 2.0, 3.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [40.0, 40.0, 40.0],
        "physics_enabled": false,
        "physics_type": ""
    });
    app.log_engine_event(&selected);
    app.handle_engine_event(&selected);
    app.log_engine_event(&selected);
    assert_eq!(app.log.len(), 1);
    assert_eq!(app.log[0].text, "[Selección] RefProbe_01");
}

#[test]
fn load_2d_events_are_summarized_without_paths_and_duplicates() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "background_loaded",
        "path": "C:/tmp/background.png"
    }));
    for id in [1, 2, 3] {
        app.log_engine_event(&json!({
            "event": "scenario_loaded",
            "id": id,
            "name": "Escenario_03",
            "path": "C:/tmp/primer_plano.png",
            "img_width": 1400,
            "img_height": 110
        }));
    }
    app.log_engine_event(&json!({
        "event": "scenario_loaded",
        "id": 4,
        "name": "Escenario_02",
        "path": "C:/tmp/pack.png",
        "img_width": 1774,
        "img_height": 887
    }));
    app.log_engine_event(&json!({
        "event": "projectile_loaded",
        "id": 5,
        "path": "C:/tmp/projectile.png"
    }));
    assert_eq!(app.log.len(), 4);
    assert_eq!(app.log[0].text, "[Recursos] Fondo cargado");
    assert_eq!(app.log[1].text, "[2D] Escenario cargado «Escenario_03»");
    assert_eq!(app.log[2].text, "[2D] Escenario cargado «Escenario_02»");
    assert_eq!(app.log[3].text, "[2D] Proyectil cargado");
    assert!(!app.log.iter().any(|entry| entry.text.contains("C:/tmp")));

    // Una nueva carga vuelve a registrar los escenarios.
    app.log_engine_event(&json!({ "event": "project_loaded_2d" }));
    app.log_engine_event(&json!({
        "event": "scenario_loaded",
        "id": 6,
        "name": "Escenario_03",
        "path": "C:/tmp/primer_plano.png",
        "img_width": 1400,
        "img_height": 110
    }));
    assert_eq!(
        app.log.last().map(|entry| entry.text.as_str()),
        Some("[2D] Escenario cargado «Escenario_03»")
    );
}

#[test]
fn world_elements_are_summarized_during_scene_load() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "load_progress",
        "message": "Abriendo escena «Escena 1» (24 entidades)…"
    }));
    assert!(app.scene_loading);

    app.log_engine_event(&json!({
        "event": "sprite_loaded",
        "name": "AtaqueEspada",
        "path": "C:/tmp/attack.png"
    }));
    app.log_engine_event(&json!({
        "event": "scenario_loaded",
        "id": 1,
        "name": "Escenario_03",
        "path": "C:/tmp/scenario.png",
        "img_width": 10,
        "img_height": 10
    }));
    app.log_engine_event(&json!({ "event": "collider_created", "id": 2 }));
    app.log_engine_event(&json!({
        "event": "load_progress",
        "message": "Cargando elementos de demostración"
    }));

    // Solo el progreso de carga y el resumen; ni assets ni entidades.
    assert_eq!(app.log.len(), 2);
    assert_eq!(
        app.log[1].text,
        "[Carga] Cargando elementos de demostración"
    );

    app.log_engine_event(&json!({
        "event": "load_progress",
        "message": "Carga terminada — escena «Escena 1» (24 entidades)"
    }));
    assert!(!app.scene_loading);

    // Fuera de la carga, un asset manual vuelve a registrarse.
    app.log_engine_event(&json!({
        "event": "sprite_loaded",
        "name": "Manual",
        "path": "C:/tmp/manual.png"
    }));
    assert_eq!(
        app.log.last().map(|entry| entry.text.as_str()),
        Some("[Recursos] «Manual» cargado")
    );
}

#[test]
fn errors_are_always_logged_even_with_engine_layer_off() {
    let mut app = test_app();
    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Engine, false);
    app.log_engine_event(&json!({ "event": "error", "message": "boom" }));
    assert_eq!(app.log.len(), 1);
    assert!(app.log[0].is_error);
}

#[test]
fn asset_events_are_logged_without_the_assets_layer() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "sprite_loaded",
        "name": "hero",
        "path": "hero.png"
    }));
    assert_eq!(app.log.len(), 1);
    assert_eq!(app.log[0].text, "[Recursos] «hero» cargado");
}

#[test]
fn errors_and_loading_are_formatted() {
    let mut app = test_app();
    app.log_engine_event(&json!({ "event": "error", "message": "boom" }));
    assert!(app.log[0].is_error);
    assert!(app.log[0].text.contains("boom"));

    // Carga arranca apagada por defecto: la activamos para probar el formato.
    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Loading, true);
    app.log_engine_event(&json!({
        "event": "load_progress",
        "message": "cargando",
        "step_ms": 10,
        "total_ms": 50
    }));
    assert_eq!(app.log[1].text, "[Carga] cargando");
    assert!(!app.log[1].is_error);
}

#[test]
fn ready_reports_gravity() {
    let mut app = test_app();
    app.log_engine_event(&json!({ "event": "ready", "gravity": 9.81 }));
    assert_eq!(app.log[0].text, "[Motor] listo (gravedad 9.81)");
}

#[test]
fn scene_boot_is_formatted_instead_of_dumped_as_json() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "editor_scenes_updated",
        "active_scene_id": 1,
        "scenes": [{ "id": 1, "name": "Scene-01" }],
        "update_reason": "boot"
    }));
    assert_eq!(
        app.log[0].text,
        "[Escenas] Registro inicializado — activa «Scene-01»"
    );
}

#[test]
fn scene_boot_lists_the_scenes_only_when_there_are_several() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "editor_scenes_updated",
        "active_scene_id": 2,
        "scenes": [
            { "id": 1, "name": "Scene-01" },
            { "id": 2, "name": "Scene-02" }
        ],
        "update_reason": "boot"
    }));
    assert_eq!(
        app.log[0].text,
        "[Escenas] Registro inicializado — activa «Scene-02» (2 escena/s: «Scene-01», «Scene-02»)"
    );
}

#[test]
fn model_asset_events_are_summarized_instead_of_dumped_as_json() {
    let mut app = test_app();
    app.log_engine_event(&json!({ "event": "models_list", "models": [] }));
    app.log_engine_event(&json!({ "event": "model_split_analysis", "parts": [] }));
    app.log_engine_event(&json!({
        "event": "model_asset_importing",
        "name": "male_base_mesh"
    }));
    assert!(app.log.is_empty());

    app.log_engine_event(&json!({
        "event": "model_asset_loaded",
        "name": "male_base_mesh",
        "path": "model_male_base_mesh_affd02"
    }));
    assert_eq!(app.log[0].text, "[Recursos] «male_base_mesh» cargado");

    app.log_engine_event(&json!({
        "event": "model_asset_load_failed",
        "path": "model_x",
        "message": "modelo vacío"
    }));
    assert_eq!(
        app.log[1].text,
        "[Recursos] No se pudo cargar «model_x»: modelo vacío"
    );
    assert!(app.log[1].is_error);
}

#[test]
fn projectile_hits_are_logged_without_config_json() {
    let mut app = test_app();
    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Physics, true);
    app.log_engine_event(&json!({
        "event": "projectile_config_changed",
        "id": 1
    }));
    assert!(app.log.is_empty());

    app.log_engine_event(&json!({
        "event": "projectile_hit",
        "projectile_id": 7,
        "hit_entity_id": 42,
        "position": [0.0, 0.5, 1.0],
        "bounced": false
    }));
    assert_eq!(
        app.log[0].text,
        "[Física] Proyectil 7 impactó en la entidad 42"
    );

    app.log_engine_event(&json!({
        "event": "projectile_hit",
        "projectile_id": 8,
        "position": [0.0, 0.0, 0.0],
        "bounced": true
    }));
    assert_eq!(app.log[1].text, "[Física] Proyectil 8 rebotó en el entorno");
}

#[test]
fn physics_toggle_is_logged_with_entity_and_body() {
    let mut app = test_app();
    app.log_layers
        .set(rai_engine_core::logging::LogLayer::Physics, true);
    app.log_engine_event(&json!({
        "event": "physics_changed",
        "entity_id": 12,
        "enabled": true,
        "body_type": "dynamic"
    }));
    assert_eq!(
        app.log[0].text,
        "[Física] Física activada en la entidad 12 (dynamic)"
    );

    app.log_engine_event(&json!({
        "event": "physics_changed",
        "entity_id": 12,
        "enabled": false,
        "body_type": ""
    }));
    assert_eq!(
        app.log[1].text,
        "[Física] Física desactivada en la entidad 12"
    );
}

#[test]
fn failed_asset_loads_are_reported_as_recursos_errors() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "asset_load_failed",
        "kind": "sprite",
        "name": "hero",
        "path": "hero.png",
        "message": "PNG corrupto"
    }));
    assert_eq!(
        app.log[0].text,
        "[Recursos] No se pudo cargar sprite «hero»: PNG corrupto"
    );
    assert!(app.log[0].is_error);
}

#[test]
fn validation_summary_only_reports_messages() {
    assert!(
        super::logs::validation_summary(rai_engine_vulkan::gpu::ValidationStats::default())
            .is_none()
    );
    let stats = rai_engine_vulkan::gpu::ValidationStats {
        warnings: 2,
        errors: 1,
    };
    assert_eq!(
        super::logs::validation_summary(stats).unwrap(),
        "[Vulkan] Validación en el play: 2 aviso(s), 1 error(es)"
    );
}

#[test]
fn character_loaded_logs_only_the_editor_camera() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "character_loaded",
        "id": 1,
        "path": "[Player]"
    }));
    assert!(app.log.is_empty());

    app.log_engine_event(&json!({
        "event": "character_loaded",
        "id": 2,
        "path": "[EditorCamera]"
    }));
    assert_eq!(app.log[0].text, "[Carga] Cámara del editor cargada");
}

#[test]
fn play_character_view_logs_the_camera_once() {
    let mut app = test_app();
    let view = json!({
        "event": "play_character_view_changed",
        "player_id": 5,
        "camera_eye_position": [0.0, 1.6, 0.0],
        "fps_camera_yaw": 0.0,
        "fov_y": 1.0,
        "frustum_distance": 5.0,
        "camera_clip_radius": 0.2
    });
    app.log_engine_event(&view);
    app.handle_engine_event(&view);
    app.log_engine_event(&view);
    assert_eq!(app.log.len(), 1);
    assert_eq!(app.log[0].text, "[Carga] Cámara del player cargada");
}

#[test]
fn undo_scene_sync_stays_silent() {
    let mut app = test_app();
    app.log_engine_event(&json!({
        "event": "editor_scenes_updated",
        "active_scene_id": 1,
        "scenes": [{ "id": 1, "name": "Scene-01" }],
        "update_reason": "undo_state"
    }));
    assert!(app.log.is_empty());
}

#[test]
fn metrics_event_updates_panel_state() {
    let mut app = test_app();
    app.handle_engine_event(&json!({
        "event": "debug_metrics",
        "fps": 59.94,
        "frame_time_ms": 16.7,
        "draw_calls": 12,
        "physics_bodies": 3,
        "cpu_percent": 12.5,
        "gpu_percent": 3.2
    }));
    let metrics = app.metrics.expect("metrics actualizadas");
    assert!((metrics.fps - 59.94).abs() < 1e-3);
    assert_eq!(metrics.draw_calls, 12);
    assert_eq!(metrics.physics_bodies, 3);
    assert_eq!(metrics.cpu_percent, Some(12.5));
    assert_eq!(metrics.gpu_percent, Some(3.2));
}

#[test]
fn metrics_without_gpu_stay_pending() {
    let metrics = DebugMetrics::from_event(&json!({
        "event": "debug_metrics",
        "fps": 30.0,
        "frame_time_ms": 33.3,
        "draw_calls": 1,
        "physics_bodies": 0,
        "cpu_percent": 0.0
    }));
    assert_eq!(metrics.gpu_percent, None);
    assert_eq!(metrics.cpu_percent, Some(0.0));
}

#[test]
fn play_view_event_updates_camera_state() {
    let mut app = test_app();
    app.handle_engine_event(&json!({
        "event": "play_character_view_changed",
        "player_id": 7,
        "camera_eye_position": [1.5, 2.0, -3.0],
        "fps_camera_yaw": 0.5,
        "fov_y": 1.2,
        "frustum_distance": 12.0
    }));
    let view = app.play_view.expect("vista del jugador");
    assert_eq!(view.player_id, Some(7));
    assert_eq!(view.eye, [1.5, 2.0, -3.0]);
    assert!((view.yaw - 0.5).abs() < 1e-6);
    assert!((view.fov_y - 1.2).abs() < 1e-6);
    assert!((view.frustum_distance - 12.0).abs() < 1e-6);
    assert_eq!(
        view.camera_view,
        crate::editor::app::CameraViewMode::FirstPerson
    );
}

#[test]
fn play_view_event_parses_camera_view_value_and_default() {
    let mut app = test_app();
    app.handle_engine_event(&json!({
        "event": "play_character_view_changed",
        "player_id": 7,
        "camera_eye_position": [0.0, 1.0, 0.0],
        "fps_camera_yaw": 0.0,
        "fov_y": 1.0,
        "frustum_distance": 5.0,
        "camera_view": "third_person"
    }));
    let view = app.play_view.expect("vista del jugador");
    assert_eq!(
        view.camera_view,
        crate::editor::app::CameraViewMode::ThirdPerson
    );

    app.handle_engine_event(&json!({
        "event": "play_character_view_changed",
        "player_id": 7,
        "camera_eye_position": [0.0, 1.0, 0.0],
        "fps_camera_yaw": 0.0,
        "fov_y": 1.0,
        "frustum_distance": 5.0,
        "camera_view": "unknown_mode"
    }));
    let view = app.play_view.expect("vista del jugador");
    assert_eq!(
        view.camera_view,
        crate::editor::app::CameraViewMode::FirstPerson
    );

    app.handle_engine_event(&json!({
        "event": "play_character_view_changed",
        "player_id": 7,
        "camera_eye_position": [0.0, 1.0, 0.0],
        "fps_camera_yaw": 0.0,
        "fov_y": 1.0,
        "frustum_distance": 5.0
    }));
    let view = app.play_view.expect("vista del jugador");
    assert_eq!(
        view.camera_view,
        crate::editor::app::CameraViewMode::FirstPerson
    );
}

#[test]
fn entity_selection_tracks_engine_events() {
    let mut app = test_app();
    app.handle_engine_event(&json!({
        "event": "entity_selected",
        "id": 12,
        "name": "Player",
        "position": [1.0, 2.0, 3.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": [1.0, 1.0, 1.0],
        "physics_enabled": true,
        "physics_type": "dynamic"
    }));
    let entity = app.selected_entity.as_ref().expect("entidad seleccionada");
    assert_eq!(entity.id, 12);
    assert_eq!(entity.name, "Player");
    assert_eq!(entity.position, [1.0, 2.0, 3.0]);
    assert!(entity.physics_enabled);

    app.handle_engine_event(&json!({ "event": "entity_deselected" }));
    assert_eq!(app.selected_entity, None);
}

#[test]
fn losing_entity_selection_closes_the_properties_modal() {
    let mut app = test_app();
    app.entity_properties.open = true;
    app.entity_properties.confirm = Some(crate::editor::entity_properties::ConfirmDialog {
        title: String::new(),
        message: String::new(),
        confirm_label: String::new(),
        action: crate::editor::entity_properties::ConfirmAction::RemoveEntity(1),
    });

    app.handle_engine_event(&json!({ "event": "entity_deselected" }));

    assert!(!app.entity_properties.open);
    assert!(app.entity_properties.confirm.is_none());
}

#[test]
fn stopping_the_engine_closes_the_properties_modal() {
    let mut app = test_app();
    app.entity_properties.open = true;

    app.handle_engine_event(&json!({ "event": "stopped" }));

    assert!(!app.entity_properties.open);
}

#[test]
fn a_rejected_request_does_not_block_saving() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let error = json!({ "event": "error", "message": "kind must be wall or trigger" });

    app.status = EditorStatus::Starting;
    app.handle_engine_event(&error);
    assert_eq!(app.status, EditorStatus::Error);

    app.status = EditorStatus::Ready;
    app.handle_engine_event(&error);
    assert!(app.can_save());
}

#[test]
fn scripts_loaded_by_command_replace_the_saved_copy() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.entity_meta.insert(
        "7".to_string(),
        json!({ "scripts": [{ "id": "scr_door", "name": "door.rhai", "source": "v1" }] }),
    );
    let load = |script_id: &str, name: &str, source: &str| {
        json!({
            "cmd": "load_script", "id": 7, "script_id": script_id,
            "name": name, "source": source
        })
    };

    app.apply_engine_command(&load("scr_door", "door.rhai", "v2"));
    app.apply_engine_command(&load("scr_extra", "extra.rhai", "x"));
    assert_eq!(
        app.project_state.entity_meta["7"]["scripts"],
        json!([
            { "id": "scr_door", "name": "door.rhai", "source": "v2" },
            { "id": "scr_extra", "name": "extra.rhai", "source": "x" }
        ])
    );
    // Renaming a script keeps its id and updates the same entry.
    app.apply_engine_command(&load("scr_door", "renamed.rhai", "v3"));
    assert_eq!(
        app.project_state.entity_meta["7"]["scripts"][0],
        json!({ "id": "scr_door", "name": "renamed.rhai", "source": "v3" })
    );

    app.apply_engine_command(&json!({ "cmd": "unload_script", "id": 7 }));
    assert_eq!(app.project_state.entity_meta["7"]["scripts"], json!([]));
}

/// A saved project lists exactly what it has: nothing deleted is re-created.
#[test]
fn reopening_a_project_seeds_no_screens_or_tooltips() {
    for project_type in ["2D", "3D"] {
        let app = EditorApp::new(Cli::parse_from([
            "rai_engine_editor",
            "--project-type",
            project_type,
            "--project",
            "C:/does-not-exist/project",
        ]));
        assert!(app.ui_screens.player.is_empty());
        assert!(app.ui_screens.menu.is_empty());
        assert!(app.project_state.interaction_tooltips.is_empty());
    }
}

#[test]
fn removed_library_assets_leave_the_project_document() {
    let mut app = test_app();
    app.project_state.sounds = vec![
        json!({ "id": "snd_1", "name": "hit" }),
        json!({ "id": "snd_2", "name": "hit" }),
    ];
    app.handle_engine_event(&json!({ "event": "sound_removed", "id": "snd_1" }));
    assert_eq!(
        app.project_state.sounds,
        [json!({ "id": "snd_2", "name": "hit" })]
    );
}
