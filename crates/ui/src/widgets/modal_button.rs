//! Botones y tarjetas de acción de las modales.

use egui::{Align2, Color32, FontId, Sense, Stroke, StrokeKind};

/// Color de un botón de modal según la acción que ejecuta.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModalButtonStyle {
    /// Acción principal (aplicar, confirmar, importar): verde.
    Primary,
    /// Acción destructiva (limpiar): rojo.
    Danger,
    /// Descartar o cerrar: sin relleno.
    Secondary,
}

/// Botón de modal con icono y color por acción. Devuelve `true` si se pulsó.
///
/// Se pinta a mano (como el resto de botones anchos) para centrar icono + texto
/// y controlar el relleno de hover; `egui::Button` alinea a la izquierda al
/// estirarse y no cambia el `fill` personalizado al pasar el ratón.
pub fn modal_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
) -> bool {
    modal_button_font(
        ui,
        icon,
        label,
        style,
        width,
        enabled,
        FontId::proportional(13.0),
    )
}

/// Igual que `modal_button` pero con la fuente bold del tema.
pub fn modal_button_bold(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
) -> bool {
    modal_button_font(
        ui,
        icon,
        label,
        style,
        width,
        enabled,
        FontId::new(13.0, egui::FontFamily::Name("rai-bold".into())),
    )
}

/// Botón de modal con el icono centrado y dos líneas de texto apiladas
/// (acción principal partida, p. ej. «Importar en» / «esta categoría»).
pub fn modal_button_stacked(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    style: ModalButtonStyle,
    size: egui::Vec2,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };
    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    let color = text_color.linear_multiply(alpha);
    let center = rect.center();
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.30),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(19.0),
        color,
    );
    for (offset, line) in [(0.60, top), (0.80, bottom)] {
        painter.text(
            egui::pos2(center.x, rect.min.y + size.y * offset),
            Align2::CENTER_CENTER,
            line,
            FontId::proportional(12.5),
            color,
        );
    }

    enabled && response.clicked()
}

/// Card-sized action for a grid of resource cards: `top` text above, the
/// centered icon and `bottom` text below, inside a filled card with the same
/// footprint as a resource card. Returns `true` if it was clicked.
pub fn action_card_stacked(
    ui: &mut egui::Ui,
    icon: &str,
    top: &str,
    bottom: &str,
    style: ModalButtonStyle,
    size: egui::Vec2,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };
    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(8),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    let color = text_color.linear_multiply(alpha);
    let center = rect.center();
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.20),
        Align2::CENTER_CENTER,
        top,
        FontId::proportional(12.5),
        color,
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(26.0),
        color,
    );
    painter.text(
        egui::pos2(center.x, rect.min.y + size.y * 0.80),
        Align2::CENTER_CENTER,
        bottom,
        FontId::proportional(12.5),
        color,
    );

    enabled && response.clicked()
}

/// Colores (relleno, borde, texto) de un botón de modal según su acción.
fn modal_button_palette(style: ModalButtonStyle, hovered: bool) -> (Color32, Color32, Color32) {
    match style {
        ModalButtonStyle::Primary => {
            let fill = if hovered {
                crate::theme::SUCCESS_HOVER
            } else {
                crate::theme::SUCCESS
            };
            (fill, fill, Color32::WHITE)
        }
        ModalButtonStyle::Danger => {
            let fill = if hovered {
                crate::theme::DANGER_HOVER
            } else {
                crate::theme::DANGER
            };
            (fill, fill, Color32::WHITE)
        }
        // Botón secundario: fondo gris, sin borde y texto blanco (también en hover).
        ModalButtonStyle::Secondary => {
            let fill = if hovered {
                crate::theme::SECONDARY_HOVER
            } else {
                crate::theme::OUTLINE_SECONDARY
            };
            (fill, Color32::TRANSPARENT, Color32::WHITE)
        }
    }
}

fn modal_button_font(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    style: ModalButtonStyle,
    width: f32,
    enabled: bool,
    font: FontId,
) -> bool {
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
    let hovered = enabled && response.hovered();
    let alpha = if enabled { 1.0 } else { 0.45 };

    let (fill, stroke, text_color) = modal_button_palette(style, hovered);

    let text = if icon.is_empty() {
        label.to_owned()
    } else {
        format!("{icon}  {label}")
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect(
        rect,
        egui::CornerRadius::same(6),
        fill.linear_multiply(alpha),
        Stroke::new(1.0, stroke.linear_multiply(alpha)),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        text_color.linear_multiply(alpha),
    );

    enabled && response.clicked()
}
