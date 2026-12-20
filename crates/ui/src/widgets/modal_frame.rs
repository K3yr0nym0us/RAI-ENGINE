//! Marco y textos de las modales nativas.

use egui::RichText;

/// Marco de cuerpo de modal nativa: fondo `PANEL_BG` y padding 16.
pub fn modal_panel<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(crate::theme::PANEL_BG)
        .inner_margin(egui::Margin::same(16))
        .show(ui, add_contents)
}

/// Título de modal (15 px, strong, `TEXT`). No uses `ui.heading`.
pub fn modal_title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(15.0)
            .strong()
            .color(crate::theme::TEXT),
    );
}

/// Párrafo de cuerpo de modal (13 px, `TEXT`).
pub fn body_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(crate::theme::TEXT));
}

/// Texto de error/aviso en `theme::DANGER` (13 px). No uses `ui.colored_label`.
pub fn danger_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(crate::theme::DANGER));
}
