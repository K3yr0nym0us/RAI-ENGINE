//! Square image tile for texture pickers.

use egui::{Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2, pos2};

use crate::theme;

/// Side of a [`texture_tile`] in points.
pub const TEXTURE_TILE_SIZE: f32 = 52.0;

/// Fixed 52×52 thumbnail button with a selection border and a name tooltip.
/// Shows an empty box while `texture` is still loading.
pub fn texture_tile(
    ui: &mut egui::Ui,
    texture: Option<&TextureHandle>,
    selected: bool,
    name: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(TEXTURE_TILE_SIZE), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name);
    let radius = CornerRadius::same(4);
    if let Some(texture) = texture {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), rect.shrink(2.0), uv, Color32::WHITE);
    }
    let stroke = if selected {
        Stroke::new(2.0, theme::ACCENT)
    } else if response.hovered() {
        Stroke::new(1.0, theme::TEXT)
    } else {
        Stroke::new(1.0, theme::BORDER)
    };
    ui.painter()
        .rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    response.clicked()
}
