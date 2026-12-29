//! Card that is only an image, with its controls laid over two scrim bars.

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::theme;

/// Height of an [`image_card`]; it spans the available width.
pub const IMAGE_CARD_HEIGHT: f32 = 128.0;
/// Height of the control bars at the top and bottom of an [`image_card`].
pub const IMAGE_CARD_BAR_HEIGHT: f32 = 32.0;
/// Margin between a bar and its controls.
pub const IMAGE_CARD_PADDING: egui::Vec2 = egui::Vec2::new(6.0, 4.0);
/// Side of an [`overlay_icon_button`].
pub const OVERLAY_BUTTON_SIZE: f32 = 24.0;
/// Text size of [`overlay_label`].
pub const OVERLAY_LABEL_SIZE: f32 = 13.0;
/// Width reserved by [`overlay_figure`], so a slider beside it does not jitter.
pub const OVERLAY_FIGURE_WIDTH: f32 = 36.0;

/// Background of an [`image_card`].
pub enum ImageCardArt<'a> {
    Texture(&'a egui::TextureHandle),
    Loading,
    Empty,
}

/// Areas of a drawn [`image_card`].
#[derive(Debug, Clone, Copy)]
pub struct ImageCardAreas {
    pub card: Rect,
    /// Bar for controls.
    pub top: Rect,
    /// Free image between the bars: the only part that takes [`image_card_action`].
    pub middle: Rect,
    /// Bar for controls.
    pub bottom: Rect,
}

/// Paints the card. `dimmed` veils the image of something switched off.
/// Controls go on the returned areas afterwards.
pub fn image_card(ui: &mut egui::Ui, art: ImageCardArt<'_>, dimmed: bool) -> ImageCardAreas {
    let (card, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), IMAGE_CARD_HEIGHT),
        Sense::hover(),
    );
    let top = Rect::from_min_max(
        card.min,
        pos2(card.max.x, card.min.y + IMAGE_CARD_BAR_HEIGHT),
    );
    let bottom = Rect::from_min_max(
        pos2(card.min.x, card.max.y - IMAGE_CARD_BAR_HEIGHT),
        card.max,
    );
    let middle = Rect::from_min_max(top.left_bottom(), bottom.right_top());
    let painter = ui.painter();
    match art {
        ImageCardArt::Texture(texture) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), card, uv, Color32::WHITE);
        }
        ImageCardArt::Loading => {
            painter.rect_filled(card, 3.0, theme::ACCORDION_BG);
            egui::Spinner::new().size(16.0).paint_at(
                ui,
                Rect::from_center_size(middle.center(), vec2(16.0, 16.0)),
            );
        }
        ImageCardArt::Empty => {
            painter.rect_filled(card, 3.0, theme::ACCORDION_BG);
            painter.text(
                middle.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(18.0),
                theme::TEXT_MUTED,
            );
        }
    }
    let painter = ui.painter();
    if dimmed {
        painter.rect_filled(card, 3.0, theme::IMAGE_DIM);
    }
    painter.rect_filled(top, 0.0, theme::IMAGE_SCRIM);
    painter.rect_filled(bottom, 0.0, theme::IMAGE_SCRIM);
    painter.rect_stroke(
        card,
        3.0,
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    ImageCardAreas {
        card,
        top,
        middle,
        bottom,
    }
}

/// Click on the free image of a card. Hovering veils it and shows `icon`; the
/// tooltip opens outside the card so it never covers its controls.
pub fn image_card_action(
    ui: &mut egui::Ui,
    areas: &ImageCardAreas,
    id_salt: impl egui::AsIdSalt,
    icon: Option<&str>,
    hint: &str,
) -> bool {
    let response = ui
        .interact(areas.middle, ui.id().with(id_salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered()
        && let Some(icon) = icon
    {
        ui.painter()
            .rect_filled(areas.middle, 0.0, theme::IMAGE_SCRIM);
        ui.painter().text(
            areas.middle.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(20.0),
            theme::TEXT,
        );
    }
    let mut tooltip = egui::Tooltip::for_enabled(&response);
    tooltip.popup = tooltip
        .popup
        .anchor(areas.card)
        .align(egui::RectAlign::TOP)
        .align_alternatives(&[egui::RectAlign::BOTTOM]);
    tooltip.show(|ui| {
        ui.label(hint);
    });
    response.clicked()
}

/// One row inside a card bar: `trailing` is laid from the right edge and
/// `leading` takes the width left.
pub fn image_card_row(
    ui: &mut egui::Ui,
    bar: Rect,
    trailing: impl FnOnce(&mut egui::Ui),
    leading: impl FnOnce(&mut egui::Ui),
) {
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(IMAGE_CARD_PADDING))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    trailing(&mut row);
    row.with_layout(egui::Layout::left_to_right(egui::Align::Center), leading);
}

/// Icon button (24×24) over an image, on its own backing.
pub fn overlay_icon_button(ui: &mut egui::Ui, icon: &str, hint: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        vec2(OVERLAY_BUTTON_SIZE, OVERLAY_BUTTON_SIZE),
        Sense::click(),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let border = if response.hovered() {
        theme::TEXT
    } else {
        theme::OUTLINE_SECONDARY
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        theme::IMAGE_SCRIM,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        theme::TEXT,
    );
    let clicked = response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Single-line truncated name over an image; muted when `active` is false.
pub fn overlay_label(ui: &mut egui::Ui, text: &str, active: bool) {
    let color = if active {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .size(OVERLAY_LABEL_SIZE)
                .color(color),
        )
        .truncate()
        .selectable(false),
    );
}

/// Fixed-width, right-aligned figure over an image.
pub fn overlay_figure(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(OVERLAY_FIGURE_WIDTH, OVERLAY_BUTTON_SIZE),
        Sense::hover(),
    );
    ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        text,
        FontId::proportional(12.0),
        theme::TEXT,
    );
}
