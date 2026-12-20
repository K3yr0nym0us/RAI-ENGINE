//! Campos numéricos: input básico, stepper con draft y grupo de eje.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};
use egui_phosphor::regular as icons;

use super::text_field::{full_opacity_painter, text_field_sized, text_field_with_id_salt};
use crate::number_draft::{
    NumberDraft, format_number, format_stepped_value, parse_number_text, stepped_from_text,
};

/// Input numérico. Devuelve `true` al confirmar con Enter o al perder el foco.
pub fn number_input(ui: &mut egui::Ui, width: f32, text: &mut String) -> bool {
    text_field_sized(ui, width, text, "").lost_focus()
}

/// Ancho de la columna de botones ▲/▼ de [`number_input_stepper`].
pub const NUMBER_INPUT_STEPPER_WIDTH: f32 = 18.0;

/// Botón mitad del stepper: mismo estilo que [`small_icon_button_click`]
/// recortado a media altura (transparente, borde `INFO`, icono `INFO`).
fn number_stepper_half(
    ui: &mut egui::Ui,
    icon: &str,
    height: f32,
    enabled: bool,
) -> (egui::Rect, egui::Response) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(NUMBER_INPUT_STEPPER_WIDTH, height), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.55 };
    // Deshabilitado: painter a opacidad plena para que el alfa 0.55 elegido
    // sea el efectivo (el del ámbito deshabilitado lo volvería a atenuar,
    // como al texto del campo ya corregido en `text_field_disabled`).
    let painter = if enabled {
        ui.painter().clone()
    } else {
        full_opacity_painter(ui)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(10.0),
        crate::theme::INFO.linear_multiply(alpha),
    );
    (rect, response)
}

/// Ancho de la celda de etiqueta de [`axis_number_input`] (p. ej. «X»).
pub const AXIS_NUMBER_LABEL_WIDTH: f32 = 22.0;

/// Alto fijo del grupo de [`axis_number_input`]: el del campo de texto
/// (26 px, igual que las celdas de eje históricas de la modal de propiedades).
pub const AXIS_NUMBER_HEIGHT: f32 = 26.0;

/// Celda de etiqueta pegada a la izquierda del stepper (grupo Bootstrap).
struct AxisPrefix<'a> {
    label: &'a str,
    color: Color32,
}

/// Resultado del núcleo del stepper: `Committed` ya escribió el texto
/// (paso con su precisión o `format_number` al confirmar/restaurar).
enum StepperOutcome {
    Pending,
    Committed(f32),
}

/// Núcleo común de [`number_input_stepper`], [`number_input_stepper_text`] y
/// [`axis_number_input`]: pinta texto + columna ▲/▼ (y la celda de eje si
/// hay prefijo) y aplica la confirmación al perder foco/Enter o al pulsar
/// ▲/▼. No sincroniza con `value`: eso es trabajo del envoltorio (el
/// `NumberDraft` sincroniza; el texto plano ya lo sincroniza su dueño).
fn number_stepper_core(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
    prefix: Option<AxisPrefix<'_>>,
) -> StepperOutcome {
    let min = if min.is_finite() { min } else { f32::MIN };
    let max = if max.is_finite() { max } else { f32::MAX };
    let (min, max) = if min <= max { (min, max) } else { (max, min) };
    let label_width = if prefix.is_some() {
        AXIS_NUMBER_LABEL_WIDTH
    } else {
        0.0
    };
    let text_width = (width - NUMBER_INPUT_STEPPER_WIDTH - label_width).max(10.0);
    let enabled = ui.is_enabled();
    let mut up_rect = egui::Rect::NOTHING;
    let mut down_rect = egui::Rect::NOTHING;
    let mut label_rect = egui::Rect::NOTHING;
    let mut up_clicked = false;
    let mut down_clicked = false;
    let text_response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if prefix.is_some() {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(AXIS_NUMBER_LABEL_WIDTH, AXIS_NUMBER_HEIGHT),
                    Sense::hover(),
                );
                label_rect = rect;
                // Fondo del grupo tras el campo: tapa las esquinas
                // redondeadas del `TextEdit` en el corte con la celda.
                let group_bg = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(
                        AXIS_NUMBER_LABEL_WIDTH + text_width + NUMBER_INPUT_STEPPER_WIDTH,
                        AXIS_NUMBER_HEIGHT,
                    ),
                );
                ui.painter().rect_filled(
                    group_bg,
                    egui::CornerRadius::ZERO,
                    crate::theme::INPUT_BG,
                );
            }
            let response = text_field_with_id_salt(ui, text_width, text, "", id_salt);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (up_r, up_resp) = number_stepper_half(ui, icons::CARET_UP, 13.0, enabled);
                up_rect = up_r;
                up_clicked = enabled && up_resp.clicked();
                let (down_r, down_resp) = number_stepper_half(ui, icons::CARET_DOWN, 13.0, enabled);
                down_rect = down_r;
                down_clicked = enabled && down_resp.clicked();
            });
            response
        })
        .inner;

    // Borde único de la columna (como el de `small_icon_button_click`) con
    // la divisoria entre ambos botones.
    let column = up_rect.union(down_rect);
    if column.is_finite() {
        let alpha = if enabled { 1.0 } else { 0.55 };
        // Mismo criterio que en `number_stepper_half`: el borde deshabilitado
        // usa el alfa 0.55 elegido, sin la atenuación extra del ámbito.
        let painter = if enabled {
            ui.painter().clone()
        } else {
            full_opacity_painter(ui)
        };
        painter.rect(
            column,
            egui::CornerRadius {
                nw: 5,
                ne: 5,
                sw: 5,
                se: 5,
            },
            Color32::TRANSPARENT,
            Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                egui::pos2(column.left() + 1.0, column.center().y),
                egui::pos2(column.right() - 1.0, column.center().y),
            ],
            Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
        );
    }

    // Celda de eje del input-group: fondo propio, etiqueta centrada y borde
    // exterior continuo del grupo completo (se pinta el último para que
    // tape el borde INFO de la columna en el perímetro exterior).
    if let Some(prefix) = &prefix
        && label_rect.is_finite()
    {
        let alpha = if enabled { 1.0 } else { 0.55 };
        let painter = if enabled {
            ui.painter().clone()
        } else {
            full_opacity_painter(ui)
        };
        painter.rect_filled(
            label_rect,
            egui::CornerRadius {
                nw: 5,
                ne: 0,
                sw: 5,
                se: 0,
            },
            crate::theme::INPUT_BG_DISABLED.linear_multiply(alpha),
        );
        painter.text(
            label_rect.center(),
            Align2::CENTER_CENTER,
            prefix.label,
            FontId::proportional(11.0),
            prefix.color.linear_multiply(alpha),
        );
        let group = if column.is_finite() {
            label_rect.union(column)
        } else {
            label_rect.union(text_response.rect)
        };
        if group.is_finite() {
            painter.rect(
                group,
                egui::CornerRadius::same(5),
                Color32::TRANSPARENT,
                Stroke::new(1.0, crate::theme::BORDER.linear_multiply(alpha)),
                StrokeKind::Inside,
            );
            // Separador entre la celda y el campo.
            painter.line_segment(
                [
                    egui::pos2(label_rect.right(), group.top() + 1.0),
                    egui::pos2(label_rect.right(), group.bottom() - 1.0),
                ],
                Stroke::new(1.0, crate::theme::BORDER.linear_multiply(alpha)),
            );
        }
    }

    if up_clicked || down_clicked {
        let direction = if up_clicked { 1.0 } else { -1.0 };
        let next = stepped_from_text(text, value, step, min, max, direction);
        *text = format_stepped_value(next);
        return StepperOutcome::Committed(next);
    }

    if text_response.lost_focus() {
        return match parse_number_text(text) {
            Some(parsed) => {
                let clamped = parsed.clamp(min, max);
                *text = format_number(clamped);
                StepperOutcome::Committed(clamped)
            }
            None => {
                *text = format_number(value);
                StepperOutcome::Committed(value)
            }
        };
    }

    StepperOutcome::Pending
}

/// Input numérico estilo stepper de Bootstrap: campo de texto (alto 26 px,
/// el de [`text_field`](super::text_field::text_field)) con dos botones pequeños apilados en vertical a su
/// derecha (▲ arriba, ▼ abajo; la columna suma el mismo alto que el campo).
///
/// Sincroniza el `NumberDraft` con `value` sin pisar lo tecleado. Devuelve el
/// valor confirmado y clampado a `[min, max]` cuando el usuario sale del
/// campo (blur/Enter) con un número válido distinto de `value`, o al pulsar
/// ▲/▼ (un paso sobre lo tecleado o sobre `value`, con clamp; sin
/// autoscroll al mantener, igual que el resto de botones del catálogo).
/// Si el texto es inválido al salir, lo restaura a `value` y devuelve `None`.
/// `width` es el ancho total (texto + columna de botones); `id_salt` es la
/// identidad estable del campo de texto (cursor en listas reemitidas).
pub fn number_input_stepper(
    ui: &mut egui::Ui,
    width: f32,
    draft: &mut NumberDraft,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    draft.sync(value);
    match number_stepper_core(
        ui,
        width,
        &mut draft.text,
        value,
        min,
        max,
        step,
        id_salt,
        None,
    ) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            draft.adopt_committed(next);
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}

/// Igual que [`number_input_stepper`] pero sobre un texto plano (`String`):
/// el dueño sincroniza el texto con `value` (p. ej. los drafts `String` de
/// la modal de propiedades, que se rellenan al cambiar de entidad). Devuelve
/// el valor confirmado igual que el stepper con `NumberDraft`.
pub fn number_input_stepper_text(
    ui: &mut egui::Ui,
    width: f32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    match number_stepper_core(ui, width, text, value, min, max, step, id_salt, None) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}

/// Grupo de eje estilo Bootstrap `.input-group`: celda de etiqueta
/// (`X`/`Y`/`Z`/`W`, ancho [`AXIS_NUMBER_LABEL_WIDTH`]) pegada sin hueco a
/// la izquierda de un [`number_input_stepper_text`], con borde exterior
/// continuo, separador entre celda y campo y la misma altura (26 px) que el
/// campo. Devuelve el valor confirmado (paso ▲/▼ o blur/Enter, clampado).
/// `width` es el ancho total del grupo (celda + texto + columna de botones).
/// `value` es el valor externo vigente contra el que se compara al confirmar.
pub fn axis_number_input(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    color: Color32,
    text: &mut String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    id_salt: &str,
) -> Option<f32> {
    match number_stepper_core(
        ui,
        width,
        text,
        value,
        min,
        max,
        step,
        id_salt,
        Some(AxisPrefix { label, color }),
    ) {
        StepperOutcome::Pending => None,
        StepperOutcome::Committed(next) => {
            if (next - value).abs() > f32::EPSILON {
                Some(next)
            } else {
                None
            }
        }
    }
}
