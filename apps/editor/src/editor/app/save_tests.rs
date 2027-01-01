use super::*;
use crate::editor::project_state::ProjectState;
use serde_json::json;

fn ready_app() -> EditorApp {
    let mut app = EditorApp::new(Cli::default());
    app.status = EditorStatus::Ready;
    let root = std::env::temp_dir().join(format!("rai-agent-save-{}", std::process::id()));
    app.project_dir = Some(root.join("Game"));
    app
}

fn cleanup(app: &EditorApp) {
    if let Some(root) = app.project_dir.as_ref().and_then(|dir| dir.parent()) {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn agent_save_in_play_queues_one_save_for_after_stop() {
    let mut app = ready_app();
    app.preview_playing = true;
    assert_eq!(app.request_agent_save(None), Ok(SaveStart::Queued));
    assert_eq!(app.request_agent_save(None), Ok(SaveStart::Queued));
    assert!(app.agent_save_queued);
    assert!(!app.saving);
    assert!(app.pending_save.is_none());
    // Human saves keep refusing while playing.
    assert!(app.begin_save(false).is_none());
    assert!(
        app.begin_save_to_folder(app.project_dir.clone().unwrap())
            .is_none()
    );

    app.handle_engine_event(&json!({
        "event": "preview_playing_changed",
        "playing": false,
    }));
    assert!(!app.preview_playing);
    assert!(app.saving);
    assert!(!app.agent_save_queued);
    let pending = app
        .pending_save
        .as_ref()
        .expect("queued save started after Stop");
    assert!(!pending.silent);

    app.complete_save(Err("test".into()));
    assert!(!app.saving);
    assert!(app.pending_save.is_none());
    assert!(!app.agent_save_queued);
    cleanup(&app);
}

#[test]
fn agent_save_during_a_save_coalesces_and_runs_after_it() {
    let mut app = ready_app();
    let running = app.begin_save(true).unwrap();
    assert_eq!(app.request_agent_save(None), Ok(SaveStart::Queued));
    assert_eq!(app.request_agent_save(None), Ok(SaveStart::Queued));

    app.complete_save(Err("first".into()));
    assert!(app.saving);
    assert!(!app.agent_save_queued);
    let queued = app.pending_save.as_ref().expect("queued save started");
    assert_ne!(queued.id, running);
    assert!(!queued.silent);

    app.complete_save(Err("second".into()));
    assert!(!app.saving);
    assert!(app.pending_save.is_none());
    cleanup(&app);
}

#[test]
fn a_save_finishing_in_play_still_waits_for_stop() {
    let mut app = ready_app();
    app.begin_save(true).unwrap();
    app.preview_playing = true;
    assert_eq!(app.request_agent_save(None), Ok(SaveStart::Queued));

    app.complete_save(Err("first".into()));
    assert!(!app.saving);
    assert!(app.pending_save.is_none());
    assert!(app.agent_save_queued);

    app.handle_engine_event(&json!({
        "event": "preview_playing_changed",
        "playing": false,
    }));
    assert!(app.saving);
    assert!(!app.agent_save_queued);
    app.complete_save(Err("second".into()));
    cleanup(&app);
}

#[test]
fn agent_first_save_with_path_queues_that_folder() {
    let root = std::env::temp_dir().join(format!("rai-agent-save-dir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("QueuedGame");
    let mut app = EditorApp::new(Cli::default());
    app.status = EditorStatus::Ready;
    app.preview_playing = true;

    assert!(app.request_agent_save(None).is_err());
    assert_eq!(
        app.request_agent_save(Some(dir.clone())),
        Ok(SaveStart::Queued)
    );
    app.handle_engine_event(&json!({
        "event": "preview_playing_changed",
        "playing": false,
    }));
    assert_eq!(
        app.pending_save
            .as_ref()
            .map(|save| save.project_dir.clone()),
        Some(dir)
    );
    app.complete_save(Err("test".into()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn normal_save_logs_only_the_summary_and_hides_progress_at_debug() {
    use crate::editor::save::{SaveCounts, SaveSuccess};
    use rai_engine_core::logging::LogLayer;

    let mut app = ready_app();
    app.begin_save(false).unwrap();
    assert!(
        app.log
            .iter()
            .all(|entry| !entry.text.contains("guardando") && !entry.text.contains("escribiendo"))
    );
    assert!(app.log_history.iter().any(|entry| {
        entry.level == log::Level::Debug && entry.text.contains("[Guardar] guardando")
    }));

    let success = SaveSuccess {
        project_dir: app.project_dir.clone().unwrap(),
        files: 3,
        bytes: 2048,
        counts: SaveCounts {
            scenes: 1,
            entities: 2,
            scripts: 1,
            ..SaveCounts::default()
        },
        fingerprint: 0,
    };
    app.complete_save(Ok(success));
    let last = app.log.last().expect("resumen de guardado");
    assert!(last.text.contains("1 escena, 2 entidades, 1 script"));
    assert!(last.text.contains("3 archivos, 2 KB"));
    assert_eq!(
        app.log_history
            .iter()
            .rfind(|entry| entry.layer == LogLayer::Editor && entry.level == log::Level::Info)
            .map(|entry| entry.text.clone()),
        Some(last.text.clone())
    );
    cleanup(&app);
}

#[test]
fn a_save_reports_both_steps_in_the_task_toast_and_done_lingers() {
    use crate::editor::background_tasks::{SAVE_TASK_ID, TaskKind, TaskStatus};
    use crate::editor::save::{SaveCounts, SaveSuccess};

    let mut app = ready_app();
    app.begin_save(false).unwrap();
    let tasks = app.background_tasks.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, SAVE_TASK_ID);
    assert_eq!(tasks[0].kind, TaskKind::SaveProject);
    assert_eq!(tasks[0].status, TaskStatus::Running);
    assert_eq!((tasks[0].done, tasks[0].total), (0, 2));

    app.mark_save_writing();
    let tasks = app.background_tasks.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, TaskStatus::Running);
    assert_eq!((tasks[0].done, tasks[0].total), (1, 2));

    app.complete_save(Ok(SaveSuccess {
        project_dir: app.project_dir.clone().unwrap(),
        files: 1,
        bytes: 16,
        counts: SaveCounts::default(),
        fingerprint: 0,
    }));
    let tasks = app.background_tasks.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].status, TaskStatus::Done);
    assert_eq!(tasks[0].progress(), 1.0);
    assert!(tasks[0].message.is_none());
    cleanup(&app);
}

#[test]
fn a_failed_save_keeps_its_message_in_the_task_toast_until_dismissed() {
    use crate::editor::background_tasks::{SAVE_TASK_ID, TaskStatus};

    let mut app = ready_app();
    app.begin_save(false).unwrap();
    app.complete_save(Err("disk full".into()));
    let task = &app.background_tasks.tasks()[0];
    assert_eq!(task.status, TaskStatus::Failed);
    assert_eq!(task.message.as_deref(), Some("disk full"));
    assert_eq!(app.save_error.as_deref(), Some("disk full"));

    app.background_tasks
        .tick(std::time::Instant::now() + std::time::Duration::from_secs(3600));
    assert_eq!(app.background_tasks.tasks().len(), 1);
    app.background_tasks.dismiss(SAVE_TASK_ID);
    assert!(app.background_tasks.tasks().is_empty());
    assert_eq!(app.save_error.as_deref(), Some("disk full"));
    cleanup(&app);
}

#[test]
fn a_timed_out_save_reports_the_timeout_in_the_task_toast() {
    use crate::editor::background_tasks::TaskStatus;

    let mut app = ready_app();
    let id = app.begin_save(false).unwrap();
    app.timeout_save(id);
    let task = &app.background_tasks.tasks()[0];
    assert_eq!(task.status, TaskStatus::Failed);
    assert_eq!(task.message.as_deref(), Some(app.text().save_timeout));
    cleanup(&app);
}

#[test]
fn pending_save_keeps_a_copy_on_write_snapshot_of_project_state() {
    let mut app = ready_app();
    app.project_state.items.clear();
    app.project_state
        .items
        .push(json!({ "id": "before", "name": "Before" }));
    app.begin_save(true).unwrap();
    app.project_state
        .items
        .push(json!({ "id": "after", "name": "After" }));

    let pending = app
        .pending_save
        .as_ref()
        .and_then(|pending| pending.state.as_ref())
        .expect("pending state");
    assert_eq!(pending.items.len(), 1);
    assert_eq!(pending.items[0]["id"], "before");
    assert_eq!(app.project_state.items.len(), 2);
    cleanup(&app);
}

#[test]
fn save_snapshot_mirror_is_deferred_until_flushed() {
    let mut app = ready_app();
    app.project_state.active_scene_id = Some(1);
    app.project_state.scenes = vec![json!({ "id": 1, "name": "Scene-01" })];
    let scene = json!({
        "world": {},
        "entities": [{ "id": 7, "name": "Box" }],
        "player": { "id": 3, "controls": { "keyboard_mouse": { "CTRL": { "id": "scr" } } } }
    });
    let mirror = crate::editor::app::SaveSnapshotMirror::from_scene(&scene);
    app.apply_world_snapshot_event(&scene, mirror, true);
    assert!(app.deferred_world_mirror.is_some());
    assert!(app.project_state.scenes[0].get("entities").is_none());
    assert!(app.project_state.entity_meta_for(3).is_none());

    app.flush_deferred_world_mirror();
    assert_eq!(app.project_state.scenes[0]["entities"][0]["id"], 7);
    assert!(app.project_state.entity_meta_for(3).is_some());
    assert!(app.deferred_world_mirror.is_none());
    cleanup(&app);
}

#[test]
fn save_snapshot_ready_is_not_dumped_into_the_console_log() {
    let mut app = ready_app();
    let before = app.log_history.len();
    app.log_engine_event(&json!({
        "event": "save_snapshot_ready",
        "scene": { "entities": [{ "id": 1, "name": "Box" }] }
    }));
    assert_eq!(app.log_history.len(), before);
    cleanup(&app);
}

#[test]
fn editor_overlay_merges_screens_and_scene_scripts() {
    let mut app = ready_app();
    app.scene_scripts.insert(1, "let a = 1;".to_string());
    app.ui_screens
        .player
        .push(crate::editor::ui_screens::UiScreenEntry::default());
    let expected_screens = app.ui_screens.player.len();
    let mut state = ProjectState {
        scenes: vec![json!({ "id": 1, "name": "Level" })],
        blueprints: vec![json!({ "id": "bp" })],
        ..ProjectState::default()
    };
    app.collect_editor_state(&mut state);
    assert_eq!(state.player_ui_screens.len(), expected_screens);
    assert_eq!(state.scenes[0]["sceneScriptRhai"], "let a = 1;");
    assert_eq!(state.blueprints[0]["id"], "bp");
    cleanup(&app);
}

#[test]
fn an_intermediate_build_payload_save_does_not_add_a_save_task_toast() {
    let mut app = ready_app();
    let target = std::env::temp_dir().join(format!("rai-build-payload-{}", std::process::id()));
    app.begin_build_payload(target).unwrap();
    assert!(app.background_tasks.tasks().is_empty());
    app.mark_save_writing();
    assert!(app.background_tasks.tasks().is_empty());
    app.complete_save(Err("build payload failed".into()));
    assert!(app.background_tasks.tasks().is_empty());
    cleanup(&app);
}
