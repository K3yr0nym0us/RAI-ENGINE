use super::*;
use serde_json::json;

fn mark_saved(app: &mut EditorApp, snapshot: &Value) {
    let fingerprint = app.current_fingerprint(snapshot);
    app.recent_save = Some(RecentSave {
        completed_at: std::time::Instant::now(),
        fingerprint,
    });
}

fn ready_app() -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.status = EditorStatus::Ready;
    app.project_dir = Some(std::env::temp_dir().join("exit-test"));
    app.request_close(true);
    app
}

#[test]
fn nothing_closes_the_editor_while_a_save_runs() {
    let mut app = ready_app();
    assert!(!app.choose_exit(ExitAction::Save));
    assert!(app.saving);
    for action in [ExitAction::Cancel, ExitAction::Discard, ExitAction::Save] {
        assert!(!app.choose_exit(action));
        assert!(app.exit_confirm_open);
    }
    assert!(!app.request_close(true));
    assert!(!app.request_close(false));
}

#[test]
fn a_save_waiting_for_streamed_entities_does_not_time_out() {
    let mut app = ready_app();
    app.choose_exit(ExitAction::Save);
    let id = app.pending_save.as_ref().unwrap().id;
    app.scene_stream = Some((1, 3));
    app.timeout_save(id);
    assert!(app.saving);
    app.scene_stream = None;
    app.timeout_save(id);
    assert!(!app.saving);
}

#[test]
fn save_and_exit_leaves_once_the_save_succeeds() {
    let mut app = ready_app();
    app.choose_exit(ExitAction::Save);
    app.saving = false;
    assert!(app.finish_exit_save(None));
}

#[test]
fn a_failed_save_keeps_the_editor_open_and_says_why() {
    let mut app = ready_app();
    app.choose_exit(ExitAction::Save);
    app.saving = false;
    assert!(!app.finish_exit_save(Some("disk full".into())));
    assert!(app.exit_confirm_open);
    assert!(
        app.exit_blocked_reason
            .as_ref()
            .unwrap()
            .contains("disk full")
    );
    assert!(app.choose_exit(ExitAction::Discard));
}

#[test]
fn closing_during_another_save_waits_without_exiting() {
    let mut app = ready_app();
    app.exit_confirm_open = false;
    app.saving = true;
    assert!(!app.request_close(true));
    app.saving = false;
    assert!(!app.finish_exit_save(None));
    assert!(app.exit_confirm_open);
}

#[test]
fn a_save_that_cannot_start_does_not_exit() {
    let mut app = ready_app();
    app.preview_playing = true;
    assert!(!app.choose_exit(ExitAction::Save));
    assert!(app.exit_confirm_open && !app.saving);
    assert!(app.exit_blocked_reason.is_some());
    app.preview_playing = false;
    app.status = EditorStatus::Starting;
    assert!(!app.choose_exit(ExitAction::Save));
    assert!(app.exit_blocked_reason.is_some());
}

#[test]
fn a_fresh_unchanged_save_skips_the_confirmation() {
    let mut app = ready_app();
    app.exit_confirm_open = false;
    let snapshot = json!({ "entities": [] });
    mark_saved(&mut app, &snapshot);
    assert!(app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(!app.exit_confirm_open);
}

#[test]
fn a_save_without_a_snapshot_still_shows_the_confirmation() {
    let mut app = ready_app();
    app.exit_confirm_open = false;
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    assert!(!app.request_close(true));
    assert!(app.exit_confirm_open);
}

#[test]
fn an_expired_save_shows_the_confirmation() {
    let mut app = ready_app();
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    let now = std::time::Instant::now();
    assert!(
        app.can_exit_without_confirmation_at(now + std::time::Duration::from_secs(59), &snapshot)
    );
    assert!(
        !app.can_exit_without_confirmation_at(now + std::time::Duration::from_secs(60), &snapshot)
    );
    if let Some(old) = now.checked_sub(std::time::Duration::from_secs(61)) {
        app.recent_save.as_mut().unwrap().completed_at = old;
        app.exit_confirm_open = false;
        assert!(!app.request_close_with_snapshot(true, Some(&snapshot)));
        assert!(app.exit_confirm_open);
    }
}

#[test]
fn a_project_change_after_the_save_shows_the_confirmation() {
    let mut app = ready_app();
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    app.project_state
        .items
        .push(json!({ "id": "item_1", "name": "Item" }));
    app.exit_confirm_open = false;
    assert!(!app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(app.exit_confirm_open);
}

#[test]
fn an_engine_change_after_the_save_shows_the_confirmation() {
    let mut app = ready_app();
    let snapshot = json!({ "entities": [] });
    mark_saved(&mut app, &snapshot);
    let changed = json!({ "entities": [{ "id": 1 }] });
    app.exit_confirm_open = false;
    assert!(!app.request_close_with_snapshot(true, Some(&changed)));
    assert!(app.exit_confirm_open);
}

#[test]
fn a_failed_or_in_progress_save_does_not_count() {
    let mut app = ready_app();
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    app.saving = true;
    assert!(!app.fast_exit_eligible());
    app.saving = false;

    assert!(app.begin_save(false).is_some());
    assert!(app.recent_save.is_none());
    app.complete_save(Err("disk full".into()));
    assert!(app.recent_save.is_none());
    app.pending_engine.borrow_mut().clear();
    app.exit_confirm_open = false;
    assert!(!app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(app.exit_confirm_open);
}

#[test]
fn a_save_started_before_a_later_edit_does_not_count() {
    let mut app = ready_app();
    let snapshot = json!({});
    app.begin_save(false).unwrap();
    let saved_fingerprint = app.current_fingerprint(&snapshot);
    app.project_state
        .items
        .push(json!({ "id": "item_1", "name": "Item" }));
    app.complete_save(Ok(crate::editor::save::SaveSuccess {
        project_dir: app.project_dir.clone().unwrap(),
        files: 1,
        bytes: 1,
        counts: Default::default(),
        fingerprint: saved_fingerprint,
    }));
    app.pending_engine.borrow_mut().clear();
    app.exit_confirm_open = false;
    assert!(!app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(app.exit_confirm_open);
}

#[test]
fn running_background_work_keeps_the_confirmation() {
    let mut app = ready_app();
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    app.handle_engine_event(&json!({
        "event": "background_task",
        "task_id": "m1",
        "kind": "merge_entities",
        "status": "running",
        "done": 1,
        "total": 4,
    }));
    assert!(!app.fast_exit_eligible());
    app.exit_confirm_open = false;
    assert!(!app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(app.exit_confirm_open);
}

#[test]
fn play_mode_flag_is_not_a_project_change() {
    let mut app = ready_app();
    let snapshot = json!({});
    mark_saved(&mut app, &snapshot);
    app.preview_playing = true;
    app.exit_confirm_open = false;
    assert!(app.request_close_with_snapshot(true, Some(&snapshot)));
    assert!(!app.exit_confirm_open);
}
