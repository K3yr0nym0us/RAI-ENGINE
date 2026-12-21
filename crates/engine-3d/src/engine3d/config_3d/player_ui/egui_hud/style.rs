use egui::epaint::{EllipseShape, Shape, StrokeKind};
use egui::{Color32, CornerRadius, Rect, Stroke};

pub(in crate::engine3d::config_3d::player_ui) fn color32(color: [f32; 4]) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        channel(color[3]),
    )
}

// Paleta constante de los elementos comunes (la misma del render viejo en
// `common_render`): fondo oscuro, borde azul y texto claro. Estos tipos no
// tienen colores propios en la config (`HudElementStyleProps` solo trae
// fondo/borde/estados para botones y texto para cajas de texto).
pub(super) const COMMON_BG: [f32; 4] = [0.09, 0.10, 0.14, 0.94];
pub(super) const COMMON_BORDER: [f32; 4] = [0.25, 0.52, 0.92, 1.0];
pub(super) const COMMON_TEXT: [f32; 4] = [0.96, 0.97, 1.0, 1.0];
pub(super) const COMMON_TEXT_MUTED: [f32; 4] = [0.55, 0.60, 0.72, 1.0];
pub(super) const COMMON_TRACK: [f32; 4] = [0.30, 0.34, 0.44, 1.0];
/// Contorno amarillo de selección del editor (el mismo de los gizmos NDC).
pub(super) const SELECTED_OUTLINE: [f32; 4] = [1.0, 0.85, 0.2, 0.95];
/// Radio de los discos de esquina de la selección, en NDC (el de los gizmos
/// del editor); el snapshot lo pasa a puntos por elemento.
pub(super) const HANDLE_RADIUS_NDC: f32 = 0.008;

/// Fondo/tinta efectiva por estado, con la misma cascada que el render
/// viejo: `pressed` → `hover` → base (ver `state_background_color` en core
/// y `effective_button_fill` en el render viejo).
pub(super) fn state_color(
    base: Color32,
    hover: Option<Color32>,
    pressed: Option<Color32>,
    hovered: bool,
    is_pressed: bool,
) -> Color32 {
    if is_pressed && let Some(color) = pressed {
        return color;
    }
    if hovered && let Some(color) = hover {
        return color;
    }
    base
}

/// Color egui con el alfa multiplicado por `alpha` (la identidad no toca el
/// color, para no re-cuantizar).
pub(in crate::engine3d::config_3d::player_ui) fn scaled_alpha(
    color: Color32,
    alpha: f32,
) -> Color32 {
    if (alpha - 1.0).abs() < 1e-6 {
        return color;
    }
    // `Color32` guarda premultiplicado: desmultiplicar, escalar el alfa y
    // repremultiplicar (usar `r()/g()/b()` directos oscurecería dos veces).
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let alpha = ((a as f32) * alpha.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

pub(super) fn scaled_alpha_opt(color: Option<Color32>, alpha: f32) -> Option<Color32> {
    color.map(|color| scaled_alpha(color, alpha))
}

pub(super) const HOVER_OUTLINE_COLOR: [f32; 4] = [0.35, 0.75, 1.0, 0.95];

/// egui 0.36 guarda el radio de esquina en puntos como `u8`.
pub(super) fn corner_radius(radius_pts: f32) -> CornerRadius {
    CornerRadius::same(radius_pts.round().clamp(0.0, 255.0) as u8)
}

/// Caja común de TextInput/Range/Select/Radio: el fondo y el borde
/// constantes del render viejo (esquinas rectas, como entonces).
pub(super) fn paint_common_frame(painter: &egui::Painter, rect: Rect) {
    painter.add(Shape::rect_filled(
        rect,
        CornerRadius::ZERO,
        color32(COMMON_BG),
    ));
    painter.add(Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color32(COMMON_BORDER)),
        StrokeKind::Inside,
    ));
}

/// Contorno amarillo + discos de esquina de la selección en edición (en el
/// pase egui va encima del relleno del widget; en gizmos NDC quedaría
/// tapado por él).
pub(super) fn paint_selected_outline(painter: &egui::Painter, rect: Rect, handle_radius: f32) {
    let color = color32(SELECTED_OUTLINE);
    painter.add(Shape::rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    ));
    // Radio 0 = multiselección: contorno sin discos de resize.
    if handle_radius > 0.0 {
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ] {
            painter.add(Shape::Ellipse(EllipseShape {
                center: corner,
                radius: egui::Vec2::splat(handle_radius),
                fill: color,
                stroke: Stroke::NONE,
                angle: 0.0,
            }));
        }
    }
}

/// Relleno y borde del marco de edición de una caja de texto según su
/// estado (los mismos tonos que el viejo marco NDC de `hud.rs`): editando
/// manda sobre seleccionado; seleccionado sin discos (multiselección)
/// lleva el borde amarillo de selección; sin selección, marco base tenue
/// que solo marca la extensión de la caja (imprescindible para ver y
/// clicar cajas vacías).
pub(super) fn text_frame_colors(
    selected: bool,
    editing: bool,
    show_handles: bool,
) -> ([f32; 4], [f32; 4]) {
    let fill = if editing {
        [0.22_f32, 0.48, 0.95, 0.48]
    } else if selected {
        [0.2_f32, 0.46, 0.9, 0.42]
    } else {
        [0.18_f32, 0.42, 0.88, 0.38]
    };
    let border = if editing {
        [1.0_f32, 0.92, 0.35, 0.95]
    } else if selected && !show_handles {
        // Multiselección: contorno amarillo sin discos de resize.
        [1.0_f32, 0.85, 0.2, 0.95]
    } else if selected {
        [0.98_f32, 0.99, 1.0, 0.95]
    } else {
        [0.92_f32, 0.94, 1.0, 0.88]
    };
    (fill, border)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    #[test]
    fn color32_clamps_channels() {
        assert_eq!(
            color32([1.5, -0.5, 0.5, 1.0]),
            Color32::from_rgba_unmultiplied(255, 0, 128, 255)
        );
    }

    #[test]
    fn state_color_falls_back_pressed_to_hover_to_base() {
        let base = Color32::BLACK;
        let hover = Color32::WHITE;
        assert_eq!(state_color(base, Some(hover), None, true, true), hover);
        assert_eq!(state_color(base, Some(hover), None, false, false), base);
        let pressed = Color32::RED;
        assert_eq!(
            state_color(base, Some(hover), Some(pressed), true, true),
            pressed
        );
        assert_eq!(
            state_color(base, Some(hover), Some(pressed), true, false),
            hover
        );
    }

    #[test]
    fn text_frame_colors_match_the_old_ndc_gizmo_states() {
        // Base (sin selección): marco tenue de los elementos de plantilla.
        assert_eq!(
            text_frame_colors(false, false, false),
            ([0.18, 0.42, 0.88, 0.38], [0.92, 0.94, 1.0, 0.88])
        );
        // Seleccionado con selección única (discos): borde casi blanco.
        assert_eq!(
            text_frame_colors(true, false, true),
            ([0.2, 0.46, 0.9, 0.42], [0.98, 0.99, 1.0, 0.95])
        );
        // Multiselección (sin discos): borde amarillo de selección.
        assert_eq!(
            text_frame_colors(true, false, false),
            ([0.2, 0.46, 0.9, 0.42], [1.0, 0.85, 0.2, 0.95])
        );
        // Editando manda sobre seleccionado.
        assert_eq!(
            text_frame_colors(true, true, true),
            ([0.22, 0.48, 0.95, 0.48], [1.0, 0.92, 0.35, 0.95])
        );
    }
}
