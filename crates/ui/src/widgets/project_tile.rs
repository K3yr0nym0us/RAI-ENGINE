//! Selectable project/folder tile for wrapping grids.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind, Vec2};

use crate::theme;

/// Default width of a [`project_tile`] in points.
pub const PROJECT_TILE_WIDTH: f32 = 96.0;
/// Default height of a [`project_tile`] in points.
pub const PROJECT_TILE_HEIGHT: f32 = 112.0;
const TILE_ICON_SIZE: f32 = 40.0;
const TILE_NAME_SIZE: f32 = 12.0;
const TILE_KIND_SIZE: f32 = 10.0;
const TILE_PADDING: f32 = 8.0;
const TILE_RADIUS: u8 = 6;

/// A fixed-size selectable tile: large icon on top, name and kind below.
///
/// Returns the tile response. Use `response.clicked()` to select and
/// `response.double_clicked()` to open. `hover_text` is shown as tooltip
/// (full name/path).
pub fn project_tile(
    ui: &mut egui::Ui,
    icon: &str,
    name: &str,
    kind: &str,
    hover_text: &str,
    selected: bool,
) -> egui::Response {
    project_tile_sized(
        ui,
        icon,
        name,
        kind,
        hover_text,
        selected,
        Vec2::new(PROJECT_TILE_WIDTH, PROJECT_TILE_HEIGHT),
    )
}

/// Sized variant of [`project_tile`].
pub fn project_tile_sized(
    ui: &mut egui::Ui,
    icon: &str,
    name: &str,
    kind: &str,
    hover_text: &str,
    selected: bool,
    size: Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hover_text);

    let hovered = response.hovered();
    let (fill, stroke) = if selected {
        (
            theme::SCENE_ACTIVE_BG,
            Stroke::new(1.0, theme::SCENE_ACTIVE_TEXT),
        )
    } else if hovered {
        (
            theme::ACCENT.linear_multiply(0.10),
            Stroke::new(1.0, theme::BORDER),
        )
    } else {
        (Color32::TRANSPARENT, Stroke::new(1.0, Color32::TRANSPARENT))
    };

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(TILE_RADIUS),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    let icon_color = if selected {
        theme::SCENE_ACTIVE_TEXT
    } else {
        theme::WARNING
    };
    let icon_center = egui::pos2(
        rect.center().x,
        rect.top() + TILE_PADDING + TILE_ICON_SIZE * 0.5,
    );
    painter.text(
        icon_center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(TILE_ICON_SIZE),
        icon_color,
    );

    let text_width = (rect.width() - TILE_PADDING * 2.0).max(0.0);
    let name_top = rect.top() + TILE_PADDING + TILE_ICON_SIZE + 8.0;
    let name_font = FontId::proportional(TILE_NAME_SIZE);
    let name_draw = truncate_to_width(ui, name, &name_font, text_width);
    let name_color = theme::TEXT;
    painter.text(
        egui::pos2(rect.center().x, name_top),
        Align2::CENTER_TOP,
        name_draw,
        name_font,
        name_color,
    );

    if !kind.is_empty() {
        let kind_top = name_top + TILE_NAME_SIZE + 6.0;
        let kind_color = if selected {
            theme::SCENE_ACTIVE_TEXT
        } else {
            theme::TEXT_MUTED
        };
        painter.text(
            egui::pos2(rect.center().x, kind_top),
            Align2::CENTER_TOP,
            kind,
            FontId::proportional(TILE_KIND_SIZE),
            kind_color,
        );
    }

    response
}

fn truncate_to_width(ui: &egui::Ui, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str(ellipsis);
        let galley = ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), Color32::WHITE);
        if galley.size().x > max_width {
            if out.is_empty() {
                return ellipsis.to_owned();
            }
            let mut trimmed = out;
            trimmed.push_str(ellipsis);
            return trimmed;
        }
        out.push(ch);
    }
    out
}
