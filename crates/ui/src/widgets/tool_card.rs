//! Tarjeta de herramienta clicable.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

/// Tarjeta de herramienta clicable. Devuelve `true` si se pulsó.
pub fn tool_card_click(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    label: &str,
    color: Color32,
    active: bool,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.5 };
    let fill = if active {
        color.linear_multiply(0.22)
    } else if response.hovered() && enabled {
        color.linear_multiply(0.10)
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill,
        Stroke::new(1.0, color.linear_multiply(alpha)),
        StrokeKind::Inside,
    );

    let center = rect.center();
    painter.text(
        center - egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        top,
        FontId::proportional(9.0),
        color.linear_multiply(alpha),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(20.0),
        color.linear_multiply(alpha),
    );
    painter.text(
        center + egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        bottom,
        FontId::proportional(9.0),
        color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(format!("{label} — {hint}"));
    clicked
}
