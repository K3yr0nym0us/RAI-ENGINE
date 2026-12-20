//! Botones de acción: icono pequeño, icono sólido y botones anchos.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

/// Lado (ancho = alto) del botón de icono pequeño del catálogo. Los campos
/// pegados a uno de estos botones usan este alto para alinearse con él.
pub const SMALL_ICON_BUTTON_SIZE: f32 = 30.0;

/// Botón pequeño de acción interactivo. Devuelve `true` si se pulsó.
pub fn small_icon_button_click(ui: &mut egui::Ui, icon: &str, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(SMALL_ICON_BUTTON_SIZE, SMALL_ICON_BUTTON_SIZE),
        sense,
    );
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, crate::theme::INFO.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(15.0),
        crate::theme::INFO.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Botón de icono 30×30 con relleno sólido (play/stop de animación).
pub fn solid_icon_button_click(
    ui: &mut egui::Ui,
    icon: &str,
    hint: &str,
    fill: Color32,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let alpha = if enabled { 1.0 } else { 0.4 };
    let drawn = if enabled && response.hovered() {
        fill.linear_multiply(0.85)
    } else {
        fill
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        drawn.linear_multiply(alpha),
        Stroke::new(1.0, drawn.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(14.0),
        Color32::WHITE.linear_multiply(alpha),
    );
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Botón ancho interactivo. Devuelve `true` si se pulsó.
pub fn wide_button_click_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    color: Color32,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        Color32::TRANSPARENT,
        Stroke::new(1.0, color.linear_multiply(alpha)),
        StrokeKind::Inside,
    );

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    if !hint.is_empty() {
        let _ = response.on_hover_text(format!("{label} — {hint}"));
    }
    clicked
}

/// Botón ancho sólido (relleno opaco) interactivo. Devuelve `true` si se pulsó.
/// Igual que [`wide_button_click_sized`] (ancho dado, alto 30, icono+etiqueta
/// centrados) pero con relleno `fill`: en hover el relleno se oscurece un 15 %
/// (derivado del propio color) y el borde es un tono más oscuro que el relleno.
/// El texto va en `text_color` (p. ej. un token oscuro sobre rellenos claros
/// como [`crate::theme::INFO`]).
pub fn wide_button_solid_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
) -> bool {
    wide_button_solid_sized_font(
        ui,
        width,
        icon,
        label,
        hint,
        fill,
        text_color,
        FontId::proportional(13.0),
        false,
    )
}

/// Igual que [`wide_button_solid_sized`] pero con la fuente bold del tema
/// (`rai-bold`, icono incluido) y el borde del mismo color que el relleno,
/// para un bloque sólido uniforme.
pub fn wide_button_solid_bold_sized(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
) -> bool {
    wide_button_solid_sized_font(
        ui,
        width,
        icon,
        label,
        hint,
        fill,
        text_color,
        FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn wide_button_solid_sized_font(
    ui: &mut egui::Ui,
    width: f32,
    icon: &str,
    label: &str,
    hint: &str,
    fill: Color32,
    text_color: Color32,
    font: FontId,
    border_same_as_fill: bool,
) -> bool {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.55 };
    let drawn_fill = if enabled && response.hovered() {
        fill.linear_multiply(0.85)
    } else {
        fill
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(5),
        drawn_fill.linear_multiply(alpha),
        Stroke::new(
            1.0,
            drawn_fill.linear_multiply(if border_same_as_fill {
                alpha
            } else {
                0.8 * alpha
            }),
        ),
        StrokeKind::Inside,
    );

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        text_color.linear_multiply(alpha),
    );

    let clicked = enabled && response.clicked();
    if !hint.is_empty() {
        let _ = response.on_hover_text(format!("{label} — {hint}"));
    }
    clicked
}
