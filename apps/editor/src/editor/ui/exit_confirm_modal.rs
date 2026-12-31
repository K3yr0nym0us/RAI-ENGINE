//! Contenido de la ventana nativa de confirmación de salida del editor.
//!
//! Al cerrar la ventana winit se marca `EditorApp::exit_confirm_open`, se abre
//! una ventana aparte con este cuerpo y la acción elegida se deja en
//! `pending_exit_action` para que el host la aplique (guardar, salir sin guardar
//! o cancelar).

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::{EditorApp, ExitAction};
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Dibuja el cuerpo en la ventana modal externa y registra la acción elegida.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    if !app.exit_confirm_open {
        return;
    }
    let locale = app.cli.locale;
    let saving = app.saving;
    let blocked = app.exit_blocked_reason.clone();
    let mut action = None;

    ui_kit::modal_panel(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(icons::WARNING)
                    .size(40.0)
                    .color(theme::WARNING),
            );
            ui.add_space(8.0);
            ui_kit::modal_title(ui, tr(locale, "Exit RAI-ENGINE"));
            ui.add_space(8.0);
            ui_kit::body_text(
                ui,
                tr(locale, "Do you want to save your progress before exiting?"),
            );
            ui.add_space(4.0);
            ui_kit::note(ui, tr(locale, "Unsaved changes will be lost."));
        });
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);

        // Stacked full-width buttons; cancelling is the window X or Esc.
        let width = ui.available_width();
        if ui_kit::modal_button(
            ui,
            icons::FLOPPY_DISK,
            tr(locale, "Save and exit"),
            ModalButtonStyle::Primary,
            width,
            !saving,
        ) {
            action = Some(ExitAction::Save);
        }
        ui.add_space(6.0);
        if ui_kit::modal_button(
            ui,
            icons::SIGN_OUT,
            tr(locale, "Exit without saving"),
            ModalButtonStyle::Danger,
            width,
            !saving,
        ) {
            action = Some(ExitAction::Discard);
        }

        if saving {
            // Progress lives in the task toast; the modal only explains the lock.
            ui.add_space(10.0);
            ui_kit::note(ui, tr(locale, "Saving project…"));
        } else if let Some(reason) = blocked {
            ui.add_space(10.0);
            ui.label(RichText::new(reason).color(theme::WARNING));
        }
    });

    if let Some(action) = action {
        app.pending_exit_action = Some(action);
    }
}
