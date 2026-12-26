use super::*;
use crate::editor::cli::{Cli, Locale};
use crate::editor::modal_window::ConfirmSource;

fn app() -> EditorApp {
    EditorApp::new(Cli::default())
}

#[test]
fn a_pending_question_opens_its_window_and_cancel_clears_it() {
    let mut app = app();
    assert_eq!(pending(&app), None);

    app.left_sidebar.pending_clear_scene = true;
    let kind = NativeModal::Confirm(ConfirmSource::ClearScene);
    assert_eq!(pending(&app), Some(kind));
    assert!(kind.blocks_editor());

    resolve(&mut app, kind, Choice::Cancel);
    assert_eq!(pending(&app), None);
}

#[test]
fn a_form_is_cancelled_by_closing_its_window() {
    let mut app = app();
    app.left_sidebar.load_from_scene_open = true;
    let kind = NativeModal::Form(FormDialog::LoadFromScene);
    assert_eq!(pending(&app), Some(kind));

    resolve(&mut app, kind, Choice::Cancel);
    assert_eq!(pending(&app), None);
}

#[test]
fn the_exit_confirmation_takes_over() {
    let mut app = app();
    app.vulkan_restart_notice = true;
    app.exit_confirm_open = true;
    assert_eq!(pending(&app), None);
}

#[test]
fn a_blocked_scene_switch_offers_to_save() {
    let mut app = app();
    app.cli.locale = Locale::parse("en");
    app.status = crate::editor::app::EditorStatus::Ready;
    app.scenes.switch_blocked_notice = true;
    let source = ConfirmSource::SwitchBlocked;

    let save = |app: &EditorApp| {
        let content = confirm::content(app, source).expect("pending");
        (content.buttons[0].enabled, content.lines.len())
    };
    assert_eq!(save(&app), (true, 1));
    // Disabled while playing, with the reason in a second line.
    app.preview_playing = true;
    assert_eq!(save(&app), (false, 2));
}

#[test]
fn window_titles_follow_the_state() {
    let mut app = app();
    app.cli.locale = Locale::parse("en");
    app.hud_editor.open = true;
    app.hud_editor.nested = Some(HudNested::AddImage);
    let kind = pending(&app).expect("picker");
    assert_eq!(kind, NativeModal::Form(FormDialog::HudPicker));
    assert_eq!(title(&app, kind), "Add image");
}

#[test]
fn every_question_and_form_window_blocks_the_editor() {
    for kind in [
        NativeModal::CreateScene,
        NativeModal::CreateUiScreen,
        NativeModal::RenameUiScreen,
        NativeModal::ConvertToBlueprint,
        NativeModal::DeleteScene,
    ] {
        assert!(kind.blocks_editor(), "{kind:?}");
    }
}
