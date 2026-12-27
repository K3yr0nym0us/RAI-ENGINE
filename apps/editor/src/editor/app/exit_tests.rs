use super::*;

fn ready_app() -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.status = EditorStatus::Ready;
    app.project_dir = Some(std::env::temp_dir().join("exit-test.raisave"));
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
