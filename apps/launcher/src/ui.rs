//! Launcher view: centered logo, project cards, language toggle and footer.

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Rect, Sense, Stroke,
    StrokeKind, Vec2, pos2, vec2,
};

use crate::i18n::{self, Locale};
use crate::project::ProjectType;
use crate::theme;
use crate::updater::{UpdatePhase, UpdateStatus};

pub enum UiAction {
    NewProject(ProjectType),
    OpenSave,
    ApplyUpdate,
}

#[derive(Clone, Copy)]
enum CardIcon {
    Open,
    TwoD,
    ThreeD,
}

struct CardContent {
    accent: Color32,
    icon: CardIcon,
    badge: &'static str,
    title: &'static str,
    description: &'static str,
}

const ROW_WIDTH: f32 = 3.0 * theme::CARD_WIDTH
    + 3.0 * theme::CARD_GAP
    + theme::SEPARATOR_WIDTH
    + 2.0 * theme::SEPARATOR_MARGIN;

/// Draws the whole launcher UI and returns the user's action, if any.
pub fn show(
    ui: &mut egui::Ui,
    logo: &egui::TextureHandle,
    locale: &mut Locale,
    update: &UpdateStatus,
    error: Option<&str>,
) -> Option<UiAction> {
    let screen = ui.max_rect();
    ui.painter()
        .rect_filled(screen, CornerRadius::ZERO, theme::BACKGROUND);

    let mut action = None;
    if language_toggle(ui, screen, locale) {
        *locale = locale.toggle();
        if let Err(error) = rer_engine_core::preferences::save_locale(locale.as_str()) {
            eprintln!("[launcher] no se pudo guardar el idioma: {error}");
        }
    }

    if let Some(message) = error {
        let banner = wrapped(
            ui,
            message,
            FontId::new(theme::UPDATE_FONT_SIZE, FontFamily::Proportional),
            theme::ERROR,
            (screen.width() - 80.0).max(240.0),
            18.0,
        );
        paint_centered_block(
            ui.painter(),
            screen.center().x,
            screen.top() + 20.0,
            &banner,
        );
    }

    let subtitle = single_line(
        ui,
        i18n::select_project_title(*locale),
        bold(theme::SUBTITLE_FONT_SIZE),
        theme::MUTED,
        theme::SUBTITLE_LETTER_SPACING,
        theme::SUBTITLE_FONT_SIZE * 1.5,
    );
    let footer = single_line(
        ui,
        i18n::FOOTER_TEXT,
        FontId::new(theme::FOOTER_FONT_SIZE, FontFamily::Proportional),
        theme::FOOTER,
        theme::FOOTER_LETTER_SPACING,
        theme::FOOTER_FONT_SIZE * 1.5,
    );
    let update_line = update_text(*locale, update);
    let update_height = update_line
        .as_ref()
        .map_or(0.0, |_| theme::UPDATE_FONT_SIZE * 1.5);

    let subtitle_height = subtitle.size().y;
    let footer_height = footer.size().y;
    let total_height = theme::LOGO_SIZE
        + theme::LOGO_MARGIN_BOTTOM
        + theme::SUBTITLE_MARGIN_TOP
        + subtitle_height
        + theme::SUBTITLE_MARGIN_BOTTOM
        + theme::CARD_HEIGHT
        + theme::FOOTER_MARGIN_TOP
        + footer_height
        + if update_line.is_some() {
            theme::UPDATE_MARGIN_TOP + update_height
        } else {
            0.0
        };

    let content_top = screen.top() + ((screen.height() - total_height) * 0.5).max(0.0);
    let center_x = screen.center().x;

    let logo_rect = Rect::from_min_size(
        pos2(center_x - theme::LOGO_SIZE * 0.5, content_top),
        vec2(theme::LOGO_SIZE, theme::LOGO_SIZE),
    );
    ui.painter().image(
        logo.id(),
        logo_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );

    let subtitle_top =
        content_top + theme::LOGO_SIZE + theme::LOGO_MARGIN_BOTTOM + theme::SUBTITLE_MARGIN_TOP;
    paint_centered(ui.painter(), center_x, subtitle_top, &subtitle);

    let cards_top = subtitle_top + subtitle_height + theme::SUBTITLE_MARGIN_BOTTOM;
    let row_left = center_x - ROW_WIDTH * 0.5;

    let open_left = row_left;
    let separator_left = open_left + theme::CARD_WIDTH + theme::CARD_GAP + theme::SEPARATOR_MARGIN;
    let two_d_left =
        separator_left + theme::SEPARATOR_WIDTH + theme::SEPARATOR_MARGIN + theme::CARD_GAP;
    let three_d_left = two_d_left + theme::CARD_WIDTH + theme::CARD_GAP;

    let card_rect = |left: f32| {
        Rect::from_min_size(
            pos2(left, cards_top),
            vec2(theme::CARD_WIDTH, theme::CARD_HEIGHT),
        )
    };

    let separator = Rect::from_min_size(
        pos2(separator_left, cards_top),
        vec2(theme::SEPARATOR_WIDTH, theme::CARD_HEIGHT),
    );
    ui.painter()
        .rect_filled(separator, CornerRadius::same(1), theme::BORDER);

    let open = CardContent {
        accent: theme::ACCENT,
        icon: CardIcon::Open,
        badge: i18n::open_badge(*locale),
        title: i18n::open_title(*locale),
        description: i18n::open_description(*locale),
    };
    if draw_card(
        ui,
        card_rect(open_left),
        Id::new("launcher-card-open"),
        &open,
    ) {
        action = Some(UiAction::OpenSave);
    }

    let two_d = CardContent {
        accent: theme::ACCENT_2D,
        icon: CardIcon::TwoD,
        badge: "2D",
        title: i18n::two_d_title(*locale),
        description: i18n::two_d_description(*locale),
    };
    if draw_card(
        ui,
        card_rect(two_d_left),
        Id::new("launcher-card-2d"),
        &two_d,
    ) {
        action = Some(UiAction::NewProject(ProjectType::TwoD));
    }

    let three_d = CardContent {
        accent: theme::ACCENT_3D,
        icon: CardIcon::ThreeD,
        badge: "3D",
        title: i18n::three_d_title(*locale),
        description: i18n::three_d_description(*locale),
    };
    if draw_card(
        ui,
        card_rect(three_d_left),
        Id::new("launcher-card-3d"),
        &three_d,
    ) {
        action = Some(UiAction::NewProject(ProjectType::ThreeD));
    }

    let footer_top = cards_top + theme::CARD_HEIGHT + theme::FOOTER_MARGIN_TOP;
    paint_centered(ui.painter(), center_x, footer_top, &footer);

    if action.is_none()
        && let Some(text) = &update_line
        && let Some(update_action) = update_line_action(
            ui,
            center_x,
            footer_top + footer_height + theme::UPDATE_MARGIN_TOP,
            text,
            update,
            *locale,
        )
    {
        action = Some(update_action);
    }

    action
}

/// Paints the update status under the footer. Only "ready" is clickable.
fn update_line_action(
    ui: &mut egui::Ui,
    center_x: f32,
    top: f32,
    text: &str,
    update: &UpdateStatus,
    locale: Locale,
) -> Option<UiAction> {
    let ready = matches!(update.phase, UpdatePhase::Ready);
    let failed = matches!(update.phase, UpdatePhase::Failed);
    let color = if ready {
        theme::TOGGLE_TEXT
    } else if failed {
        theme::ERROR
    } else {
        theme::FOOTER
    };
    let galley = single_line(
        ui,
        text,
        FontId::new(theme::UPDATE_FONT_SIZE, FontFamily::Proportional),
        color,
        0.03 * theme::UPDATE_FONT_SIZE,
        theme::UPDATE_FONT_SIZE * 1.5,
    );
    let rect = Rect::from_min_size(pos2(center_x - galley.size().x * 0.5, top), galley.size());

    let mut clicked = false;
    if ready {
        let response = ui
            .interact(
                rect.expand2(vec2(8.0, 3.0)),
                Id::new("launcher-update-status"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(i18n::update_restart_tooltip(locale));
        clicked = response.clicked();
        if response.hovered() {
            ui.painter().line_segment(
                [
                    pos2(rect.left(), rect.bottom() + 1.0),
                    pos2(rect.right(), rect.bottom() + 1.0),
                ],
                Stroke::new(1.0, theme::TOGGLE_TEXT_HOVER),
            );
        }
    } else if failed {
        let response = ui
            .interact(
                rect.expand2(vec2(8.0, 3.0)),
                Id::new("launcher-update-status"),
                Sense::hover(),
            )
            .on_hover_text(i18n::update_failed_tooltip(locale));
        if let Some(detail) = &update.error {
            response.on_hover_text(detail);
        }
    }

    paint_centered(ui.painter(), center_x, top, &galley);
    clicked.then_some(UiAction::ApplyUpdate)
}

fn update_text(locale: Locale, update: &UpdateStatus) -> Option<String> {
    match &update.phase {
        UpdatePhase::Disabled | UpdatePhase::Idle => None,
        UpdatePhase::Checking => Some(i18n::update_checking(locale).to_owned()),
        UpdatePhase::Downloading(percent) => Some(i18n::update_downloading(locale, *percent)),
        UpdatePhase::Ready => Some(i18n::update_ready(
            locale,
            update.version.as_deref().unwrap_or_default(),
        )),
        UpdatePhase::Failed => Some(i18n::update_failed(locale).to_owned()),
    }
}

fn draw_card(ui: &mut egui::Ui, rect: Rect, id: Id, content: &CardContent) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let move_t = ui
        .ctx()
        .animate_bool_with_time(id.with("move"), hovered, 0.14);
    let glow_t = ui
        .ctx()
        .animate_bool_with_time(id.with("glow"), hovered, 0.18);

    let draw_rect = rect.translate(vec2(0.0, -3.0 * move_t));
    let painter = ui.painter().with_clip_rect(ui.max_rect());

    if glow_t > 0.0 {
        let shadow = Shadow {
            offset: [0, 0],
            blur: 24,
            spread: 0,
            color: content.accent.gamma_multiply(0.20 * glow_t),
        };
        painter.add(shadow.as_shape(draw_rect, CornerRadius::same(theme::CARD_RADIUS)));
    }

    painter.rect(
        draw_rect,
        CornerRadius::same(theme::CARD_RADIUS),
        theme::CARD_BG,
        Stroke::new(1.0, lerp_color(theme::BORDER, content.accent, glow_t)),
        StrokeKind::Inside,
    );

    let center_x = draw_rect.center().x;
    let mut y = draw_rect.top() + theme::CARD_PADDING_TOP;

    draw_icon(
        &painter,
        center_x,
        y,
        theme::CARD_ICON_SIZE,
        content.accent,
        content.icon,
    );
    y += theme::CARD_ICON_SIZE + theme::CARD_ICON_MARGIN_BOTTOM;

    let badge = single_line(
        ui,
        content.badge,
        bold(12.0),
        content.accent,
        0.05 * 12.0,
        18.0,
    );
    let badge_width = badge.size().x + 2.0 * 10.0 + 2.0;
    let badge_rect = Rect::from_min_size(
        pos2(center_x - badge_width * 0.5, y),
        vec2(badge_width, theme::CARD_BADGE_HEIGHT),
    );
    painter.rect(
        badge_rect,
        CornerRadius::same(20),
        with_alpha(content.accent, 0x22),
        Stroke::new(1.0, with_alpha(content.accent, 0x55)),
        StrokeKind::Inside,
    );
    paint_centered(&painter, center_x, badge_rect.top() + 2.0, &badge);
    y += theme::CARD_BADGE_HEIGHT + theme::CARD_BADGE_MARGIN_BOTTOM;

    let title = single_line(
        ui,
        content.title,
        bold(theme::CARD_TITLE_FONT_SIZE),
        theme::TITLE,
        0.0,
        theme::CARD_TITLE_LINE_HEIGHT,
    );
    paint_centered(&painter, center_x, y, &title);
    y += title.size().y + theme::CARD_TITLE_MARGIN_BOTTOM;

    let description = wrapped(
        ui,
        content.description,
        FontId::new(theme::CARD_DESC_FONT_SIZE, FontFamily::Proportional),
        theme::MUTED,
        theme::CARD_WIDTH - 2.0 * theme::CARD_PADDING_X,
        theme::CARD_DESC_LINE_HEIGHT,
    );
    paint_centered_block(&painter, center_x, y, &description);

    response.clicked()
}

fn language_toggle(ui: &mut egui::Ui, screen: Rect, locale: &Locale) -> bool {
    let label = i18n::toggle_label(*locale);
    let galley = single_line(
        ui,
        label,
        bold(theme::TOGGLE_FONT_SIZE),
        theme::TOGGLE_TEXT,
        theme::TOGGLE_LETTER_SPACING,
        18.0,
    );
    let width = galley.size().x + 2.0 * theme::TOGGLE_PADDING_X + 2.0;
    let rect = Rect::from_min_size(
        pos2(
            screen.right() - theme::TOGGLE_RIGHT - width,
            screen.top() + theme::TOGGLE_TOP,
        ),
        vec2(width, theme::TOGGLE_HEIGHT),
    );
    let response = ui
        .interact(rect, Id::new("launcher-locale-toggle"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let text_color = if hovered {
        theme::TOGGLE_TEXT_HOVER
    } else {
        theme::TOGGLE_TEXT
    };
    let border = if hovered {
        theme::TOGGLE_BORDER_HOVER
    } else {
        theme::BORDER
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(6),
        theme::TOGGLE_BG,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let mut job = LayoutJob::default();
    job.append(
        label,
        0.0,
        TextFormat {
            font_id: bold(theme::TOGGLE_FONT_SIZE),
            color: text_color,
            extra_letter_spacing: theme::TOGGLE_LETTER_SPACING,
            line_height: Some(18.0),
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_color,
    );

    response
        .on_hover_text(i18n::toggle_tooltip(*locale))
        .clicked()
}

fn draw_icon(
    painter: &egui::Painter,
    center_x: f32,
    top: f32,
    size: f32,
    color: Color32,
    icon: CardIcon,
) {
    let center = pos2(center_x, top + size * 0.5);
    let stroke = Stroke::new(2.0, color);
    match icon {
        CardIcon::Open => {
            let rect = Rect::from_center_size(center, Vec2::splat(30.0));
            painter.rect_stroke(rect, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(rect.center().x, rect.top()),
                    pos2(rect.center().x, rect.bottom()),
                ],
                stroke,
            );
        }
        CardIcon::TwoD => {
            let rect = Rect::from_center_size(center, Vec2::splat(30.0));
            painter.rect_stroke(rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::splat(12.0)),
                CornerRadius::ZERO,
                color,
            );
        }
        CardIcon::ThreeD => {
            let points = (0..6)
                .map(|index| {
                    let angle =
                        std::f32::consts::TAU * index as f32 / 6.0 - std::f32::consts::FRAC_PI_2;
                    center + vec2(angle.cos() * 17.0, angle.sin() * 17.0)
                })
                .collect::<Vec<_>>();
            painter.add(egui::Shape::closed_line(points, stroke));
        }
    }
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(theme::BOLD_FAMILY.into()))
}

fn single_line(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    letter_spacing: f32,
    line_height: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: letter_spacing,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
    ui.painter().layout_job(job)
}

fn wrapped(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    line_height: f32,
) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.halign = Align::Center;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
    ui.painter().layout_job(job)
}

/// Paints a left-aligned galley centered on `center_x`.
fn paint_centered(painter: &egui::Painter, center_x: f32, top: f32, galley: &Arc<egui::Galley>) {
    painter.galley(
        pos2(center_x - galley.size().x * 0.5, top),
        galley.clone(),
        Color32::WHITE,
    );
}

/// Paints a `halign = Center` galley. Its rows are already centered around
/// `x = 0`, so the anchor is the block center (subtracting half would shift
/// every line outside the card).
fn paint_centered_block(
    painter: &egui::Painter,
    center_x: f32,
    top: f32,
    galley: &Arc<egui::Galley>,
) {
    painter.galley(pos2(center_x, top), galley.clone(), Color32::WHITE);
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn lerp_color(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_wraps_inside_the_card() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.set_pixels_per_point(1.25);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = wrapped(
                ui,
                i18n::open_description(Locale::En),
                FontId::new(theme::CARD_DESC_FONT_SIZE, FontFamily::Proportional),
                theme::MUTED,
                theme::CARD_WIDTH - 2.0 * theme::CARD_PADDING_X,
                theme::CARD_DESC_LINE_HEIGHT,
            );
            assert!(galley.size().x <= 181.0, "size={:?}", galley.size());
            let first_row = galley.rows.first().expect("description has rows").rect();
            assert!(
                first_row.center().x.abs() < 1.0,
                "centered rows must be centered around x=0: {first_row:?}"
            );
        });
        output.textures_delta.clear();
    }
}
