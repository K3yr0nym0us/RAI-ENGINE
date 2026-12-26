//! Context menu: a bordered box of flat text rows (icon + label in one colour,
//! hover highlight, no filled buttons).

use egui::{Align2, Color32, CornerRadius, FontId, Response, Sense, Stroke, Ui, vec2};

use crate::theme;

const ROW_HEIGHT: f32 = 28.0;
const ROW_PADDING: f32 = 8.0;
const ICON_COLUMN: f32 = 22.0;

/// The box around the rows.
pub fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SIDEBAR_BG)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
}

/// One full-width row. A disabled row is dimmed and never reports a click.
pub fn menu_row(ui: &mut Ui, icon: &str, label: &str, color: Color32, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let color = if enabled {
        color
    } else {
        color.gamma_multiply(0.4)
    };
    let painter = ui.painter();
    if enabled && response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(4), theme::ACCORDION_HEADER_HOVER);
    }
    let left = rect.left_center() + vec2(ROW_PADDING, 0.0);
    painter.text(
        left,
        Align2::LEFT_CENTER,
        icon,
        FontId::proportional(15.0),
        color,
    );
    painter.text(
        left + vec2(ICON_COLUMN, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        color,
    );
    response
}

/// Divider between groups of rows.
pub fn menu_divider(ui: &mut Ui) {
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, pos2};

    fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        }
    }

    /// Runs one frame with the menu centred and reports whether the row fired.
    fn frame(ctx: &egui::Context, events: Vec<Event>, enabled: bool) -> (bool, Pos2) {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut result = (false, Pos2::ZERO);
        let mut output = ctx.run_ui(input, |ui| {
            egui::Area::new(egui::Id::new("menu_test"))
                .pivot(Align2::CENTER_CENTER)
                .fixed_pos(pos2(200.0, 150.0))
                .show(ui.ctx(), |ui| {
                    ui.set_width(160.0);
                    let row = menu_row(ui, "x", "Copy", theme::TEXT, enabled);
                    result = (row.clicked(), row.rect.center());
                });
        });
        output.textures_delta.clear();
        result
    }

    #[test]
    fn the_right_click_that_opens_the_menu_cannot_trigger_a_row() {
        let ctx = egui::Context::default();
        let centre = pos2(200.0, 150.0);
        // Pressed before the menu existed, released over its row.
        frame(
            &ctx,
            vec![button(centre, PointerButton::Secondary, true)],
            true,
        );
        let (clicked, _) = frame(
            &ctx,
            vec![button(centre, PointerButton::Secondary, false)],
            true,
        );
        assert!(!clicked);
    }

    #[test]
    fn only_an_enabled_row_reports_a_primary_click() {
        for enabled in [true, false] {
            let ctx = egui::Context::default();
            frame(&ctx, Vec::new(), enabled);
            let (_, row) = frame(&ctx, Vec::new(), enabled);
            frame(
                &ctx,
                vec![
                    Event::PointerMoved(row),
                    button(row, PointerButton::Primary, true),
                ],
                enabled,
            );
            let (clicked, _) = frame(
                &ctx,
                vec![button(row, PointerButton::Primary, false)],
                enabled,
            );
            assert_eq!(clicked, enabled);
        }
    }
}
