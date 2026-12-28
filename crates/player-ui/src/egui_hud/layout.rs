use egui::{Color32, FontId, Rect, Vec2};
use rai_engine_core::player_ui::config::{
    PlayerUiButton, UiHudRect, effective_hud_rect, quantize_range_value,
};

use super::snapshot::HudRef;

/// Rect NDC (centro+tamaño) a rect egui en puntos del viewport.
/// `viewport_pts` es el tamaño del viewport en puntos (px / ppp).
pub fn ndc_rect_to_points(rect: UiHudRect, viewport_pts: Vec2) -> Rect {
    let x = (rect.center_x - rect.width * 0.5 + 1.0) * 0.5 * viewport_pts.x;
    let y = (1.0 - (rect.center_y + rect.height * 0.5)) * 0.5 * viewport_pts.y;
    Rect::from_min_size(
        egui::pos2(x, y),
        egui::vec2(
            rect.width.max(0.0) * 0.5 * viewport_pts.x,
            rect.height.max(0.0) * 0.5 * viewport_pts.y,
        ),
    )
}

/// Authored rect → points at this viewport, through the render-time
/// uniform layout transform (`effective_hud_rect`), so shapes, pitches
/// and gaps keep their proportions at any aspect.
pub(super) fn effective_rect_points(authored: UiHudRect, viewport_pts: Vec2) -> Rect {
    ndc_rect_to_points(
        effective_hud_rect(authored, viewport_pts.x, viewport_pts.y),
        viewport_pts,
    )
}

/// Authored rect animated (offset in reference px → authored NDC, scale
/// about the centre, same semantics as the 2D `animated_rect` on rebuild
/// clones), then through the render-time Y transform to points. Returns
/// the rect and the alpha to multiply into the element colours.
pub(super) fn transformed_effective_rect_points(
    authored: UiHudRect,
    tr: rai_engine_core::player_ui::HudAnimationTransform,
    viewport_pts: Vec2,
) -> (Rect, f32) {
    if tr.is_identity() {
        return (effective_rect_points(authored, viewport_pts), 1.0);
    }
    let animated = rai_engine_core::player_ui::hud_rect_with_transform(authored, tr);
    (
        effective_rect_points(animated, viewport_pts),
        tr.alpha.clamp(0.0, 1.0),
    )
}

/// Clave de script de un botón al clicar: su `key`, o el id si está vacía
/// (misma regla que el viejo `ui_menu_target_key`).
pub(super) fn button_script_key(btn: &PlayerUiButton) -> String {
    let key = btn.key.trim();
    if key.is_empty() {
        btn.id.to_string()
    } else {
        key.to_string()
    }
}

/// Tamaño de fuente (puntos) de una caja de texto: el persistido reescalado
/// a 1080p, o el fallback histórico (`0.62·alto del rect`) si es `0`.
pub(super) fn text_box_font_size_pts(
    font_size: f32,
    rect_height_pts: f32,
    round_scale: f32,
) -> f32 {
    if font_size > 0.0 && font_size.is_finite() {
        font_size * round_scale
    } else {
        rect_height_pts * 0.62
    }
}

/// Trunca por caracteres como `PlayerUiTextInput::truncated_to_max_length`.
pub(super) fn truncate_chars(value: &str, max_length: u32) -> String {
    if max_length == 0 {
        return value.to_owned();
    }
    value.chars().take(max_length as usize).collect()
}

/// Valor cuantizado de un Range ya con el widget aplicado (paso `<= 0` =
/// continuo), con la misma regla de core que usaba el arrastre viejo.
pub(super) fn range_action_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    quantize_range_value(value, min, max, step)
}

/// Orden de dibujo unificado: ascendente por (`z_index`, id), como el
/// `hud_draw_order_all` de core pero sobre los items ya resueltos del
/// snapshot (incluye elementos comunes y barras de vida).
pub(super) fn sort_hud_refs(mut refs: Vec<(i32, u32, HudRef)>) -> Vec<HudRef> {
    refs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    refs.into_iter()
        .map(|(_, _, reference)| reference)
        .collect()
}

/// Altura de línea en puntos de una medida con esa fuente (para centrar
/// verticalmente los widgets en su rect).
pub(super) fn line_height_pts(ui: &egui::Ui, font_id: &FontId) -> f32 {
    ui.painter()
        .layout(
            "Ag".to_owned(),
            font_id.clone(),
            Color32::WHITE,
            f32::INFINITY,
        )
        .size()
        .y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_button(texture_path: Option<&str>) -> PlayerUiButton {
        PlayerUiButton {
            id: 1,
            key: "play".to_string(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".to_string(),
            round: 4.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
            texture_path: texture_path.map(str::to_owned),
            transparency_background: 1.0,
            text: rai_engine_core::i18n::TextValue::literal("Play"),
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 1.0,
            hover_background_color: None,
            pressed_background_color: None,
            hover_text_color: None,
            pressed_text_color: None,
            hover_sound: String::new(),
            select_sound: String::new(),
            font_path: String::new(),
            font_name: String::new(),
            font_size: 30.0,
            padding_x: 12.0,
            padding_y: 12.0,
            border_color: [0.25, 0.52, 0.92, 1.0],
            border_weight: 1.4,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
            source_aspect: 4.0,
            z_index: 0,
            locked: false,
            animation: rai_engine_core::player_ui::HudElementAnimation::None,
            animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: rai_engine_core::player_ui::HudElementAnimation::None,
            exit_animation_duration: rai_engine_core::player_ui::DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: rai_engine_core::player_ui::DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }

    #[test]
    fn textured_buttons_keep_their_script_key_and_texture_path() {
        // Fase 2: el botón con textura también va por egui (no cae a legacy).
        let plain = test_button(None);
        assert_eq!(button_script_key(&plain), "play");

        let mut textured = test_button(Some("btn.png"));
        assert_eq!(button_script_key(&textured), "play");
        assert_eq!(
            textured.texture_path.as_deref(),
            Some("btn.png"),
            "la textura viaja en el snapshot para subirla a egui"
        );

        // Sin clave, el click cae al id (regla del viejo hit-test de menú).
        textured.key = "  ".to_string();
        textured.id = 42;
        assert_eq!(button_script_key(&textured), "42");
    }

    #[test]
    fn ndc_rect_maps_to_viewport_points_top_left() {
        let rect = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
        };
        let points = ndc_rect_to_points(rect, egui::vec2(1000.0, 800.0));
        assert!((points.min.x - 410.0).abs() < 1e-4, "x={}", points.min.x);
        assert!((points.min.y - 382.0).abs() < 1e-4, "y={}", points.min.y);
        // 0.36 NDC de ancho sobre un rango NDC de 2.0 → 18 % de 1000 px.
        assert!((points.width() - 180.0).abs() < 1e-4);
        assert!((points.height() - 36.0).abs() < 1e-4);
        // Un rect pegado a la esquina superior derecha NDC (1, 1) toca el
        // borde superior y el derecho del viewport.
        let corner = ndc_rect_to_points(
            UiHudRect {
                center_x: 0.9,
                center_y: 0.9,
                width: 0.2,
                height: 0.2,
            },
            egui::vec2(1000.0, 800.0),
        );
        assert!((corner.max.x - 1000.0).abs() < 1e-4);
        assert!(corner.min.y.abs() < 1e-4);
    }

    #[test]
    fn hud_refs_sort_by_z_then_id_across_kinds() {
        let refs = sort_hud_refs(vec![
            (2, 5, HudRef::Text(0)),
            (1, 9, HudRef::Button(0)),
            (2, 3, HudRef::Range(0)),
            (1, 4, HudRef::Select(0)),
        ]);
        assert_eq!(
            refs,
            vec![
                HudRef::Select(0),
                HudRef::Button(0),
                HudRef::Range(0),
                HudRef::Text(0)
            ]
        );
    }

    #[test]
    fn hud_refs_sort_z0_before_z1_and_negatives_first() {
        // Repro del editor: z0 se dibuja primero (z1 encima) y los z
        // negativos van antes que el 0; la barra de vida compite en el
        // mismo orden que el resto de tipos.
        let refs = sort_hud_refs(vec![
            (1, 2, HudRef::Button(0)),
            (0, 1, HudRef::Text(0)),
            (-4, 7, HudRef::LifeBar(0)),
            (0, 3, HudRef::LifeBar(1)),
        ]);
        assert_eq!(
            refs,
            vec![
                HudRef::LifeBar(0),
                HudRef::Text(0),
                HudRef::LifeBar(1),
                HudRef::Button(0)
            ]
        );
    }

    #[test]
    fn text_box_font_size_falls_back_to_rect_height_when_zero() {
        // Persistido: 30 px a 1080p sobre viewport de 540 pt → 15 pt.
        assert!((text_box_font_size_pts(30.0, 100.0, 0.5) - 15.0).abs() < 1e-4);
        // Fallback histórico: 0.62 del alto del rect.
        assert!((text_box_font_size_pts(0.0, 100.0, 0.5) - 62.0).abs() < 1e-4);
    }

    #[test]
    fn range_action_quantizes_like_the_old_drag() {
        assert_eq!(range_action_value(26.0, 0.0, 100.0, 10.0), 30.0);
        assert_eq!(range_action_value(26.0, 0.0, 100.0, 1.0), 26.0);
        assert_eq!(range_action_value(150.0, 0.0, 100.0, 1.0), 100.0);
        assert!((range_action_value(26.0, 0.0, 100.0, 0.0) - 26.0).abs() < 1e-4);
    }

    #[test]
    fn truncate_chars_respects_max_length() {
        assert_eq!(truncate_chars("abcdef", 0), "abcdef");
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("áéí", 2), "áé");
    }
}
