//! Game menu feedback on top of the plain HUD button: eased hover and focus,
//! a press sink, the selected tab underline and the value of a setting row.
//! Every colour comes from the element, so the editor's styles drive it.

use egui::epaint::{Shape, StrokeKind};
use egui::{Color32, Id, Rect, Stroke};
use rai_engine_core::player_ui::game_menu::{MenuRole, menu_role};

use super::snapshot::ButtonDraw;
use super::style::corner_radius;

/// Seconds the hover and focus feedback takes to ease in and out.
const EASE_S: f32 = 0.12;
/// Share of a setting row taken by its value.
const VALUE_SHARE: f32 = 0.42;

/// Animated state of one menu button this frame.
pub(super) struct Feedback {
    /// `0..=1` towards hovered or focused.
    pub lift: f32,
    /// `0..=1` towards held down.
    pub press: f32,
}

pub(super) fn feedback(ui: &egui::Ui, btn: &ButtonDraw, hovered: bool, pressed: bool) -> Feedback {
    let ctx = ui.ctx();
    let id = Id::new(("game_menu", &btn.screen_key, btn.id));
    Feedback {
        lift: ctx.animate_bool_with_time(id.with("lift"), hovered, EASE_S),
        press: ctx.animate_bool_with_time(id.with("press"), pressed, EASE_S * 0.5),
    }
}

/// The box as drawn: it grows a little when lifted and sinks when pressed.
pub(super) fn animated_rect(rect: Rect, feedback: &Feedback) -> Rect {
    let grow = rect.height() * (0.035 * feedback.lift - 0.06 * feedback.press);
    rect.expand(grow)
}

pub(super) fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
        channel(from.a(), to.a()),
    )
}

/// The element's border colour at full strength, for accents.
fn accent(btn: &ButtonDraw) -> Color32 {
    let [r, g, b, a] = btn.border_color.to_srgba_unmultiplied();
    let strength = if a == 0 { 0 } else { 255 };
    Color32::from_rgba_unmultiplied(r, g, b, strength)
}

/// Glow, side marker and tab underline.
pub(super) fn paint_accents(
    painter: &egui::Painter,
    btn: &ButtonDraw,
    rect: Rect,
    feedback: &Feedback,
) {
    let accent = accent(btn);
    let radius = btn.corner_radius;
    if feedback.lift > 0.0 {
        for ring in 1..=3 {
            let spread = ring as f32 * rect.height() * 0.035;
            painter.add(Shape::rect_stroke(
                rect.expand(spread),
                corner_radius(radius + spread),
                Stroke::new(
                    rect.height() * 0.035,
                    accent.gamma_multiply(0.22 * feedback.lift / ring as f32),
                ),
                StrokeKind::Middle,
            ));
        }
        painter.add(Shape::rect_stroke(
            rect,
            corner_radius(radius),
            Stroke::new(1.5, accent.gamma_multiply(feedback.lift)),
            StrokeKind::Inside,
        ));
    }
    if btn.value.is_some() && feedback.lift > 0.0 {
        let height = rect.height() * 0.58 * feedback.lift;
        let marker = Rect::from_center_size(
            egui::pos2(rect.left() + rect.height() * 0.16, rect.center().y),
            egui::vec2(rect.height() * 0.08, height),
        );
        painter.add(Shape::rect_filled(marker, corner_radius(4.0), accent));
    }
    if btn.selected_tab {
        let line = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - rect.height() * 0.07),
            egui::vec2(rect.width() * 0.62, rect.height() * 0.09),
        );
        painter.add(Shape::rect_filled(line, corner_radius(4.0), accent));
    }
}

fn value_area(rect: Rect) -> Rect {
    let pad = rect.height() * 0.2;
    Rect::from_min_max(
        egui::pos2(rect.right() - rect.width() * VALUE_SHARE, rect.top()),
        egui::pos2(rect.right() - pad, rect.bottom()),
    )
}

/// Which way a click on a setting row moves it: the left half of the value
/// goes back, anywhere else goes forward.
pub(super) fn click_direction(rect: Rect, x: f32) -> i32 {
    let area = value_area(rect);
    if x >= area.left() && x < area.center().x {
        -1
    } else {
        1
    }
}

/// Label on the left, `‹ value ›` on the right.
pub(super) fn paint_setting(
    painter: &egui::Painter,
    btn: &ButtonDraw,
    rect: Rect,
    value: &str,
    color: Color32,
    feedback: &Feedback,
) {
    let painter = painter.with_clip_rect(rect.expand(1.0));
    let pad = rect.height() * 0.42;
    painter.text(
        egui::pos2(rect.left() + pad, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &btn.text,
        btn.font_id.clone(),
        color,
    );
    let area = value_area(rect);
    painter.text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        value,
        btn.font_id.clone(),
        mix(color.gamma_multiply(0.82), color, feedback.lift),
    );
    // A key binding row waits for a key instead of stepping.
    let binds = matches!(
        menu_role(&btn.script_key),
        Some(MenuRole::Option(setting)) if setting.key_action().is_some()
    );
    if binds {
        return;
    }
    let chevron = accent(btn).gamma_multiply(0.45 + 0.55 * feedback.lift);
    for (x, align, glyph) in [
        (area.left(), egui::Align2::LEFT_CENTER, "‹"),
        (area.right(), egui::Align2::RIGHT_CENTER, "›"),
    ] {
        painter.text(
            egui::pos2(x, rect.center().y),
            align,
            glyph,
            egui::FontId::new(btn.font_id.size * 1.4, btn.font_id.family.clone()),
            chevron,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_half_of_the_value_steps_back() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 100.0));
        assert_eq!(click_direction(rect, 100.0), 1);
        assert_eq!(click_direction(rect, 600.0), -1);
        assert_eq!(click_direction(rect, 950.0), 1);
    }
}
