use super::super::super::*;
use super::super::types::control_summary;
use super::super::*;
use crate::editor::ui::sidebar_right::particles::EmitterRow;
use serde_json::json;

#[test]
fn placed_after_select_only_creates_the_element_then_opens_properties() {
    // Flujo corregido (alta nueva en 3D): el click del ghost CREA el elemento
    // (comando + fila) y DESPU├ëS abre la modal de propiedades.
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.right_sidebar.particles.pending_placement = Some(EmitterRow::new_draft("fire"));
    app.right_sidebar.particles.awaiting_config = true;

    app.handle_engine_event(&json!({
        "event": "particle_emitter_placed",
        "x": 1.0,
        "y": 0.5,
        "z": 2.0,
        "ground_y": 1.25,
    }));

    assert!(app.right_sidebar.particles.pending_placement.is_none());
    assert!(!app.right_sidebar.particles.awaiting_config);
    let modal = app
        .right_sidebar
        .particles
        .modal
        .as_ref()
        .expect("la modal de configuraci├│n debe abrirse");
    assert!(!app.right_sidebar.particles.modal_is_new);
    assert!(app.right_sidebar.particles.modal_configure);
    // La posici├│n del ghost ya est├í en el borrador.
    assert_eq!(modal.position[0].parsed(), Some(1.0));
    assert_eq!(modal.position[1].parsed(), Some(0.5));
    assert_eq!(modal.position[2].parsed(), Some(2.0));
    // El suelo lo detect├│ el ghost: viaja en el borrador y en el comando.
    assert_eq!(modal.ground_y.parsed(), Some(1.25));
    assert_eq!(
        app.pending_engine.borrow()[0]["ground_y"].as_f64(),
        Some(1.25)
    );
    // El elemento ya existe en el motor y en la lista; la modal es solo
    // para ajustar sus propiedades con ┬½Aplicar┬╗.
    assert_eq!(app.right_sidebar.particles.emitters.len(), 1);
    assert_eq!(app.pending_engine.borrow().len(), 1);
}

#[test]
fn placed_without_awaiting_config_creates_the_emitter_immediately() {
    // Re-colocaci├│n de un emisor existente (edici├│n en 3D): conserva el
    // comportamiento directo ÔÇö aplica al motor y actualiza la fila.
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let mut draft = EmitterRow::new_draft("smoke");
    draft.id = 7;
    app.right_sidebar.particles.pending_placement = Some(draft);
    app.right_sidebar.particles.awaiting_config = false;

    app.handle_engine_event(&json!({
        "event": "particle_emitter_placed",
        "x": -1.0,
        "y": 0.2,
        "z": 3.0,
    }));

    // Igual que en el alta nueva: colocar crea y abre las propiedades.
    assert!(app.right_sidebar.particles.modal.is_some());
    assert_eq!(app.right_sidebar.particles.emitters.len(), 1);
    assert_eq!(app.right_sidebar.particles.emitters[0].id, 7);
    assert_eq!(
        app.right_sidebar.particles.emitters[0].position[0].parsed(),
        Some(-1.0)
    );
    assert_eq!(app.pending_engine.borrow().len(), 1);
}

#[test]
fn emitter_picked_opens_the_emitter_properties() {
    // Click sobre un emisor en el viewport: abre sus propiedades sin
    // buscarlo en la lista; un id desconocido no abre nada.
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let mut row = EmitterRow::new_draft("water");
    row.id = 42;
    app.right_sidebar.particles.emitters.push(row.clone());

    app.handle_engine_event(&json!({ "event": "emitter_picked", "id": 42 }));
    let draft = app
        .entity_properties
        .particle_draft
        .as_ref()
        .expect("el inspector debe abrirse con el emisor picado");
    assert_eq!(draft.id, 42);
    assert!(app.entity_properties.open);
    assert_eq!(
        app.entity_properties.active_tab,
        crate::editor::entity_properties::PropTab::Particles
    );

    app.entity_properties.particle_draft = None;
    app.handle_engine_event(&json!({ "event": "emitter_picked", "id": 999 }));
    assert!(app.entity_properties.particle_draft.is_none());
}

fn send_draft(
    source_model_id: &str,
    clip_name: &str,
) -> crate::editor::entity_properties::AnimationSendDraft {
    use crate::editor::entity_properties::{
        AnimationSendDraft, AnimationSendPhase, AnimationSendTarget,
    };
    AnimationSendDraft {
        source_entity_id: 1,
        source_model_id: source_model_id.to_string(),
        clip_name: clip_name.to_string(),
        clip_root_motion: false,
        phase: AnimationSendPhase::AwaitingResult {
            target: AnimationSendTarget {
                entity_id: 7,
                entity_name: "Dest".to_string(),
                model_name: "DestModel".to_string(),
                model_id: Some("model_dest".to_string()),
            },
        },
    }
}

#[test]
fn entity_restored_after_undo_recovers_meta_and_retarget_state() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let mut meta = json!({
        "name": "Target",
        "scripts": [{ "path": "run.rhai" }],
        "retarget_source_model_id": "model_hero",
        "retarget_clip": "wave",
        "retarget_clips": [
            { "clip": "wave", "source_model_id": "model_hero" }
        ],
    });
    crate::editor::retarget::record_send(&mut meta, "model_other", "jump");
    app.project_state.entity_meta.insert("42".to_string(), meta);

    // Delete clears entity_meta (reused ids never inherit retarget)...
    app.handle_engine_event(&json!({
        "event": "entity_removed",
        "id": 42,
        "kind": "model"
    }));
    assert!(app.project_state.entity_meta_for(42).is_none());

    // ...and undo restores the archived meta + the engine retarget state.
    app.handle_engine_event(&json!({
        "event": "entity_restored",
        "target_id": 42,
        "retarget_source_model_id": "model_other",
        "retarget_clip": "jump",
        "retarget_clips": [
            { "clip": "wave", "source_model_id": "model_hero" },
            { "clip": "jump", "source_model_id": "model_other" }
        ]
    }));
    let restored = app
        .project_state
        .entity_meta_for(42)
        .expect("meta restaurada");
    assert_eq!(restored["name"], json!("Target"));
    assert_eq!(restored["scripts"][0]["path"], json!("run.rhai"));
    assert_eq!(restored["retarget_source_model_id"], json!("model_other"));
    assert_eq!(restored["retarget_clip"], json!("jump"));
    assert_eq!(
        crate::editor::retarget::entries(restored)
            .iter()
            .map(|entry| (entry.clip.as_str(), entry.source_model_id.as_str()))
            .collect::<Vec<_>>(),
        vec![("wave", "model_hero"), ("jump", "model_other")]
    );
}

#[test]
fn entity_removed_drops_meta_and_retarget_state() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.entity_meta.insert(
        "42".to_string(),
        json!({ "name": "Target", "retarget_clips": [] }),
    );
    app.selected_entity = Some(SelectedEntity {
        box_shape: None,
        npc_ai: None,
        is_npc: false,
        id: 42,
        name: "Target".to_string(),
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        physics_enabled: true,
        physics_type: "dynamic".to_string(),
        entity_category: None,
        entity_kind: None,
        model_path: None,
        blueprint_id: None,
        tooltip_id: None,
        interactable_enabled: false,
    });
    app.entity_properties.animation_send = Some(send_draft("model_hero", "wave"));
    app.pending_retarget_removals
        .push(crate::editor::retarget::PendingRetargetRemoval {
            target_id: 42,
            clip_name: Some("wave".to_string()),
        });

    app.handle_engine_event(&json!({
        "event": "entity_removed",
        "id": 42,
        "kind": "character"
    }));

    assert!(app.project_state.entity_meta_for(42).is_none());
    assert!(app.pending_retarget_removals.is_empty());
    assert!(app.selected_entity.is_none());
}

#[test]
fn animation_retarget_result_matches_target_clip_and_source() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.entity_properties.animation_send = Some(send_draft("model_hero", "wave"));

    // Late failure for another source/clip must not fail the open draft.
    app.handle_engine_event(&json!({
        "event": "animation_retarget_result",
        "target_id": 7,
        "source_model_id": "model_other",
        "clip_name": "wave",
        "success": false,
        "reason": "incompatible_rigs"
    }));
    app.handle_engine_event(&json!({
        "event": "animation_retarget_result",
        "target_id": 7,
        "source_model_id": "model_hero",
        "clip_name": "jump",
        "success": false,
        "reason": "incompatible_rigs"
    }));
    let draft = app
        .entity_properties
        .animation_send
        .as_ref()
        .expect("el borrador sigue abierto");
    assert!(matches!(
        draft.phase,
        crate::editor::entity_properties::AnimationSendPhase::AwaitingResult { .. }
    ));

    // Matching result persists the send and closes the draft.
    app.handle_engine_event(&json!({
        "event": "animation_retarget_result",
        "target_id": 7,
        "source_model_id": "model_hero",
        "clip_name": "wave",
        "success": true
    }));
    assert!(app.entity_properties.animation_send.is_none());
    let meta = app
        .project_state
        .entity_meta_for(7)
        .expect("meta del destino");
    assert_eq!(meta["retarget_clip"], json!("wave"));
    assert_eq!(meta["retarget_source_model_id"], json!("model_hero"));
}

#[test]
fn retarget_removal_result_removes_meta_instead_of_recording_send() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let mut meta = json!({ "name": "Target" });
    crate::editor::retarget::record_send(&mut meta, "model_hero", "wave");
    app.project_state.entity_meta.insert("7".to_string(), meta);
    app.pending_retarget_removals
        .push(crate::editor::retarget::PendingRetargetRemoval {
            target_id: 7,
            clip_name: Some("wave".to_string()),
        });

    app.handle_engine_event(&json!({
        "event": "animation_retarget_result",
        "target_id": 7,
        "source_model_id": "model_hero",
        "clip_name": "wave",
        "success": true
    }));

    let meta = app.project_state.entity_meta_for(7).expect("meta");
    assert!(meta["retarget_source_model_id"].is_null());
    assert!(meta["retarget_clip"].is_null());
    assert_eq!(meta["retarget_clips"], json!([]));
    assert!(app.pending_retarget_removals.is_empty());
}

#[test]
fn retarget_remove_all_result_with_empty_clip_clears_meta() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    let mut meta = json!({ "name": "Target" });
    crate::editor::retarget::record_send(&mut meta, "model_hero", "wave");
    crate::editor::retarget::record_send(&mut meta, "model_other", "jump");
    app.project_state.entity_meta.insert("7".to_string(), meta);
    app.pending_retarget_removals
        .push(crate::editor::retarget::PendingRetargetRemoval {
            target_id: 7,
            clip_name: None,
        });

    // Engine result for remove-all: success with clip_name "" and no reason.
    app.handle_engine_event(&json!({
        "event": "animation_retarget_result",
        "target_id": 7,
        "source_model_id": "model_hero",
        "clip_name": "",
        "success": true
    }));

    let meta = app.project_state.entity_meta_for(7).expect("meta");
    assert!(meta["retarget_source_model_id"].is_null());
    assert!(meta["retarget_clip"].is_null());
    assert_eq!(meta["retarget_clips"], json!([]));
    assert!(meta["retarget_model_wide_source_model_id"].is_null());
    assert!(app.pending_retarget_removals.is_empty());
}

#[test]
fn model_clips_ready_merges_saved_retarget_rows_until_resolved() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.entity_meta.insert(
        "42".to_string(),
        json!({
            "visualModelPath": "model_target",
            "retarget_source_model_id": "model_hero",
            "retarget_clip": "Wave",
            "retarget_clips": [
                { "clip": "Wave", "source_model_id": "model_hero" }
            ],
            "animations": [
                { "name": "Idle", "fps": 30, "loop": true, "embedded_in_model": true, "frames": [] }
            ]
        }),
    );

    // The engine only emits the target's own clip while the source warms up.
    app.handle_engine_event(&json!({
        "event": "model_clips_ready",
        "id": 42,
        "path": "model_target",
        "clips": [{ "name": "Idle", "fps": 30.0 }]
    }));
    let meta = app.project_state.entity_meta_for(42).expect("meta");
    let animations = meta["animations"].as_array().expect("animaciones");
    assert_eq!(animations.len(), 2);
    let wave = animations
        .iter()
        .find(|a| a["name"] == json!("Wave"))
        .expect("fila retarget conservada");
    assert_eq!(wave["retarget_pending"], json!(true));
    assert_eq!(animations[0]["is_default"], json!(true));

    // Once resolved, the pending marker clears and no duplicate row appears.
    app.handle_engine_event(&json!({
        "event": "model_clips_ready",
        "id": 42,
        "path": "model_target",
        "clips": [
            { "name": "Idle", "fps": 30.0 },
            { "name": "Wave", "fps": 30.0, "root_motion": true }
        ]
    }));
    let meta = app.project_state.entity_meta_for(42).expect("meta");
    let animations = meta["animations"].as_array().expect("animaciones");
    assert_eq!(animations.len(), 2);
    let wave = animations
        .iter()
        .find(|a| a["name"] == json!("Wave"))
        .expect("fila resuelta");
    assert!(wave.get("retarget_pending").is_none());
    assert_eq!(wave["root_motion"], json!(true));
}

#[test]
fn world_snapshot_prunes_orphan_entity_meta() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.project_state.scenes = vec![json!({
        "id": 1,
        "name": "Scene-01",
        "entities": [{ "id": 7 }],
        "player": null
    })];
    app.project_state.active_scene_id = Some(1);
    app.project_state
        .entity_meta
        .insert("7".to_string(), json!({ "name": "Keep" }));
    app.project_state
        .entity_meta
        .insert("99".to_string(), json!({ "name": "Stale" }));

    app.apply_world_snapshot(&json!({
        "entities": [{ "id": 7 }],
        "player": null
    }));

    assert!(app.project_state.entity_meta_for(7).is_some());
    assert!(app.project_state.entity_meta_for(99).is_none());
}

#[test]
fn model_clips_ready_feeds_animations_into_entity_meta() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());

    app.handle_engine_event(&json!({
        "event": "model_clips_ready",
        "id": 42,
        "path": "model_animated",
        "clips": [
            { "name": "Walk", "duration_s": 1.0, "fps": 30.0 },
            { "name": "Run", "duration_s": 0.8, "fps": 24.0 },
        ],
    }));

    let meta = app
        .project_state
        .entity_meta
        .get("42")
        .expect("el evento debe crear el meta de la entidad");
    let animations = meta["animations"].as_array().expect("clips mapeados");
    assert_eq!(animations.len(), 2);
    assert_eq!(animations[0]["name"], "Walk");
    assert_eq!(animations[0]["embedded_in_model"], true);
    assert_eq!(animations[0]["is_default"], true);
    assert_eq!(meta["visualModelPath"], "model_animated");
    assert_eq!(meta["skinnedModelBound"], true);
    assert_eq!(
        app.pending_engine.borrow().first().unwrap()["cmd"],
        "set_default_animation"
    );
}

#[test]
fn control_summary_lists_3d_defaults_when_player_has_no_saved_bindings() {
    // Snapshot del player 3D por defecto: el motor no exporta `controls`
    // (ning├║n binding insertado), pero el runtime aplica W/S/A/D/SHIFT/
    // SPACE por hardware. El accordion debe listar esos defaults.
    let player = json!({ "name": "Player", "model": "[Player]" });
    let summary = control_summary(&player, true).expect("summary");
    assert_eq!(summary.keyboard, ["W", "S", "A", "D", "SHIFT", "SPACE"]);
    assert!(summary.gamepad.is_empty());

    // Bindings guardados con maps vac├¡os o fuentes vac├¡as: el runtime
    // sigue en modo hardware, as├¡ que mandan los defaults efectivos.
    let player = json!({
        "name": "Player",
        "controls": {
            "keyboard_mouse": { "W": { "name": "fp_move", "source": "" } },
            "gamepad": {}
        }
    });
    let summary = control_summary(&player, true).expect("summary");
    assert_eq!(summary.keyboard, ["W", "S", "A", "D", "SHIFT", "SPACE"]);
}

#[test]
fn control_summary_custom_bindings_win_and_2d_has_no_defaults() {
    let player = json!({
        "name": "Player",
        "controls": {
            "keyboard_mouse": {
                "W": { "name": "walk", "source": "engine.fp_set_walk_speed(9.0);" }
            },
            "gamepad": { "A": { "name": "jump", "source": "engine.fp_jump();" } }
        }
    });
    let summary = control_summary(&player, true).expect("summary");
    assert_eq!(summary.keyboard, ["W"]);
    assert_eq!(summary.gamepad, ["A"]);

    // 2D no tiene defaults del motor: sin bindings guardados, vac├¡o.
    let summary = control_summary(&json!({ "name": "Player" }), false).expect("summary");
    assert!(summary.keyboard.is_empty());
    assert!(summary.gamepad.is_empty());
}
