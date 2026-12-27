use super::*;
use crate::editor::control_bindings::ScriptDraft;

fn app_with_script(source: &str) -> EditorApp {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    app.control_bindings.editor = Some(ScriptDraft {
        control_key: "Q".into(),
        name: "jump".into(),
        source: source.into(),
    });
    observe(&mut app, ScriptKind::Control);
    app
}

fn type_text(app: &mut EditorApp, text: &str) {
    app.control_bindings.editor.as_mut().unwrap().source = text.into();
}

#[test]
fn an_untouched_script_closes_without_asking() {
    let mut app = app_with_script("let a = 1;");
    assert!(request_close(&mut app, ScriptKind::Control));
    assert!(app.control_bindings.editor.is_none());
}

#[test]
fn typed_text_is_kept_until_the_question_is_answered() {
    let mut app = app_with_script("let a = 1;");
    type_text(&mut app, "let a = 2;");
    assert!(!request_close(&mut app, ScriptKind::Control));
    answer_close(&mut app, None);
    assert!(app.control_bindings.editor.is_some());
    assert!(!request_close(&mut app, ScriptKind::Control));
    answer_close(&mut app, Some(false));
    assert!(app.control_bindings.editor.is_none());
}

#[test]
fn saving_keeps_the_editor_open_and_reports_syntax_errors() {
    let mut app = app_with_script("let a = 1;");
    type_text(&mut app, "let a = ;");
    assert!(save(&mut app, ScriptKind::Control));
    assert!(app.control_bindings.editor.is_some());
    assert!(!is_dirty(&app, ScriptKind::Control));
    assert!(error(&app, ScriptKind::Control).is_some());
    type_text(&mut app, "let a = 3;");
    save(&mut app, ScriptKind::Control);
    assert!(error(&app, ScriptKind::Control).is_none());
}

#[test]
fn closing_the_application_resumes_after_the_answer() {
    let mut app = app_with_script("let a = 1;");
    assert!(!ask_before_exit(&mut app));
    type_text(&mut app, "let a = 2;");
    assert!(ask_before_exit(&mut app));
    answer_close(&mut app, Some(true));
    assert!(app.script_guard.resume_close);
}
