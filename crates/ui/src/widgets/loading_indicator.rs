//! Loading indicator: spinning logo followed by a text whose letters bob in a
//! travelling wave.

use std::f64::consts::TAU;

use egui::emath::Rot2;
use egui::{Color32, FontId, Mesh, Rect, Shape, TextureId, pos2, vec2};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme;

const LOGO_SIZE: f32 = 40.0;
const LOGO_GAP: f32 = 12.0;
const FONT_SIZE: f32 = 16.0;
/// Seconds per logo turn.
const SPIN_PERIOD: f64 = 2.0;
/// Seconds per bob of a letter.
const WAVE_PERIOD: f64 = 1.2;
/// Letters spanned by one wave.
const WAVE_LENGTH: f64 = 10.0;
/// Highest distance of a letter from its baseline, in points.
const WAVE_AMPLITUDE: f32 = 3.0;

/// Logo rotation in radians, clockwise, in `[0, TAU)`.
fn spin_angle(time: f64) -> f32 {
    ((time / SPIN_PERIOD).rem_euclid(1.0) * TAU) as f32
}

/// Vertical offset of the letter at `index`; the wave travels to the right.
fn wave_offset(index: usize, time: f64) -> f32 {
    let phase = (time / WAVE_PERIOD - index as f64 / WAVE_LENGTH).rem_euclid(1.0);
    -WAVE_AMPLITUDE * (phase * TAU).sin() as f32
}

/// Graphemes of `text` with the index of their first `char`, which is also the
/// index of their first glyph in a single-line galley.
fn graphemes(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.graphemes(true).scan(0, |next, grapheme| {
        let start = *next;
        *next += grapheme.chars().count();
        Some((start, grapheme))
    })
}

/// Paints the animated group centred in `area` (40 points high) and asks for
/// the next frame, so call it only while loading. Without a `logo` only the
/// text is shown.
pub fn loading_indicator(ui: &mut egui::Ui, area: Rect, logo: Option<TextureId>, text: &str) {
    let time = ui.input(|input| input.time);
    ui.ctx().request_repaint();
    let painter = ui.painter_at(area);
    let font = FontId::proportional(FONT_SIZE);
    let color = theme::TEXT_MUTED;
    let line = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let logo_width = logo.map_or(0.0, |_| LOGO_SIZE + LOGO_GAP);
    let left = area.center().x - (logo_width + line.size().x) * 0.5;
    let top = area.center().y - line.size().y * 0.5;

    if let Some(texture) = logo {
        let center = pos2(left + LOGO_SIZE * 0.5, area.center().y);
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, vec2(LOGO_SIZE, LOGO_SIZE)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        mesh.rotate(Rot2::from_angle(spin_angle(time)), center);
        painter.add(Shape::mesh(mesh));
    }

    let Some(row) = line.rows.first() else {
        return;
    };
    let origin = pos2(left + logo_width, top) + row.pos.to_vec2();
    for (index, (start, grapheme)) in graphemes(text).enumerate() {
        if grapheme.trim().is_empty() {
            continue;
        }
        let letter = painter.layout_no_wrap(grapheme.to_owned(), font.clone(), color);
        let (Some(placed), Some(own)) = (
            row.glyphs.get(start),
            letter.rows.first().and_then(|row| row.glyphs.first()),
        ) else {
            continue;
        };
        // Matching the glyph positions keeps the advances and the baseline of
        // the whole line, also with fallback fonts.
        let position = origin + (placed.pos - own.pos) + vec2(0.0, wave_offset(index, time));
        painter.galley(position, letter, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_turns_once_per_period() {
        assert_eq!(spin_angle(0.0), 0.0);
        assert!((spin_angle(SPIN_PERIOD * 0.25) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((spin_angle(SPIN_PERIOD * 7.5) - std::f32::consts::PI).abs() < 1e-5);
    }

    #[test]
    fn wave_is_bounded_and_travels_to_the_right() {
        let delay = WAVE_PERIOD / WAVE_LENGTH;
        for step in 0..200 {
            let time = f64::from(step) * 0.037;
            assert!(wave_offset(3, time).abs() <= WAVE_AMPLITUDE);
            assert!((wave_offset(3, time) - wave_offset(4, time + delay)).abs() < 1e-4);
        }
        assert!((wave_offset(0, WAVE_PERIOD * 0.25) + WAVE_AMPLITUDE).abs() < 1e-5);
    }

    #[test]
    fn graphemes_keep_the_glyph_index_of_their_first_char() {
        // Decomposed accent: one grapheme, two chars.
        let parts: Vec<_> = graphemes("Ae\u{301}3D引擎").collect();
        assert_eq!(
            parts,
            [
                (0, "A"),
                (1, "e\u{301}"),
                (3, "3"),
                (4, "D"),
                (5, "引"),
                (6, "擎")
            ]
        );
    }

    #[test]
    fn paints_logo_and_one_shape_per_visible_letter() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 200.0));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            loading_indicator(ui, area, Some(TextureId::User(1)), "Iniciar 3D");
        });
        output.textures_delta.clear();
        let count = |matches: fn(&Shape) -> bool| {
            output.shapes.iter().filter(|s| matches(&s.shape)).count()
        };
        assert_eq!(count(|shape| matches!(shape, Shape::Mesh(_))), 1);
        assert_eq!(count(|shape| matches!(shape, Shape::Text(_))), 9);
    }
}
