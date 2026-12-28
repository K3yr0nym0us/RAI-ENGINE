//! Library card: preview, name and state badge of a model or a texture.

use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind,
    TextureHandle, pos2, vec2,
};

use crate::theme;

/// Side of a library card.
pub const ASSET_CARD_SIZE: f32 = 104.0;
/// Side of the preview inside the card.
pub const ASSET_PREVIEW_SIZE: f32 = 64.0;

pub struct AssetCard<'a> {
    /// Already shortened to fit the card.
    pub name: &'a str,
    pub preview: Option<&'a TextureHandle>,
    /// Glyph shown while there is no preview.
    pub placeholder: Option<(&'a str, Color32)>,
    /// Small state glyph under the name.
    pub badge: Option<(&'a str, Color32)>,
    pub selected: bool,
}

/// Paints a fixed [`ASSET_CARD_SIZE`] card. Returns its response and the
/// preview rect, for overlays such as a spinner or a corner action.
pub fn asset_card(ui: &mut egui::Ui, card: AssetCard<'_>) -> (Response, Rect) {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(ASSET_CARD_SIZE), Sense::click());
    let fill = if response.hovered() {
        Color32::from_white_alpha(12)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if card.selected {
        Stroke::new(2.0, theme::ACCENT)
    } else {
        Stroke::new(1.0, theme::OUTLINE_SECONDARY)
    };
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        CornerRadius::same(8),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    let preview = Rect::from_center_size(
        pos2(rect.center().x, rect.min.y + 6.0 + ASSET_PREVIEW_SIZE * 0.5),
        vec2(ASSET_PREVIEW_SIZE, ASSET_PREVIEW_SIZE),
    );
    if let Some(texture) = card.preview {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(texture.id(), preview, uv, Color32::WHITE);
    } else if let Some((icon, color)) = card.placeholder {
        painter.text(
            preview.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(26.0),
            color,
        );
    }
    painter.text(
        pos2(rect.center().x, rect.max.y - 18.0),
        Align2::CENTER_CENTER,
        card.name,
        FontId::proportional(10.5),
        theme::TEXT,
    );
    if let Some((icon, color)) = card.badge {
        painter.text(
            pos2(rect.center().x, rect.max.y - 7.0),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(9.0),
            color,
        );
    }
    (response, preview)
}
