//! Launcher view: centered logo, project cards, language toggle and footer.

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Rect, Sense, Stroke,
    StrokeKind, pos2, vec2,
};

use glam::{Mat3, Vec3};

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
        accent: theme::ACCENT_OPEN,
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
    let time = ui.input(|input| input.time) as f32;

    draw_icon(
        &painter,
        center_x,
        y,
        theme::CARD_ICON_SIZE,
        content.accent,
        content.icon,
        time,
    );
    y += theme::CARD_ICON_SIZE + theme::CARD_ICON_MARGIN_BOTTOM;

    let badge = single_line(
        ui,
        content.badge,
        bold(12.0),
        content.accent,
        0.05 * 12.0,
        14.0,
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
    paint_centered(
        &painter,
        center_x,
        badge_rect.center().y - badge.size().y * 0.5 + 0.5,
        &badge,
    );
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
        14.0,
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
            line_height: Some(14.0),
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5 + 1.0,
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
    time: f32,
) {
    let center = pos2(center_x, top + size * 0.5);
    let stroke = Stroke::new(2.0, color);
    match icon {
        CardIcon::Open => {
            let left = center.x - 17.0;
            let right = center.x + 17.0;
            let top = center.y - 12.0;
            let body_top = top + 6.0;
            let bottom = center.y + 12.0;
            let points = vec![
                pos2(left, body_top),
                pos2(left + 14.0, body_top),
                pos2(left + 18.0, top),
                pos2(right, top),
                pos2(right, bottom),
                pos2(left, bottom),
            ];
            painter.add(egui::Shape::closed_line(points, stroke));
        }
        CardIcon::TwoD => {
            // Tiny endless-runner scene: running, jumping and clearing an obstacle.
            let s = 1.15;
            let cycle = 3.6;
            let t = time % cycle;
            let ground_y = center.y + 11.0 * s;
            let runner_x = center.x - 9.0 * s;
            let run_phase = time * 13.0;

            let jump_start = 1.45;
            let jump_duration = 0.9;
            let jumping = t >= jump_start && t < jump_start + jump_duration;
            let jump_progress = ((t - jump_start) / jump_duration).clamp(0.0, 1.0);
            let jump_height = if jumping {
                11.0 * s * 4.0 * jump_progress * (1.0 - jump_progress)
            } else {
                0.0
            };
            let bob = if jumping {
                0.0
            } else {
                run_phase.sin() * 0.7 * s
            };
            let feet_y = ground_y - jump_height - bob;

            painter.line_segment(
                [
                    pos2(center.x - 17.0 * s, ground_y),
                    pos2(center.x + 17.0 * s, ground_y),
                ],
                Stroke::new(1.0, theme::MUTED),
            );
            for index in 0..3 {
                let offset = (time * 14.0 + index as f32 * 11.0 * s) % (34.0 * s);
                let x = center.x + 17.0 * s - offset;
                painter.line_segment(
                    [pos2(x, ground_y), pos2(x + 3.0 * s, ground_y)],
                    Stroke::new(1.0, shade(color, 0.55)),
                );
            }

            let obstacle_start = 0.5;
            let obstacle_duration = 2.0;
            if t >= obstacle_start && t < obstacle_start + obstacle_duration {
                let progress = (t - obstacle_start) / obstacle_duration;
                let obstacle_x = center.x + 18.0 * s - 36.0 * s * progress;
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(obstacle_x, ground_y - 7.0 * s),
                        vec2(3.0 * s, 7.0 * s),
                    ),
                    CornerRadius::same(1),
                    theme::ACCENT_OPEN,
                );
            }

            let body_stroke = Stroke::new(1.5, color);
            painter.circle_filled(pos2(runner_x, feet_y - 13.0 * s), 2.2 * s, color);
            painter.line_segment(
                [
                    pos2(runner_x, feet_y - 11.0 * s),
                    pos2(runner_x, feet_y - 4.0 * s),
                ],
                body_stroke,
            );

            let arm_swing = if jumping {
                2.0 * s
            } else {
                run_phase.sin() * 2.4 * s
            };
            painter.line_segment(
                [
                    pos2(runner_x, feet_y - 9.0 * s),
                    pos2(runner_x - arm_swing, feet_y - 5.0 * s),
                ],
                body_stroke,
            );
            painter.line_segment(
                [
                    pos2(runner_x, feet_y - 9.0 * s),
                    pos2(runner_x + arm_swing, feet_y - 5.0 * s),
                ],
                body_stroke,
            );

            if jumping {
                painter.line_segment(
                    [
                        pos2(runner_x, feet_y - 4.0 * s),
                        pos2(runner_x - 2.0 * s, feet_y - 2.0 * s),
                    ],
                    body_stroke,
                );
                painter.line_segment(
                    [
                        pos2(runner_x, feet_y - 4.0 * s),
                        pos2(runner_x + 2.0 * s, feet_y - s),
                    ],
                    body_stroke,
                );
            } else {
                let leg_swing = run_phase.sin() * 3.0 * s;
                painter.line_segment(
                    [
                        pos2(runner_x, feet_y - 4.0 * s),
                        pos2(runner_x - leg_swing, feet_y),
                    ],
                    body_stroke,
                );
                painter.line_segment(
                    [
                        pos2(runner_x, feet_y - 4.0 * s),
                        pos2(runner_x + leg_swing, feet_y),
                    ],
                    body_stroke,
                );
            }
        }
        CardIcon::ThreeD => {
            let angle = time * 0.55;
            draw_cube(
                painter,
                center,
                14.0,
                angle,
                theme::ACCENT_3D,
                Stroke::new(0.8, shade(theme::ACCENT_3D, 0.55)),
            );
            draw_cube(
                painter,
                center,
                6.2,
                angle,
                Color32::from_rgb(0x08, 0x18, 0x14),
                Stroke::new(1.0, theme::ACCENT_3D),
            );
        }
    }
}

const CUBE_FACES: [[usize; 4]; 6] = [
    [4, 5, 6, 7], // front
    [1, 0, 3, 2], // back
    [5, 1, 2, 6], // right
    [0, 4, 7, 3], // left
    [7, 6, 2, 3], // top
    [0, 1, 5, 4], // bottom
];

fn draw_cube(
    painter: &egui::Painter,
    center: egui::Pos2,
    scale: f32,
    angle: f32,
    base: Color32,
    stroke: Stroke,
) {
    let vertices = [
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(1.0, 1.0, -1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-1.0, 1.0, 1.0),
    ];
    let rotation = Mat3::from_rotation_x(0.35) * Mat3::from_rotation_y(angle);
    let light = Vec3::new(-0.35, 0.75, 0.55).normalize();
    let rotated = vertices.map(|vertex| rotation * vertex);
    let projected =
        rotated.map(|point| pos2(center.x + point.x * scale, center.y - point.y * scale));

    let mut faces = Vec::with_capacity(6);
    let mut edges = BTreeSet::new();
    for face in CUBE_FACES {
        let a = vertices[face[0]];
        let b = vertices[face[1]];
        let c = vertices[face[2]];
        let normal = (b - a).cross(c - b).normalize();
        let rotated_normal = rotation * normal;
        // Cull nearly edge-on faces before they become a one-pixel sliver. Their
        // stroked edges were the bright flashes visible at face-on angles.
        if rotated_normal.z <= 0.08 {
            continue;
        }
        let depth = face.iter().map(|&index| rotated[index].z).sum::<f32>() / 4.0;
        let points = face
            .iter()
            .map(|&index| projected[index])
            .collect::<Vec<_>>();
        let intensity = 0.55 + 0.45 * rotated_normal.dot(light).max(0.0);
        faces.push((depth, points, shade(base, intensity)));
        for index in 0..4 {
            let from = face[index];
            let to = face[(index + 1) % 4];
            edges.insert(if from < to { (from, to) } else { (to, from) });
        }
    }

    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, points, color) in faces {
        painter.add(egui::Shape::convex_polygon(
            points,
            color,
            Stroke::new(0.0, Color32::TRANSPARENT),
        ));
    }
    // Draw each visible edge once. Stroking each face separately made adjacent
    // edges overlap and produced bright flashes near face-on angles.
    for (from, to) in edges {
        painter.line_segment([projected[from], projected[to]], stroke);
    }
}

fn shade(color: Color32, factor: f32) -> Color32 {
    let channel = |value: u8| (f32::from(value) * factor).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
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
