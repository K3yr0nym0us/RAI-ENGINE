//! Icon-only choice pill, with an optional quarter turn of the glyph.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

/// Width of [`pill_icon_click`]; its height is 24.
pub const PILL_ICON_WIDTH: f32 = 28.0;

/// Choice pill holding a single icon. `turned` rotates the glyph 90 degrees
/// (e.g. a phone lying on its side). Returns `true` when clicked.
pub fn pill_icon_click(
    ui: &mut egui::Ui,
    icon: &str,
    turned: bool,
    active: bool,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(PILL_ICON_WIDTH, 24.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let (fill, stroke, color) = if active {
        (
            crate::theme::INFO,
            crate::theme::INFO,
            crate::theme::WARNING_TEXT,
        )
    } else {
        (
            Color32::TRANSPARENT,
            crate::theme::OUTLINE_SECONDARY,
            crate::theme::OUTLINE_SECONDARY,
        )
    };
    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    let color = color.linear_multiply(alpha);
    let galley = painter.layout_no_wrap(icon.to_owned(), FontId::proportional(15.0), color);
    let angle = if turned {
        -std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    painter.add(
        egui::epaint::TextShape::new(rect.center() - galley.size() * 0.5, galley, color)
            .with_angle_and_anchor(angle, Align2::CENTER_CENTER),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}
