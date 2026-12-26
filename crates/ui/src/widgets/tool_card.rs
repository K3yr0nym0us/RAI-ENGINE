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
    tool_card(ui, icon, top, bottom, label, color, active, hint, false)
}

/// Same card with a marked hover, for grids where picking one acts at once.
#[allow(clippy::too_many_arguments)]
pub fn tool_card_click_highlight(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    label: &str,
    color: Color32,
    active: bool,
    hint: &str,
) -> bool {
    tool_card(ui, icon, top, bottom, label, color, active, hint, true)
}

#[allow(clippy::too_many_arguments)]
fn tool_card(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    label: &str,
    color: Color32,
    active: bool,
    hint: &str,
    emphasize: bool,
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
    let lit = emphasize && enabled && response.hovered();
    let fill = if lit {
        color.linear_multiply(0.35)
    } else if active {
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
        if lit {
            Stroke::new(2.0, Color32::WHITE)
        } else {
            Stroke::new(1.0, color.linear_multiply(alpha))
        },
        StrokeKind::Inside,
    );

    let center = rect.center();
    // The lit card turns its content white and grows the icon.
    let ink = if lit { Color32::WHITE } else { color };
    painter.text(
        center - egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        top,
        FontId::proportional(9.0),
        ink.linear_multiply(alpha),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(if lit { 25.0 } else { 20.0 }),
        ink.linear_multiply(alpha),
    );
    painter.text(
        center + egui::vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        bottom,
        FontId::proportional(9.0),
        ink.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(format!("{label} — {hint}"));
    clicked
}
