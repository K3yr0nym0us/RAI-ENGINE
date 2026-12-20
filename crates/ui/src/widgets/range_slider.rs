//! Slider de rango estilo Bootstrap.

use egui::{Color32, Sense};

/// Range de Bootstrap interactivo. Devuelve `true` si el valor cambió.
pub fn range_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
) -> bool {
    range_slider_impl(ui, value, min, max, step, accent, true)
}

/// Igual que `range_slider` pero sin el tooltip de valor al pasar el cursor.
pub fn range_slider_no_tooltip(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
) -> bool {
    range_slider_impl(ui, value, min, max, step, accent, false)
}

fn range_slider_impl(
    ui: &mut egui::Ui,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    accent: Color32,
    tooltip: bool,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let mut changed = false;
    if enabled
        && (response.dragged() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let t = ((pointer.x - rect.left() - 6.0) / (rect.width() - 12.0)).clamp(0.0, 1.0);
        let raw = min + t * (max - min);
        let snapped = if step > 0.0 {
            (raw / step).round() * step
        } else {
            raw
        };
        let next = snapped.clamp(min, max);
        if (next - *value).abs() > 1e-6 {
            *value = next;
            changed = true;
        }
    }

    let alpha = if enabled { 1.0 } else { 0.5 };
    let painter = ui.painter();
    let y = rect.center().y;
    let track = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, y - 2.0),
        egui::pos2(rect.right() - 6.0, y + 2.0),
    );
    painter.rect_filled(
        track,
        egui::CornerRadius::same(2),
        crate::theme::RANGE_TRACK.linear_multiply(alpha),
    );

    let t = if (max - min).abs() > f32::EPSILON {
        ((*value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = rect.left() + 6.0 + (rect.width() - 12.0) * t;
    painter.circle_filled(egui::pos2(x, y), 6.5, accent.linear_multiply(alpha));

    if tooltip {
        let _ = response.on_hover_text(format!("{value:.2}"));
    }
    changed
}
