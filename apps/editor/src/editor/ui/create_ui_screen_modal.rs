//! Contenido de la ventana nativa de creación de pantalla UI (HUD o menú).
//!
//! El sidebar prepara el nombre por defecto (`HUD-N` / `UI Menu-N`); esta ventana
//! lo deja editar. El editor nativo genera el id, registra la pantalla y
//! sincroniza el motor.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;

use super::components::{self as ui_kit, ModalButtonStyle};

/// Dibuja el cuerpo en la ventana modal externa y aplica la creación.
pub(crate) fn show_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let Some(draft) = app.left_sidebar.pending_create_ui_screen.as_mut() else {
        return;
    };
    let locale = app.cli.locale;
    let scope = draft.scope.clone();
    let default_name = draft.default_name.clone();
    let mut confirm = false;

    ui_kit::modal_panel(ui, |ui| {
        ui_kit::caption(ui, tr(locale, "Screen name"));
        ui.add_space(4.0);
        ui_kit::text_field(ui, &mut draft.name, tr(locale, "Screen name"));
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_create = !draft.name.trim().is_empty();
                if ui_kit::modal_button(
                    ui,
                    icons::PLUS,
                    tr(locale, "Create screen"),
                    ModalButtonStyle::Primary,
                    140.0,
                    can_create,
                ) {
                    confirm = true;
                }
            });
        });
    });

    let submitted = if confirm {
        let trimmed = draft.name.trim();
        Some(if trimmed.is_empty() {
            default_name
        } else {
            trimmed.to_string()
        })
    } else {
        None
    };

    if let Some(name) = submitted {
        let id = crate::editor::hud_editor::create_screen(app, &scope, &name);
        // Abre directamente el editor nativo para la pantalla nueva (HUD o menú).
        crate::editor::hud_editor::begin_edit(app, &scope, &id);
    }
    if confirm {
        app.left_sidebar.pending_create_ui_screen = None;
    }
}
