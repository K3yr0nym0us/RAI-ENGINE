//! Native window that asks for the project name on the first save.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let Some(mut draft) = app.project_name.clone() else {
        return;
    };
    let locale = app.cli.locale;
    let check = app.check_project_name(&draft.name);
    let replacing = draft.replace.as_deref() == Some(draft.name.as_str());
    let can_save = check.target.is_some() && app.can_save();
    let mut confirm = false;
    let mut cancel = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::caption(ui, tr(locale, "Project name"));
        ui.add_space(4.0);
        ui_kit::text_field(ui, &mut draft.name, tr(locale, "Project name"));
        ui.add_space(6.0);
        ui_kit::note(
            ui,
            &format!(
                "{} {}",
                tr(locale, "It will be saved as a folder in:"),
                rai_engine_core::preferences::projects_directory().display()
            ),
        );
        // Only an unsaved project holds the demo, so this is where to say it.
        ui.add_space(6.0);
        ui_kit::note(
            ui,
            tr(
                locale,
                "Demo objects, tooltips and effects are not saved with the project, even if edited. Copy them to keep your changes.",
            ),
        );
        if let Some(problem) = check.problem {
            ui.add_space(6.0);
            ui_kit::body_text(ui, problem);
        } else if replacing {
            ui.add_space(6.0);
            ui_kit::body_text(
                ui,
                tr(
                    locale,
                    "A project with this name already exists. Saving replaces its files.",
                ),
            );
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (label, style) = if replacing {
                    (tr(locale, "Replace"), ModalButtonStyle::Danger)
                } else {
                    (tr(locale, "Save project"), ModalButtonStyle::Primary)
                };
                confirm =
                    ui_kit::modal_button(ui, icons::FLOPPY_DISK, label, style, 150.0, can_save);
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
        app.project_name = None;
        return;
    }
    app.project_name = Some(draft);
    if confirm || ui.input(|input| input.key_pressed(egui::Key::Enter)) && can_save && !replacing {
        app.confirm_project_name();
    }
}
