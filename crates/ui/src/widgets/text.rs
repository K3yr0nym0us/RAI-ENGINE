//! Textos auxiliares: captions, notas, hints y etiquetas.

use egui::RichText;

pub fn caption(ui: &mut egui::Ui, label: &str) {
    ui.label(
        RichText::new(label)
            .size(12.0)
            .strong()
            .color(crate::theme::TEXT_MUTED),
    );
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .italics()
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Nota pequeña del sidebar derecho (React: 0.72rem).
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.0)
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Fila de carga: spinner pequeño + texto tenue. Para acciones en curso que
/// bloquean temporalmente un control.
pub fn inline_loader(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        ui.label(
            RichText::new(text)
                .size(10.0)
                .color(crate::theme::TEXT_MUTED),
        );
    });
}

/// Nota aún más pequeña (React: 0.68rem).
pub fn tiny(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(9.5)
            .color(crate::theme::TEXT_MUTED),
    );
}

/// Fila `label ... valor` con el valor a la derecha en color info.
pub fn label_value(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(12.0)
                .color(crate::theme::TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).color(crate::theme::INFO));
        });
    });
}

/// Etiquetas extremas de un range (p. ej. Nítido / Suave).
pub fn range_end_labels(ui: &mut egui::Ui, left: &str, right: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(left)
                .size(9.5)
                .color(crate::theme::TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(right)
                    .size(9.5)
                    .color(crate::theme::TEXT_MUTED),
            );
        });
    });
}

/// Single-line body text truncated with an ellipsis when it does not fit.
pub fn body_text_truncated(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(13.0).color(crate::theme::TEXT)).truncate())
}
