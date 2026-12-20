use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, Vec2};
use egui_phosphor::regular as icons;

use super::super::widgets;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::theme;

pub(super) fn t(locale: Locale, en: &'static str) -> String {
    tr(locale, en).to_string()
}

pub(super) fn muted(text: &str, size: f32) -> RichText {
    RichText::new(text).size(size).color(theme::TEXT_MUTED)
}

pub(super) fn body(text: &str, size: f32) -> RichText {
    RichText::new(text).size(size).color(theme::TEXT)
}

pub(super) fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(muted(text, 12.0));
}

/// Botón con borde (equivalente a `.btn-outline-*` de Bootstrap), icono centrado
/// y ancho calculado a partir del texto.
pub(super) fn outline_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    color: Color32,
    enabled: bool,
    width: Option<f32>,
) -> bool {
    let font = FontId::proportional(12.5);
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon}  {label}")
    };
    let measured = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), color)
        .size()
        .x;
    let width = width.unwrap_or(measured + 20.0).max(30.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.45 };
    let fill = if enabled && response.hovered() {
        color.gamma_multiply(0.14)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        fill,
        Stroke::new(1.0, color.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        color.gamma_multiply(alpha),
    );
    enabled && response.clicked()
}

/// Botón cuadrado de icono (Edit, copiar ID, borrar, play, ...).
pub(super) fn icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    color: Color32,
    tooltip: &str,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.4 };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, color.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        color.gamma_multiply(alpha),
    );
    let response = response.on_hover_text(tooltip);
    enabled && response.clicked()
}

/// Rangos/pasos del stepper de Transform (catálogo, `axis_number_input`).
/// `set_transform` no clampea posición/escala/rotación en el motor
/// (`resolve_axis_update`/`resolve_set_transform_rotation` aceptan cualquier
/// finito, incluidos negativos y cero en escala), así que el rango es
/// generoso y finito; en grados las vueltas no se recortan (el despacho ya
/// envuelve con `shortest_delta` donde aplica) y el cuaternión 2D va por
/// componente en −1..1.
pub(super) const POSITION_MIN: f32 = -1_000_000.0;
pub(super) const POSITION_MAX: f32 = 1_000_000.0;
pub(super) const POSITION_STEP: f32 = 0.1;
pub(super) const ROTATION_DEGREES_MIN: f32 = -36_000.0;
pub(super) const ROTATION_DEGREES_MAX: f32 = 36_000.0;
pub(super) const ROTATION_DEGREES_STEP: f32 = 1.0;
pub(super) const QUAT_MIN: f32 = -1.0;
pub(super) const QUAT_MAX: f32 = 1.0;
pub(super) const QUAT_STEP: f32 = 0.1;
pub(super) const SCALE_MIN: f32 = -10_000.0;
pub(super) const SCALE_MAX: f32 = 10_000.0;
pub(super) const SCALE_STEP: f32 = 0.1;
/// Candado de escala (ghost, solo el glifo): caja clicable de 30 px como el
/// antiguo botón con borde, pero sin pintar recto ni borde; el glifo va a
/// 14 px, a la par del `section_label` de «Scale».
pub(super) const SCALE_LOCK_BUTTON_SIZE: f32 = 30.0;
pub(super) const SCALE_LOCK_ICON_GLYPH: f32 = 14.0;

/// Glifo del candado de escala: cerrado si bloquea, abierto si no.
pub(super) fn scale_lock_icon(locked: bool) -> &'static str {
    if locked {
        icons::LOCK
    } else {
        icons::LOCK_OPEN
    }
}

/// Reparte el ancho disponible en `count` celdas iguales para los campos de
/// transformación. Se calcula una sola vez: `ui.available_width()` se reduce en
/// cada iteración dentro de un `horizontal`, lo que daba inputs de tamaños
/// distintos (el primero ancho, el último estrecho).
pub(super) fn axis_width(ui: &egui::Ui, count: usize) -> f32 {
    let gap = 4.0;
    (ui.available_width() - gap * (count - 1) as f32) / count as f32
}

/// Etiqueta y color de eje (X rojo, Y verde, Z azul, W gris) para la celda
/// del input-group de `axis_number_input` (el pintado vive en el catálogo).
pub(super) fn axis_text(axis: usize) -> (&'static str, Color32) {
    match axis {
        0 => ("X", theme::DANGER),
        1 => ("Y", theme::SUCCESS),
        2 => ("Z", theme::INFO),
        _ => ("W", theme::TEXT_MUTED),
    }
}

pub(super) fn parse_f32(draft: &str) -> Option<f32> {
    draft.trim().parse::<f32>().ok()
}

/// Ancho del stepper entero del editor de animación anidado (modal de 440 px).
pub(super) const ANIMATION_STEPPER_WIDTH: f32 = 110.0;

/// Stepper entero sobre un `u32` sin draft propio (los campos fps/columnas/
/// filas del enum anidado): el texto se reconstruye desde el valor y se
/// espeja en cada frame desde lo tecleado; el stepper clampea al confirmar
/// (paso ▲/▼ o blur/Enter).
pub(super) fn u32_number_stepper(
    ui: &mut egui::Ui,
    width: f32,
    value: &mut u32,
    min: f32,
    max: f32,
    id_salt: &str,
) {
    let mut text = value.to_string();
    if let Some(committed) = widgets::number_input_stepper_text(
        ui,
        width,
        &mut text,
        *value as f32,
        min,
        max,
        1.0,
        id_salt,
    ) {
        *value = committed.round().clamp(min, max) as u32;
    } else if let Some(parsed) = parse_f32(&text) {
        *value = parsed.clamp(0.0, u32::MAX as f32) as u32;
    }
}
