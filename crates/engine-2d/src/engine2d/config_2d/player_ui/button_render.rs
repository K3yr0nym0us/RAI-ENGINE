//! Renderizado NDC de botones HUD (forma, borde, textura, etiqueta).

use crate::engine2d::gizmo::GizmoVertex;
use crate::engine2d::screen_hud_image::ScreenHudAtlas;
use crate::text::hud_button_style;

use super::config::{HasUiHudRect, PlayerUiButton, UiHudRect, box_corners};
use super::font::build_hud_label_glyph;
use super::ndc_draw::{append_rect_fill, append_rect_outline, push_handle_disc, push_quad};
use super::text_render::HANDLE_RADIUS;

/// `true` si `key` nombra a este botón (clave vacía nunca casa: el foco por
/// id de botones sin clave no se pinta como hover).
fn button_matches_focus_key(btn: &PlayerUiButton, key: Option<&str>) -> bool {
    key.is_some_and(|key| !key.is_empty() && key == btn.key)
}

/// Contrato de visibilidad (core, `PlayerUiButton::visible`): en play manda
/// `visible`; en edición el editor siempre muestra el botón.
fn button_should_render(btn: &PlayerUiButton, edit_active: bool) -> bool {
    edit_active || btn.visible
}

/// Fondo efectivo: color de estado (`pressed` → `hover`, ver core) tal cual,
/// o la base multiplicada por `transparency_background`. El borde nunca tiene
/// estado: siempre usa `border_color` base.
fn effective_button_fill(btn: &PlayerUiButton, hovered: bool, pressed: bool) -> [f32; 4] {
    if let Some(color) = btn.state_background_color(hovered, pressed) {
        return color;
    }
    let mut fill = btn.background_color;
    fill[3] *= btn.transparency_background.clamp(0.0, 1.0);
    fill
}

/// Tinta efectiva del texto: color de estado tal cual, o la base multiplicada
/// por `transparency_text`.
fn effective_button_text_tint(btn: &PlayerUiButton, hovered: bool, pressed: bool) -> [f32; 4] {
    if let Some(color) = btn.state_text_color(hovered, pressed) {
        return color;
    }
    let mut tint = btn.text_color;
    tint[3] *= btn.transparency_text.clamp(0.0, 1.0);
    tint
}

pub fn append_button_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    buttons: &[PlayerUiButton],
    selected: Option<u32>,
    focused_key: Option<&str>,
    pressed_key: Option<&str>,
    edit_active: bool,
    show_handles: bool,
) {
    for btn in buttons {
        if !button_should_render(btn, edit_active) {
            continue;
        }
        let rect = btn.ui_hud_rect();
        let is_selected = selected == Some(btn.id);
        let hovered = button_matches_focus_key(btn, focused_key);
        let pressed = button_matches_focus_key(btn, pressed_key);
        let fill = effective_button_fill(btn, hovered, pressed);
        if btn.texture_path.is_none() {
            append_button_shape_fill(verts, btn, rect, fill);
        }
        if btn.border_weight > 0.0 {
            append_button_border(verts, btn, rect);
        }
        if is_selected {
            append_rect_outline(verts, rect, [1.0_f32, 0.85, 0.2, 0.95]);
            if show_handles {
                let (x0, y0, x1, y1) = box_corners(rect);
                let handle_color = [1.0_f32, 0.85, 0.2, 0.95];
                for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                    push_handle_disc(verts, cx, cy, HANDLE_RADIUS, handle_color);
                }
            }
        }
    }
}

pub fn append_button_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    buttons: &[PlayerUiButton],
    atlas: &mut ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    focused_key: Option<&str>,
    pressed_key: Option<&str>,
    edit_active: bool,
) -> bool {
    for btn in buttons {
        if !button_should_render(btn, edit_active) {
            continue;
        }
        if let Some(path) = btn.texture_path.as_deref() {
            super::font::build_hud_texture_quad_cached(
                path,
                btn.ui_hud_rect(),
                viewport_w,
                viewport_h,
                texture_cache,
                atlas,
                instances,
                1.0,
            );
        }
        let Ok(resolved) = i18n.resolve(&btn.text) else {
            log::warn!(
                "[player-ui] no se pudo resolver texto para botón {}",
                btn.id
            );
            continue;
        };
        let text = resolved.display;
        if text.trim().is_empty() {
            continue;
        }
        let family = match i18n.ensure_font(&btn.font_path, &btn.font_name) {
            Ok(family) => family,
            Err(error) => {
                log::warn!(
                    "[player-ui] no se pudo cargar fuente para botón {}: {error}",
                    btn.id
                );
                continue;
            }
        };
        let hovered = button_matches_focus_key(btn, focused_key);
        let pressed = button_matches_focus_key(btn, pressed_key);
        let tint = effective_button_text_tint(btn, hovered, pressed);
        let rect = btn.ui_hud_rect();
        let (width_px, height_px) = super::font::hud_pixel_size(rect, viewport_w, viewport_h);
        let language = i18n.text_shaping_language(&btn.text);
        // Tamaño persistido (px a 1080p) reescalado al viewport actual.
        let font_size_px = btn.font_size * super::config::hud_layout_scale(viewport_w, viewport_h);
        let style = hud_button_style(
            family,
            width_px,
            height_px,
            tint,
            Some(&language),
            font_size_px,
        );
        let cache_key = super::font::hud_text_cache_key(&text, &style);
        if !build_hud_label_glyph(
            i18n.text_system_mut(),
            &text,
            &style,
            &cache_key,
            rect,
            viewport_w,
            viewport_h,
            atlas,
            text_cache,
            texture_cache,
            instances,
        ) {
            return false;
        }
    }
    true
}

pub fn append_button_hover_outline(verts: &mut Vec<GizmoVertex>, button: &PlayerUiButton) {
    if !button.visible {
        return;
    }
    append_rect_outline(verts, button.ui_hud_rect(), [0.35, 0.75, 1.0, 0.95]);
}

fn append_button_shape_fill(
    verts: &mut Vec<GizmoVertex>,
    btn: &PlayerUiButton,
    rect: UiHudRect,
    color: [f32; 4],
) {
    match btn.shape_type.as_str() {
        "diamond" => push_diamond(verts, rect, color),
        "triangle" => push_triangle(verts, rect, color),
        "circle" => push_circle(verts, rect, color),
        _ => push_rounded_rect(verts, rect, btn.round, color),
    }
}

fn push_diamond(verts: &mut Vec<GizmoVertex>, rect: UiHudRect, color: [f32; 4]) {
    let (x0, y0, x1, y1) = super::config::box_corners(rect);
    let cx = rect.center_x;
    let cy = rect.center_y;
    push_quad(
        verts,
        [cx, y1, 0.0],
        [x1, cy, 0.0],
        [cx, y0, 0.0],
        [cx, y1, 0.0],
        color,
    );
    push_quad(
        verts,
        [cx, y1, 0.0],
        [x0, cy, 0.0],
        [cx, y0, 0.0],
        [x1, cy, 0.0],
        color,
    );
}

fn push_triangle(verts: &mut Vec<GizmoVertex>, rect: UiHudRect, color: [f32; 4]) {
    let (x0, y0, x1, y1) = super::config::box_corners(rect);
    let apex = [rect.center_x, y1, 0.0];
    let bl = [x0, y0, 0.0];
    let br = [x1, y0, 0.0];
    push_quad(verts, apex, bl, br, apex, color);
}

fn push_circle(verts: &mut Vec<GizmoVertex>, rect: UiHudRect, color: [f32; 4]) {
    let segments = 24;
    let rx = rect.width * 0.5;
    let ry = rect.height * 0.5;
    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let p0 = [
            rect.center_x + a0.cos() * rx,
            rect.center_y + a0.sin() * ry,
            0.0,
        ];
        let p1 = [
            rect.center_x + a1.cos() * rx,
            rect.center_y + a1.sin() * ry,
            0.0,
        ];
        push_quad(
            verts,
            [rect.center_x, rect.center_y, 0.0],
            p0,
            p1,
            [rect.center_x, rect.center_y, 0.0],
            color,
        );
    }
}

/// NDC por píxel de referencia para `round`/`border_weight`.
///
/// Ambos campos se documentan en core como píxeles (`round`: "radio de
/// esquina en píxeles, 0..=64" en `HudElementStyleProps`), y la conversión
/// píxel→NDC del HUD es `2 * px / viewport` (la inversa de `hud_pixel_size`).
/// Este render no recibe el viewport (las primitivas `push_*` son constantes
/// NDC independientes de la resolución, como `HANDLE_RADIUS`), así que se usa
/// la altura de referencia 1080 de forma isotrópica en NDC: el arco es circular
/// en NDC y su tamaño en píxeles reales varía con la resolución efectiva.
const NDC_PER_PX: f32 = 2.0 / 1080.0;
/// Segmentos por esquina del arco (el círculo completo usa 24 en total).
const CORNER_SEGMENTS: usize = 6;

fn rounded_rect_radius_ndc(rect: UiHudRect, round_px: f32) -> f32 {
    let round = round_px.clamp(0.0, 64.0);
    if round <= 0.0 || round.is_nan() {
        return 0.0;
    }
    (round * NDC_PER_PX)
        .min((rect.width * 0.5).max(0.0))
        .min((rect.height * 0.5).max(0.0))
}

fn border_thickness_ndc(rect: UiHudRect, border_weight: f32) -> f32 {
    if border_weight <= 0.0 || border_weight.is_nan() {
        return 0.0;
    }
    (border_weight * NDC_PER_PX)
        .min((rect.width * 0.5).max(0.0))
        .min((rect.height * 0.5).max(0.0))
}

/// Perímetro del rect redondeado en orden antihorario (arcos teselados).
fn rounded_rect_perimeter(rect: UiHudRect, radius: f32) -> Vec<[f32; 2]> {
    let (x0, y0, x1, y1) = box_corners(rect);
    let corners = [
        ([x1 - radius, y1 - radius], 0.0),
        ([x0 + radius, y1 - radius], std::f32::consts::FRAC_PI_2),
        ([x0 + radius, y0 + radius], std::f32::consts::PI),
        (
            [x1 - radius, y0 + radius],
            std::f32::consts::FRAC_PI_2 * 3.0,
        ),
    ];
    let mut points = Vec::with_capacity(4 * (CORNER_SEGMENTS + 1));
    for (center, start) in corners {
        for i in 0..=CORNER_SEGMENTS {
            let angle = start + (i as f32 / CORNER_SEGMENTS as f32) * std::f32::consts::FRAC_PI_2;
            points.push([
                center[0] + angle.cos() * radius,
                center[1] + angle.sin() * radius,
            ]);
        }
    }
    points
}

fn push_rounded_rect(
    verts: &mut Vec<GizmoVertex>,
    rect: UiHudRect,
    round_px: f32,
    color: [f32; 4],
) {
    let radius = rounded_rect_radius_ndc(rect, round_px);
    if radius <= 0.0 {
        append_rect_fill(verts, rect, color);
        return;
    }
    // Fan desde el centro sobre el perímetro teselado, igual que `push_circle`
    // (la forma redondeada es convexa, así que el fan la cubre sin huecos).
    let perimeter = rounded_rect_perimeter(rect, radius);
    let center = [rect.center_x, rect.center_y, 0.0];
    for i in 0..perimeter.len() {
        let next = perimeter[(i + 1) % perimeter.len()];
        let p0 = perimeter[i];
        push_quad(
            verts,
            center,
            [p0[0], p0[1], 0.0],
            [next[0], next[1], 0.0],
            center,
            color,
        );
    }
}

fn append_button_border(verts: &mut Vec<GizmoVertex>, btn: &PlayerUiButton, rect: UiHudRect) {
    let thickness = border_thickness_ndc(rect, btn.border_weight);
    if thickness <= 0.0 {
        return;
    }
    // Solo la forma rect sigue la esquina redondeada; el resto conserva el
    // marco rectangular que ya dibujaba `append_rect_outline`.
    let is_rect_shape = !matches!(btn.shape_type.as_str(), "circle" | "diamond" | "triangle");
    let radius = if is_rect_shape {
        rounded_rect_radius_ndc(rect, btn.round)
    } else {
        0.0
    };
    if radius > 0.0 {
        append_rounded_rect_border(verts, rect, radius, thickness, btn.border_color);
    } else {
        append_rect_border_bands(verts, rect, thickness, btn.border_color);
    }
}

/// Marco rectangular como 4 bandas sin solape (el outline de líneas es fijo).
fn append_rect_border_bands(
    verts: &mut Vec<GizmoVertex>,
    rect: UiHudRect,
    thickness: f32,
    color: [f32; 4],
) {
    let (x0, y0, x1, y1) = box_corners(rect);
    let tx = thickness.min((rect.width * 0.5).max(0.0));
    let ty = thickness.min((rect.height * 0.5).max(0.0));
    push_quad(
        verts,
        [x0, y1 - ty, 0.0],
        [x1, y1 - ty, 0.0],
        [x1, y1, 0.0],
        [x0, y1, 0.0],
        color,
    );
    push_quad(
        verts,
        [x0, y0, 0.0],
        [x1, y0, 0.0],
        [x1, y0 + ty, 0.0],
        [x0, y0 + ty, 0.0],
        color,
    );
    push_quad(
        verts,
        [x0, y0 + ty, 0.0],
        [x0 + tx, y0 + ty, 0.0],
        [x0 + tx, y1 - ty, 0.0],
        [x0, y1 - ty, 0.0],
        color,
    );
    push_quad(
        verts,
        [x1 - tx, y0 + ty, 0.0],
        [x1, y0 + ty, 0.0],
        [x1, y1 - ty, 0.0],
        [x1 - tx, y1 - ty, 0.0],
        color,
    );
}

/// Borde como anillo entre el perímetro redondeado exterior y el interior
/// (rect insetado por el grosor, radio reducido en la misma cantidad).
fn append_rounded_rect_border(
    verts: &mut Vec<GizmoVertex>,
    rect: UiHudRect,
    radius: f32,
    thickness: f32,
    color: [f32; 4],
) {
    let outer = rounded_rect_perimeter(rect, radius);
    let inner_rect = UiHudRect {
        center_x: rect.center_x,
        center_y: rect.center_y,
        width: (rect.width - 2.0 * thickness).max(0.0),
        height: (rect.height - 2.0 * thickness).max(0.0),
    };
    let inner_radius = (radius - thickness)
        .max(0.0)
        .min(inner_rect.width * 0.5)
        .min(inner_rect.height * 0.5);
    let inner = rounded_rect_perimeter(inner_rect, inner_radius);
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        push_quad(
            verts,
            [outer[i][0], outer[i][1], 0.0],
            [outer[j][0], outer[j][1], 0.0],
            [inner[j][0], inner[j][1], 0.0],
            [inner[i][0], inner[i][1], 0.0],
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rect() -> UiHudRect {
        // Mismo tamaño NDC que el botón por defecto (`default_button_size_ndc`).
        UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.36,
            height: 0.09,
        }
    }

    #[test]
    fn rounded_rect_zero_round_matches_plain_rect_fill() {
        let color = [1.0, 0.0, 0.0, 1.0];
        let mut plain = Vec::new();
        append_rect_fill(&mut plain, test_rect(), color);

        let mut rounded = Vec::new();
        push_rounded_rect(&mut rounded, test_rect(), 0.0, color);

        assert_eq!(rounded.len(), plain.len());
        assert!(
            rounded
                .iter()
                .zip(&plain)
                .all(|(a, b)| a.position == b.position && a.color == b.color)
        );
    }

    #[test]
    fn rounded_rect_positive_round_adds_verts_within_bounds() {
        let mut verts = Vec::new();
        push_rounded_rect(&mut verts, test_rect(), 4.0, [1.0, 0.0, 0.0, 1.0]);

        assert!(verts.len() > 6, "round > 0 debe teselar las esquinas");
        assert!(
            verts
                .iter()
                .all(|v| v.position[0].abs() <= 0.18 + 1e-6 && v.position[1].abs() <= 0.045 + 1e-6)
        );
        // Ningún vértice del arco pisa la esquina recta del rect.
        assert!(
            !verts.iter().any(
                |v| (v.position[0] - 0.18).abs() < 1e-6 && (v.position[1] - 0.045).abs() < 1e-6
            )
        );
    }

    #[test]
    fn rounded_rect_radius_clamps_to_half_smaller_side() {
        assert!((rounded_rect_radius_ndc(test_rect(), 4.0) - 4.0 * NDC_PER_PX).abs() < 1e-6);
        assert!((rounded_rect_radius_ndc(test_rect(), 64.0) - 0.045).abs() < 1e-6);
        assert_eq!(rounded_rect_radius_ndc(test_rect(), 0.0), 0.0);
    }

    #[test]
    fn border_thickness_scales_with_weight_and_clamps_to_rect() {
        assert_eq!(border_thickness_ndc(test_rect(), 0.0), 0.0);
        assert_eq!(border_thickness_ndc(test_rect(), -1.0), 0.0);
        let t1 = border_thickness_ndc(test_rect(), 1.0);
        let t2 = border_thickness_ndc(test_rect(), 2.0);
        assert!((t2 - 2.0 * t1).abs() < 1e-6);
        assert!((border_thickness_ndc(test_rect(), 1_000.0) - 0.045).abs() < 1e-6);

        let mut bands = Vec::new();
        append_rect_border_bands(&mut bands, test_rect(), 1.4 * NDC_PER_PX, [0.0; 4]);
        assert_eq!(bands.len(), 24);

        let mut ring = Vec::new();
        append_rounded_rect_border(
            &mut ring,
            test_rect(),
            rounded_rect_radius_ndc(test_rect(), 8.0),
            1.4 * NDC_PER_PX,
            [0.0; 4],
        );
        assert_eq!(ring.len(), 4 * (CORNER_SEGMENTS + 1) * 6);
    }

    fn test_button() -> PlayerUiButton {
        PlayerUiButton {
            id: 1,
            key: "play".to_string(),
            visible: true,
            script_rhai: String::new(),
            shape_type: "rect".to_string(),
            round: 0.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
            texture_path: None,
            transparency_background: 0.5,
            text: rai_engine_core::i18n::TextValue::literal("Play"),
            text_color: [1.0, 1.0, 1.0, 1.0],
            transparency_text: 0.5,
            hover_background_color: Some([0.1, 0.2, 0.3, 0.4]),
            pressed_background_color: Some([0.5, 0.6, 0.7, 0.8]),
            hover_text_color: Some([0.9, 0.8, 0.7, 0.6]),
            pressed_text_color: None,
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
    fn state_colors_replace_base_fill_and_text_without_transparency() {
        let btn = test_button();
        // Base: alfa multiplicado por transparency_*.
        assert_eq!(
            effective_button_fill(&btn, false, false),
            [0.0, 0.0, 0.0, 0.5]
        );
        assert_eq!(
            effective_button_text_tint(&btn, false, false),
            [1.0, 1.0, 1.0, 0.5]
        );
        // Hover: RGBA de estado tal cual (0.4, no 0.4 * 0.5).
        assert_eq!(
            effective_button_fill(&btn, true, false),
            [0.1, 0.2, 0.3, 0.4]
        );
        assert_eq!(
            effective_button_text_tint(&btn, true, false),
            [0.9, 0.8, 0.7, 0.6]
        );
        // Pressed gana al hover; sin pressed_text propio cae al hover.
        assert_eq!(
            effective_button_fill(&btn, true, true),
            [0.5, 0.6, 0.7, 0.8]
        );
        assert_eq!(
            effective_button_text_tint(&btn, true, true),
            [0.9, 0.8, 0.7, 0.6]
        );
    }

    #[test]
    fn gizmo_verts_use_state_fill_but_keep_base_border() {
        let btn = test_button();
        let mut verts = Vec::new();
        append_button_gizmo_verts(
            &mut verts,
            std::slice::from_ref(&btn),
            None,
            Some("play"),
            Some("play"),
            false,
            true,
        );
        assert!(
            verts.iter().any(|v| v.color == [0.5, 0.6, 0.7, 0.8]),
            "el fondo pressed debe pintarse"
        );
        assert!(
            verts.iter().any(|v| v.color == [0.25, 0.52, 0.92, 1.0]),
            "el borde sigue siendo el base en pressed"
        );
        assert!(
            !verts.iter().any(|v| v.color == [0.0, 0.0, 0.0, 0.5]),
            "la base no debe aparecer si pressed trae color"
        );

        // Sin foco ni pressed: fondo base con transparencia.
        let mut base = Vec::new();
        append_button_gizmo_verts(&mut base, &[btn], None, None, None, false, true);
        assert!(base.iter().any(|v| v.color == [0.0, 0.0, 0.0, 0.5]));
    }

    #[test]
    fn invisible_button_renders_only_in_edit() {
        let mut btn = test_button();
        btn.visible = false;
        // Contrato de core: play respeta `visible`; edición siempre muestra.
        assert!(!button_should_render(&btn, false));
        assert!(button_should_render(&btn, true));

        let mut play = Vec::new();
        append_button_gizmo_verts(
            &mut play,
            std::slice::from_ref(&btn),
            None,
            None,
            None,
            false,
            true,
        );
        assert!(play.is_empty(), "en play un invisible no pinta nada");

        let mut edit = Vec::new();
        append_button_gizmo_verts(
            &mut edit,
            std::slice::from_ref(&btn),
            None,
            None,
            None,
            true,
            true,
        );
        assert!(!edit.is_empty(), "en edición un invisible sí se muestra");
    }

    #[test]
    fn multi_selection_outline_without_resize_handles() {
        // Con multiselección el botón marcado conserva el contorno amarillo
        // pero sin discos de esquina (resize solo con selección única).
        let btn = test_button();
        let mut single = Vec::new();
        append_button_gizmo_verts(
            &mut single,
            std::slice::from_ref(&btn),
            Some(btn.id),
            None,
            None,
            true,
            true,
        );
        let mut multi = Vec::new();
        append_button_gizmo_verts(
            &mut multi,
            std::slice::from_ref(&btn),
            Some(btn.id),
            None,
            None,
            true,
            false,
        );
        assert!(
            multi.iter().any(|v| v.color == [1.0_f32, 0.85, 0.2, 0.95]),
            "el contorno amarillo se mantiene en multiselección"
        );
        assert!(
            multi.len() < single.len(),
            "sin handles hay menos vértices que con selección única"
        );
    }
}
