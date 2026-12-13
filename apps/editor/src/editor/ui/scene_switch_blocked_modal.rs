//! Modal nativa (egui) de cambio de escena bloqueado por cambios sin guardar.
//!
//! Se abre cuando `SceneList::switch_blocked_notice` está activo: al pulsar
//! «Cargar escena» con la escena activa dirty (sin pasar por la confirmación
//! de cambio) o al confirmar con el dirty desfasado y el motor responde
//! `editor_scene_switch_blocked`. La escena no cambia; guardar el proyecto
//! limpia el undo en el motor y el usuario puede reintentar el cambio.

use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::components::{self as ui_kit, ModalButtonStyle};

const MODAL_WIDTH: f32 = 380.0;

/// Dibuja la modal si hay un cambio de escena bloqueado. Debe llamarse
/// después de los paneles para que el backdrop cubra toda la ventana.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    if !app.scenes.switch_blocked_notice {
        return;
    }
    let locale = app.cli.locale;
    let can_save = app.can_save();
    let mut save = false;
    let mut close = false;

    let modal = egui::Modal::new(egui::Id::new("editor_scene_switch_blocked_modal"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(MODAL_WIDTH);

            ui_kit::modal_title(ui, tr(locale, "Cannot switch scene"));
            ui.add_space(8.0);
            ui_kit::body_text(
                ui,
                tr(
                    locale,
                    "You have unsaved changes. Save the project before switching scenes.",
                ),
            );
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Primario primero en right_to_left: queda a la derecha.
                    if ui_kit::modal_button(
                        ui,
                        icons::FLOPPY_DISK,
                        tr(locale, "Save project"),
                        ModalButtonStyle::Primary,
                        130.0,
                        can_save,
                    ) {
                        save = true;
                    }

                    if ui_kit::modal_button(
                        ui,
                        icons::X,
                        tr(locale, "Cancel"),
                        ModalButtonStyle::Secondary,
                        100.0,
                        true,
                    ) {
                        close = true;
                    }
                });
            });
        });

    // Clic fuera de la modal o Esc.
    if modal.should_close() {
        close = true;
    }

    if save {
        app.scenes.switch_blocked_notice = false;
        app.begin_save(false);
    } else if close {
        app.scenes.switch_blocked_notice = false;
    }
}
