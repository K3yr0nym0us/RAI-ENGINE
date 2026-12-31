//! Bootstrap-style task toast: card with a soft shadow, thin header with the
//! title, body text and a progress bar.

use egui::{Color32, FontId, Stroke, StrokeKind};
use egui_phosphor::regular as icons;

/// Fixed allocation height of one [`task_toast`] (shadow included).
pub const TASK_TOAST_HEIGHT: f32 = 78.0;

const CARD_RADIUS: u8 = 8;
const HEADER_HEIGHT: f32 = 24.0;
const PAD_X: f32 = 12.0;
const SHADOW_DROP: f32 = 3.0;
const STATUS_DOT_RADIUS: f32 = 3.0;
const TITLE_GAP: f32 = 8.0;
const BODY_TEXT_TOP: f32 = 9.0;
const PROGRESS_HEIGHT: f32 = 6.0;
const PROGRESS_BOTTOM: f32 = 11.0;
const DISMISS_SIZE: f32 = 18.0;

/// Visual state of a task toast (drives the accent color).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskToastStatus {
    Running,
    Done,
    Failed,
}

/// Content of one task toast. `progress` is a 0..=1 fraction.
#[derive(Clone, Copy, Debug)]
pub struct TaskToast<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub progress: f32,
    pub status: TaskToastStatus,
}

/// Fixed-height (`TASK_TOAST_HEIGHT` = 78 px) task toast card of the given
/// `width`: soft shadow, thin header with a status dot and title, short body
/// text and a full-width progress bar. `dismiss_hint` enables the header
/// close button (used by failed tasks); its click returns `true`. Uses `ui.id()`
/// for that button, so callers drawing several toasts push a unique id per toast.
pub fn task_toast(
    ui: &mut egui::Ui,
    width: f32,
    toast: &TaskToast<'_>,
    dismiss_hint: Option<&str>,
) -> bool {
    let width = width.max(0.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, TASK_TOAST_HEIGHT), egui::Sense::hover());
    if width <= 0.0 {
        return false;
    }
    let card = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.max.y - SHADOW_DROP));
    let accent = match toast.status {
        TaskToastStatus::Running => crate::theme::CONTROL_BLUE,
        TaskToastStatus::Done => crate::theme::SUCCESS,
        TaskToastStatus::Failed => crate::theme::DANGER,
    };
    let painter = ui.painter().with_clip_rect(rect);

    // Layered drop shadow, keeping the whole toast inside its allocation.
    painter.rect_filled(
        card.translate(egui::vec2(0.0, SHADOW_DROP)),
        egui::CornerRadius::same(CARD_RADIUS),
        crate::theme::SHADOW.linear_multiply(0.55),
    );
    painter.rect_filled(
        card.translate(egui::vec2(0.0, SHADOW_DROP * 0.5)),
        egui::CornerRadius::same(CARD_RADIUS),
        crate::theme::SHADOW,
    );
    painter.rect_filled(
        card,
        egui::CornerRadius::same(CARD_RADIUS),
        crate::theme::PANEL_BG,
    );

    // Thin header strip with the title and optional dismiss button.
    let header = egui::Rect::from_min_size(card.min, egui::vec2(card.width(), HEADER_HEIGHT));
    painter.rect_filled(
        header,
        egui::CornerRadius {
            nw: CARD_RADIUS,
            ne: CARD_RADIUS,
            sw: 0,
            se: 0,
        },
        crate::theme::ACCORDION_HEADER_BG,
    );
    painter.hline(
        egui::Rangef::new(card.left(), card.right()),
        header.bottom(),
        Stroke::new(1.0, crate::theme::BORDER),
    );
    painter.rect_stroke(
        card,
        egui::CornerRadius::same(CARD_RADIUS),
        Stroke::new(1.0, crate::theme::BORDER),
        StrokeKind::Inside,
    );

    let dot_center = egui::pos2(card.left() + PAD_X + STATUS_DOT_RADIUS, header.center().y);
    painter.circle_filled(dot_center, STATUS_DOT_RADIUS, accent);

    let mut dismiss_clicked = false;
    let dismiss_width = if let Some(hint) = dismiss_hint {
        let close_rect = egui::Rect::from_center_size(
            egui::pos2(card.right() - PAD_X - DISMISS_SIZE * 0.5, header.center().y),
            egui::vec2(DISMISS_SIZE, DISMISS_SIZE),
        );
        let response = ui
            .interact(close_rect, ui.id().with("dismiss"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint);
        if response.hovered() {
            painter.rect_filled(
                close_rect,
                egui::CornerRadius::same(4),
                crate::theme::ACCORDION_HEADER_HOVER,
            );
        }
        painter.text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::X,
            FontId::proportional(12.0),
            crate::theme::TEXT_MUTED,
        );
        dismiss_clicked = response.clicked();
        DISMISS_SIZE + TITLE_GAP
    } else {
        0.0
    };

    let title_x = card.left() + PAD_X + STATUS_DOT_RADIUS * 2.0 + TITLE_GAP;
    let title_max = (card.right() - PAD_X - dismiss_width - title_x).max(0.0);
    let title_font = FontId::new(12.0, egui::FontFamily::Name("rai-bold".into()));
    let title = elided_galley(
        &painter,
        toast.title,
        title_font,
        crate::theme::TEXT_MUTED,
        title_max,
    );
    painter.galley(
        egui::pos2(title_x, header.center().y - title.size().y * 0.5),
        title,
        crate::theme::TEXT_MUTED,
    );

    let body_font = FontId::proportional(13.0);
    let body_max = (card.width() - PAD_X * 2.0).max(0.0);
    let body = elided_galley(
        &painter,
        toast.message,
        body_font,
        crate::theme::TEXT,
        body_max,
    );
    painter.galley(
        egui::pos2(card.left() + PAD_X, header.bottom() + BODY_TEXT_TOP),
        body,
        crate::theme::TEXT,
    );

    let track = egui::Rect::from_min_max(
        egui::pos2(
            card.left() + PAD_X,
            card.bottom() - PROGRESS_BOTTOM - PROGRESS_HEIGHT,
        ),
        egui::pos2(card.right() - PAD_X, card.bottom() - PROGRESS_BOTTOM),
    );
    if track.width() > 0.0 {
        painter.rect_filled(
            track,
            egui::CornerRadius::same(3),
            crate::theme::RANGE_TRACK,
        );
        let fill_width = track.width() * progress_fraction(toast.progress);
        if fill_width > 0.0 {
            let fill = egui::Rect::from_min_size(track.min, egui::vec2(fill_width, track.height()));
            painter.rect_filled(fill, egui::CornerRadius::same(3), accent);
        }
    }
    dismiss_clicked
}

fn progress_fraction(progress: f32) -> f32 {
    if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn elided_galley(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if galley.size().x <= max_width || text.is_empty() {
        return galley;
    }
    let chars: Vec<char> = text.chars().collect();
    for end in (1..chars.len()).rev() {
        let mut candidate: String = chars[..end].iter().collect();
        candidate.push('…');
        let galley = painter.layout_no_wrap(candidate, font.clone(), color);
        if galley.size().x <= max_width {
            return galley;
        }
    }
    painter.layout_no_wrap("…".to_owned(), font, color)
}

#[cfg(test)]
mod tests {
    use super::progress_fraction;

    #[test]
    fn progress_fraction_clamps_and_rejects_non_finite_values() {
        assert_eq!(progress_fraction(0.0), 0.0);
        assert_eq!(progress_fraction(0.5), 0.5);
        assert_eq!(progress_fraction(1.0), 1.0);
        assert_eq!(progress_fraction(-2.0), 0.0);
        assert_eq!(progress_fraction(3.0), 1.0);
        assert_eq!(progress_fraction(f32::NAN), 0.0);
        assert_eq!(progress_fraction(f32::INFINITY), 0.0);
    }
}
