//! Aviso de que la validación de Vulkan solo cambia al reiniciar el motor.
//!
//! La capa se elige al crear la `VkInstance`, así que el check «Vulkan» de la
//! consola guarda la preferencia y esta modal explica cuándo se aplica.

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::i18n::tr;
use crate::editor::theme;

use super::widgets;

/// Dibuja la modal si el último cambio de validación requiere reinicio.
/// Debe llamarse después de los paneles para que el backdrop cubra la ventana.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    if !app.vulkan_restart_notice {
        return;
    }
    let locale = app.cli.locale;
    let mut close = false;

    let modal = egui::Modal::new(egui::Id::new("editor_vulkan_restart_modal"))
        .frame(
            egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
                .fill(theme::SIDEBAR_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(420.0);

            ui.label(
                RichText::new(tr(locale, "Restart required"))
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(tr(
                    locale,
                    "This change will only take effect after restarting the engine.",
                ))
                .size(13.0)
                .color(theme::TEXT),
            );
            ui.add_space(6.0);
            widgets::tiny(
                ui,
                tr(
                    locale,
                    "Vulkan picks the validation layer when it creates the VkInstance: changing it live would require recreating the graphics device and swapchain. The setting is saved and applied on the next start.",
                ),
            );
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::modal_button(
                        ui,
                        icons::CHECK,
                        tr(locale, "Got it"),
                        widgets::ModalButtonStyle::Primary,
                        110.0,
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
    if close {
        app.vulkan_restart_notice = false;
    }
}
