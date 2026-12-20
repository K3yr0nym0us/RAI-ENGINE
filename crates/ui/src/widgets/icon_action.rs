//! Acciones de icono compactas para filas de listas.

use egui::{Align2, Color32, FontId, Sense};

/// Icono de acción compacto (filas de escenas). Devuelve `true` si se pulsó.
pub fn icon_action(ui: &mut egui::Ui, icon: &str, size: f32, color: Color32, hint: &str) -> bool {
    let enabled = ui.is_enabled();
    let response = icon_action_response(ui, icon, size, color);
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Como [`icon_action`] pero el glifo se pinta a `glyph_size` en vez de
/// escalar con la caja (`size * 0.78`): la caja clicable sigue siendo
/// `size × size` sin que el icono se vea sobredimensionado frente a un
/// texto de fila más pequeño. Devuelve `true` si se pulsó.
pub fn icon_action_with_glyph_size(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    glyph_size: f32,
    color: Color32,
    hint: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let response = icon_action_paint(ui, icon, size, glyph_size, color);
    let clicked = enabled && response.clicked();
    let _ = response.on_hover_text(hint);
    clicked
}

/// Como [`icon_action`] pero devuelve la respuesta sin tooltip: la vista
/// decide entre `on_hover_text` (habilitado) y `on_disabled_hover_text`
/// (deshabilitado, p. ej. un borrado bloqueado por uso). Sin hint propio.
pub fn icon_action_response(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    color: Color32,
) -> egui::Response {
    icon_action_paint(ui, icon, size, size * 0.78, color)
}

fn icon_action_paint(
    ui: &mut egui::Ui,
    icon: &str,
    size: f32,
    glyph_size: f32,
    color: Color32,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };

    let alpha = if enabled { 1.0 } else { 0.4 };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(glyph_size),
        color.linear_multiply(alpha),
    );

    response
}
