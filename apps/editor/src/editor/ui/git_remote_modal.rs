//! Native window that asks for the address of the remote repository.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::git::{UrlProblem, repo};
use crate::editor::i18n::tr;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let Some(draft) = app.git.remote_draft.as_mut() else {
        return;
    };
    let mut confirm = false;
    let mut cancel = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::caption(ui, tr(locale, "Remote repository URL"));
        ui.add_space(4.0);
        ui_kit::text_field(ui, draft, "https://…");
        ui.add_space(6.0);
        ui_kit::note(
            ui,
            tr(
                locale,
                "Create an empty repository on your hosting service and paste its address.",
            ),
        );
        let check = repo::validate_remote_url(draft);
        if check == Err(UrlProblem::Credentials) {
            ui.add_space(6.0);
            ui_kit::danger_text(
                ui,
                tr(locale, "Do not put passwords or tokens in the address."),
            );
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                confirm = ui_kit::modal_button(
                    ui,
                    icons::UPLOAD_SIMPLE,
                    tr(locale, "Save and push"),
                    ModalButtonStyle::Primary,
                    160.0,
                    check.is_ok(),
                );
                cancel = ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    ModalButtonStyle::Secondary,
                    100.0,
                    true,
                );
            });
        });
    });

    if cancel {
        app.git.remote_draft = None;
    } else if confirm || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        app.git.add_remote();
    }
}
