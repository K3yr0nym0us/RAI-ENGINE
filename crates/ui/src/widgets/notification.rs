//! Avisos sobre el viewport, toasts flotantes y parser de teclas.

use egui::{Color32, FontId, Stroke, StrokeKind};
use egui_phosphor::regular as icons;

/// Separación entre el texto y una tecla resaltada (egui recorta los espacios
/// de extremo al maquetar cada segmento).
const KEY_HINT_GAP: f32 = 5.0;
/// Margen horizontal dentro de la caja de una tecla.
const KEY_CAP_PADDING: f32 = 7.0;

/// Divide un mensaje en texto y teclas. Las teclas se marcan entre corchetes,
/// p. ej. `"[ESC] para salir"`; un `[` sin `]` se deja como texto literal.
fn key_hint_spans(text: &str) -> Vec<(String, bool)> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        if !before.is_empty() {
            spans.push((before.to_owned(), false));
        }
        match after.split_once(']') {
            Some((key, tail)) => {
                if !key.is_empty() {
                    spans.push((key.to_owned(), true));
                }
                rest = tail;
            }
            None => {
                spans.push((format!("[{after}"), false));
                rest = "";
            }
        }
    }
    if !rest.is_empty() {
        spans.push((rest.to_owned(), false));
    }
    spans
}

/// Aviso flotante sobre el viewport. El texto puede marcar teclas entre
/// corchetes (`"[ESC] para salir"`): cada tecla se pinta como una tecla física,
/// con caja negra redondeada, borde tenue y leyenda en negrita.
pub fn viewport_notification(
    ui: &mut egui::Ui,
    anchor: egui::Align2,
    pos: egui::Pos2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    viewport_notification_with_alpha(ui, anchor, pos, max_width, text, font, color, 1.0);
}

/// Como [`viewport_notification`], pero escalando la opacidad de toda la
/// píldora (fondo, keycaps y texto) por `alpha` (0.0..=1.0). Sirve para
/// pulsar el aviso sin cambiar su tamaño ni su estilo.
#[allow(clippy::too_many_arguments)]
pub fn viewport_notification_with_alpha(
    ui: &mut egui::Ui,
    anchor: egui::Align2,
    pos: egui::Pos2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
    alpha: f32,
) {
    let alpha = alpha.clamp(0.0, 1.0);
    let color = color.linear_multiply(alpha);
    let key_font = FontId::new(font.size - 1.0, egui::FontFamily::Name("rai-bold".into()));
    let spans = key_hint_spans(text);
    let painter = ui.painter();

    let galley_for = |s: &str, is_key: bool| {
        let f = if is_key { &key_font } else { &font };
        painter.layout_no_wrap(s.to_owned(), f.clone(), color)
    };
    let text_width: f32 = spans
        .iter()
        .enumerate()
        .map(|(i, (s, is_key))| {
            galley_for(s, *is_key).size().x
                + if *is_key { KEY_CAP_PADDING * 2.0 } else { 0.0 }
                + if i > 0 { KEY_HINT_GAP } else { 0.0 }
        })
        .sum();

    let width = (text_width + 28.0).min(max_width).max(1.0);
    let background = anchor.anchor_size(pos, egui::vec2(width, 34.0));
    painter.rect_filled(
        background,
        egui::CornerRadius::same(6),
        egui::Color32::from_black_alpha((150.0 * alpha) as u8),
    );

    let mut x = background.center().x - text_width * 0.5;
    for (i, (s, is_key)) in spans.iter().enumerate() {
        if i > 0 {
            x += KEY_HINT_GAP;
        }
        let galley = galley_for(s, *is_key);
        if *is_key {
            let cap = egui::Rect::from_center_size(
                egui::pos2(
                    x + galley.size().x * 0.5 + KEY_CAP_PADDING,
                    background.center().y,
                ),
                egui::vec2(galley.size().x + KEY_CAP_PADDING * 2.0, font.size + 9.0),
            );
            painter.rect_filled(
                cap,
                egui::CornerRadius::same(4),
                egui::Color32::from_black_alpha((235.0 * alpha) as u8),
            );
            painter.rect_stroke(
                cap,
                egui::CornerRadius::same(4),
                Stroke::new(1.0, Color32::from_white_alpha((45.0 * alpha) as u8)),
                StrokeKind::Inside,
            );
            painter.galley(cap.center() - galley.size() * 0.5, galley, color);
            x = cap.max.x;
        } else {
            painter.galley(
                egui::pos2(x, background.center().y - galley.size().y * 0.5),
                galley.clone(),
                color,
            );
            x += galley.size().x;
        }
    }
}

/// Semántica visual de un aviso flotante (éxito / error / info).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
}

/// Aviso flotante animado que no empuja el layout. Devuelve `false` al expirar.
pub fn floating_toast(
    ui: &mut egui::Ui,
    kind: ToastKind,
    text: &str,
    start_time: &mut Option<f64>,
) -> bool {
    const FADE_IN: f32 = 0.22;
    const HOLD: f32 = 2.6;
    const FADE_OUT: f32 = 0.55;
    const TOTAL: f32 = FADE_IN + HOLD + FADE_OUT;

    let now = ui.ctx().input(|input| input.time);
    let started = *start_time.get_or_insert(now);
    let elapsed = (now - started) as f32;
    if elapsed >= TOTAL {
        return false;
    }

    ui.ctx().request_repaint();
    let (accent, icon) = match kind {
        ToastKind::Success => (crate::theme::SUCCESS, icons::CHECK),
        ToastKind::Error => (crate::theme::DANGER, icons::WARNING),
        ToastKind::Info => (crate::theme::INFO, icons::INFO),
    };
    let alpha = if elapsed < FADE_IN {
        (elapsed / FADE_IN).clamp(0.0, 1.0)
    } else if elapsed < FADE_IN + HOLD {
        1.0
    } else {
        (1.0 - (elapsed - FADE_IN - HOLD) / FADE_OUT).clamp(0.0, 1.0)
    };
    let slide = (1.0 - alpha).powi(2) * -22.0;
    let pulse = 0.55 + 0.45 * ((now as f32) * 6.0).sin().abs();

    egui::Area::new(egui::Id::new("rai_floating_toast"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 14.0 + slide))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            let font = FontId::new(14.0, egui::FontFamily::Name("rai-bold".into()));
            let galley = ui.painter().layout_no_wrap(
                format!("{icon}  {text}"),
                font.clone(),
                crate::theme::TEXT.linear_multiply(alpha),
            );
            let size = egui::vec2(galley.size().x + 36.0, 44.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(
                rect.translate(egui::vec2(0.0, 3.0)),
                egui::CornerRadius::same(10),
                egui::Color32::from_black_alpha((90.0 * alpha) as u8),
            );
            painter.rect_filled(
                rect,
                egui::CornerRadius::same(10),
                crate::theme::PANEL_BG.linear_multiply(alpha.max(0.15)),
            );
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(10),
                Stroke::new(2.0, accent.linear_multiply(alpha * pulse)),
                StrokeKind::Inside,
            );
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(6.0, rect.height())),
                egui::CornerRadius {
                    nw: 10,
                    sw: 10,
                    ne: 0,
                    se: 0,
                },
                accent.linear_multiply(alpha),
            );
            painter.galley(
                egui::pos2(rect.min.x + 18.0, rect.center().y - galley.size().y * 0.5),
                galley,
                crate::theme::TEXT,
            );
        });
    true
}

#[cfg(test)]
mod tests {
    use super::key_hint_spans;

    #[test]
    fn key_hint_spans_marks_only_bracketed_keys() {
        assert_eq!(
            key_hint_spans("Clic · [WASD] mover · [C] bajar"),
            vec![
                ("Clic · ".to_owned(), false),
                ("WASD".to_owned(), true),
                (" mover · ".to_owned(), false),
                ("C".to_owned(), true),
                (" bajar".to_owned(), false),
            ]
        );
    }

    #[test]
    fn key_hint_spans_keeps_an_unclosed_bracket_as_text() {
        assert_eq!(
            key_hint_spans("aviso [sin cerrar"),
            vec![
                ("aviso ".to_owned(), false),
                ("[sin cerrar".to_owned(), false),
            ]
        );
    }
}
