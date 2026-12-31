use super::*;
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
            .filter(|entry| entry.layer == LogLayer::Editor && entry.level == log::Level::Info)
            .last()
            .map(|entry| entry.text.clone()),
        Some(last.text.clone())
    );
    cleanup(&app);
}
