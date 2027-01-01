//! Keyframe timeline canvas for the 3D piece animation editor.
//!
//! Hand-painted widget (the only place painter use is allowed). Fixed geometry:
//! ruler [`RULER_HEIGHT`] px on top, [`ROW_HEIGHT`] px per piece row; the caller
//! passes the total height (use `piece_timeline_height(rows)`).

use egui::{Color32, Sense};

use crate::theme;

/// Height of the time ruler above the piece rows.
pub const RULER_HEIGHT: f32 = 18.0;
/// Height of one piece track row.
pub const ROW_HEIGHT: f32 = 22.0;
const PAD_X: f32 = 8.0;
const KEY_RADIUS: f32 = 5.0;
const HIT_RADIUS: f32 = 9.0;
const PLAYHEAD_WIDTH: f32 = 2.0;

/// One row = one animated piece track.
pub struct PieceTimelineRow {
    pub keyframe_times: Vec<f32>,
}

/// Interaction result of one frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PieceTimelineResponse {
    pub clicked_time: Option<f32>,
    pub selected_keyframe: Option<(usize, usize)>,
    pub moved_keyframe: Option<(usize, usize, f32)>,
    pub drag_stopped: bool,
}

/// Total height needed to draw `rows` tracks.
pub fn piece_timeline_height(rows: usize) -> f32 {
    RULER_HEIGHT + rows.max(1) as f32 * ROW_HEIGHT + 4.0
}

fn time_to_x(rect: egui::Rect, duration: f32, time: f32) -> f32 {
    let span = duration.max(0.001);
    rect.left() + PAD_X + (rect.width() - 2.0 * PAD_X) * (time / span).clamp(0.0, 1.0)
}

fn x_to_time(rect: egui::Rect, duration: f32, x: f32) -> f32 {
    let usable = (rect.width() - 2.0 * PAD_X).max(1.0);
    let t = ((x - rect.left() - PAD_X) / usable).clamp(0.0, 1.0);
    t * duration.max(0.001)
}

fn row_y(rect: egui::Rect, row: usize) -> f32 {
    rect.top() + RULER_HEIGHT + row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5
}

/// Interactive keyframe timeline. Returns click/selection/drag events; the
/// caller owns the clip data and undo.
pub fn piece_timeline_sized(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    duration: f32,
    time: f32,
    rows: &[PieceTimelineRow],
    selected: Option<(usize, usize)>,
) -> PieceTimelineResponse {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, height.max(1.0)), Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut out = PieceTimelineResponse::default();
    let drag_id = response.id.with("keyframe_drag");

    let hit_keyframe = |pos: egui::Pos2| -> Option<(usize, usize)> {
        let mut best: Option<((usize, usize), f32)> = None;
        for (row_index, row) in rows.iter().enumerate() {
            let y = row_y(rect, row_index);
            for (key_index, &key_time) in row.keyframe_times.iter().enumerate() {
                let x = time_to_x(rect, duration, key_time);
                let p = egui::pos2(x, y);
                let dist = (p - pos).length();
                if dist <= HIT_RADIUS && best.is_none_or(|(_, d)| dist < d) {
                    best = Some(((row_index, key_index), dist));
                }
            }
        }
        best.map(|(key, _)| key)
    };

    if response.drag_started()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let key = hit_keyframe(pointer);
        ui.data_mut(|data| data.insert_temp(drag_id, key));
        if let Some(key) = key {
            out.selected_keyframe = Some(key);
        }
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let key: Option<(usize, usize)> = ui.data(|data| data.get_temp(drag_id)).flatten();
        if let Some((row, key)) = key {
            let new_time = x_to_time(rect, duration, pointer.x);
            out.moved_keyframe = Some((row, key, new_time));
            out.selected_keyframe = Some((row, key));
        } else {
            out.clicked_time = Some(x_to_time(rect, duration, pointer.x));
        }
    }
    if response.drag_stopped() {
        out.drag_stopped = true;
        ui.data_mut(|data| data.remove::<Option<(usize, usize)>>(drag_id));
    }
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        if let Some(key) = hit_keyframe(pointer) {
            out.selected_keyframe = Some(key);
        } else {
            out.clicked_time = Some(x_to_time(rect, duration, pointer.x));
        }
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, egui::CornerRadius::same(4), theme::LOG_BG);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );
    // Ruler ticks: 10 divisions with a label every other one.
    let font = egui::FontId::proportional(9.5);
    let divisions = 10usize;
    for i in 0..=divisions {
        let t = i as f32 / divisions as f32;
        let x = time_to_x(rect, duration, t * duration);
        let top = rect.top() + 2.0;
        let bottom = rect.top() + RULER_HEIGHT - 2.0;
        painter.line_segment(
            [egui::pos2(x, top), egui::pos2(x, bottom)],
            egui::Stroke::new(1.0, theme::BORDER),
        );
        if i % 2 == 0 {
            painter.text(
                egui::pos2(x, rect.top() + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{:.1}s", t * duration),
                font.clone(),
                theme::TEXT_MUTED,
            );
        }
    }
    // Row separation lines.
    let row_count = rows.len().max(1);
    for row in 0..row_count {
        let y_top = rect.top() + RULER_HEIGHT + row as f32 * ROW_HEIGHT;
        painter.line_segment(
            [
                egui::pos2(rect.left() + 1.0, y_top),
                egui::pos2(rect.right() - 1.0, y_top),
            ],
            egui::Stroke::new(1.0, theme::BORDER.linear_multiply(0.6)),
        );
    }
    // Keyframe markers.
    for (row_index, row) in rows.iter().enumerate() {
        let y = row_y(rect, row_index);
        for (key_index, &key_time) in row.keyframe_times.iter().enumerate() {
            let x = time_to_x(rect, duration, key_time);
            let center = egui::pos2(x, y);
            let is_selected = selected == Some((row_index, key_index));
            let color: Color32 = if is_selected {
                theme::WARNING
            } else {
                theme::INFO
            };
            let radius = if is_selected {
                KEY_RADIUS + 1.5
            } else {
                KEY_RADIUS
            };
            painter.circle_filled(center, radius, color);
            painter.circle_stroke(center, radius, egui::Stroke::new(1.0, theme::PANEL_BG));
        }
    }
    // Playhead.
    let playhead_x = time_to_x(rect, duration, time);
    painter.line_segment(
        [
            egui::pos2(playhead_x, rect.top() + 1.0),
            egui::pos2(playhead_x, rect.bottom() - 1.0),
        ],
        egui::Stroke::new(PLAYHEAD_WIDTH, theme::ACCENT),
    );
    out
}
