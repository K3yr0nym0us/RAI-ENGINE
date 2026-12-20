//! Campo de texto de una línea y helpers de centrado vertical.

use egui::{Align2, Sense, StrokeKind};

/// Campo de texto de una línea con fondo `INPUT_BG`. Altura 26 px.
pub fn text_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    text_field_sized(ui, ui.available_width(), text, hint)
}

/// Igual que `text_field` con ancho explícito.
pub fn text_field_sized(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    text_field_sized_height(ui, width, 26.0, text, hint)
}

/// Igual que `text_field_sized` con alto explícito (p. ej. el alto de un
/// botón de icono adyacente, [`SMALL_ICON_BUTTON_SIZE`](super::button::SMALL_ICON_BUTTON_SIZE)).
pub fn text_field_sized_height(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    text_field_impl(ui, width, height, text, hint, None)
}

/// Campo de texto con identidad estable (`id_salt` explícito).
///
/// El id automático de egui depende de la posición del widget en la jerarquía:
/// si una lista reordena/inserta filas, el estado interno (cursor) se recrea
/// y salta al final del texto. Con `id_salt` el cursor sobrevive a esos
/// cambios; úsalo para campos dentro de listas que se reemiten por frame.
pub fn text_field_with_id_salt(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    hint: &str,
    id_salt: &str,
) -> egui::Response {
    text_field_with_id_salt_sized_height(ui, width, 26.0, text, hint, id_salt)
}

/// Igual que [`text_field_with_id_salt`] con alto explícito (p. ej. el alto
/// de un botón de icono adyacente, [`SMALL_ICON_BUTTON_SIZE`](super::button::SMALL_ICON_BUTTON_SIZE)).
pub fn text_field_with_id_salt_sized_height(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
    id_salt: &str,
) -> egui::Response {
    text_field_impl(ui, width, height, text, hint, Some(id_salt))
}

/// Painter a opacidad plena sobre la misma capa que el `Ui`.
///
/// `add_enabled_ui(false, …)` multiplica la opacidad del painter del ámbito
/// por `Visuals::disabled_alpha` (0.5 en el tema oscuro), así que todo lo
/// pintado dentro sale atenuado hacia el panel: fondo y texto del campo
/// bloqueado se funden con el fondo de la ventana. El campo bloqueado se
/// pinta con este painter para que su alfa elegido sea el efectivo y el
/// valor se lea entero; el resto de la app deshabilitada no se toca.
pub(super) fn full_opacity_painter(ui: &egui::Ui) -> egui::Painter {
    ui.ctx()
        .layer_painter(ui.layer_id())
        .with_clip_rect(ui.clip_rect())
}

/// Campo bloqueado: mismo rectángulo y fuente que el `TextEdit` editable,
/// pero sin interacción y con la paleta `INPUT_*_DISABLED` a opacidad plena.
fn text_field_disabled(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &str,
    hint: &str,
) -> egui::Response {
    // Mismo ancho que el `TextEdit`: nunca más que el disponible (mínimo 24).
    let width = width.min(ui.available_width().max(24.0));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = full_opacity_painter(ui).with_clip_rect(rect);
    let visuals = &ui.visuals().widgets.inactive;
    painter.rect(
        rect,
        visuals.corner_radius,
        crate::theme::INPUT_BG_DISABLED,
        visuals.bg_stroke,
        StrokeKind::Inside,
    );
    let shown = if text.is_empty() { hint } else { text };
    if !shown.is_empty() {
        let font_id = egui::TextStyle::Body.resolve(ui.style());
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            shown,
            font_id,
            crate::theme::INPUT_TEXT_DISABLED,
        );
    }
    response
}

/// Margen vertical (en px, como los `Margin` de egui) que centra la fila de
/// texto de un campo de una línea dentro de su alto pedido: el `TextEdit`
/// dibuja la fila arriba del margen, así que el centro de la fila coincide
/// con el del campo. Sin aire extra, 0. Lo comparten el campo editable y
/// lectores externos que pintan en su misma fila (p. ej. el ghost de la
/// consola Rhai del editor).
///
/// `floor` a propósito (no round): garantiza
/// `line_height + 2*margin_y ≤ height` siempre — el alto natural del widget
/// nunca supera el alto pedido vía `add_sized`, así un contenedor que
/// descuenta el alto del campo no acumula exceso frame a frame.
#[must_use]
pub fn text_field_margin_y(height: f32, line_height: f32) -> i8 {
    (((height - line_height) * 0.5).max(0.0).floor() as i32).clamp(0, i8::MAX as i32) as i8
}

fn text_field_impl(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    text: &mut String,
    hint: &str,
    id_salt: Option<&str>,
) -> egui::Response {
    if !ui.is_enabled() {
        return text_field_disabled(ui, width, height, text, hint);
    }
    // El `TextEdit` ancla su fila arriba (`LEFT_TOP`) dentro del rect que se
    // le impone con `add_sized`: con un alto mayor que el natural (30px),
    // texto e hint quedaban desplazados hacia arriba. Se compensa con el
    // margen vertical para que la fila quede centrada a cualquier alto.
    let font_id = egui::FontSelection::Default.resolve(ui.style());
    let line_height =
        ui.fonts_mut(|fonts| fonts.row_height(&font_id)) + ui.spacing().extra_text_line_spacing;
    let margin_y = text_field_margin_y(height, line_height);
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(width)
        .background_color(crate::theme::INPUT_BG)
        .margin(egui::Margin::symmetric(8, margin_y));
    if let Some(id_salt) = id_salt {
        edit = edit.id_salt(id_salt);
    }
    if !hint.is_empty() {
        edit = edit.hint_text(hint.to_owned());
    }
    ui.add_sized([width, height], edit)
}

#[cfg(test)]
mod tests {
    use super::text_field_margin_y;

    #[test]
    fn text_field_margin_y_centers_the_row_at_any_height() {
        // Alto natural (26px de `text_field`): margen ~4, como históricamente.
        assert_eq!(text_field_margin_y(26.0, 17.2), 4);
        // Alto de botón (30px): el aire extra va arriba y abajo por igual.
        assert_eq!(text_field_margin_y(30.0, 17.2), 6);
        // Sin aire extra o con alto menor que la fila: 0, nunca negativo.
        assert_eq!(text_field_margin_y(17.2, 17.2), 0);
        assert_eq!(text_field_margin_y(10.0, 17.2), 0);
        // El alto natural (fila + 2 márgenes) nunca supera el pedido: con
        // 21px de fila a 30px, floor deja 4px y el campo mide 29, no 31.
        assert_eq!(text_field_margin_y(30.0, 21.0), 4);
        for (height, line) in [(26.0, 17.2), (30.0, 21.0), (30.0, 19.9), (44.0, 17.2)] {
            let margin = f32::from(text_field_margin_y(height, line));
            assert!(
                line + 2.0 * margin <= height,
                "natural {line}+2*{margin} must fit height {height}"
            );
        }
    }
}
