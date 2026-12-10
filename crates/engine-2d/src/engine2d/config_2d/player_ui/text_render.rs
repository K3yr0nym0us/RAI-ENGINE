//! Renderizado de cuadros de texto HUD (marco gizmo + glifos + cursor).

use crate::engine2d::engine::State;
use crate::engine2d::gizmo::{self, GizmoVertex};
use crate::text::{FontFamily, TextStyle, hud_button_style, hud_style};

use super::config::{HasUiHudRect, PlayerUiTextBox, box_corners};
use super::font::{build_hud_label_glyph, text_caret_line_ndc};
use super::ndc_draw::{push_handle_disc, push_line_segment, push_quad};

pub const HANDLE_RADIUS: f32 = 0.008;

pub fn append_text_box_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    boxes: &[PlayerUiTextBox],
    selected: Option<u32>,
    editing: Option<u32>,
    show_handles: bool,
) {
    for b in boxes {
        let hw = b.width * 0.5;
        let hh = b.height * 0.5;
        let is_selected = selected == Some(b.id);
        let is_editing = editing == Some(b.id);
        let fill = if is_editing {
            [0.22_f32, 0.48, 0.95, 0.48]
        } else if is_selected {
            [0.2_f32, 0.46, 0.9, 0.42]
        } else {
            [0.18_f32, 0.42, 0.88, 0.38]
        };
        let border = if is_editing {
            [1.0_f32, 0.92, 0.35, 0.95]
        } else if is_selected && !show_handles {
            // Multiselección: contorno amarillo sin discos de resize.
            [1.0_f32, 0.85, 0.2, 0.95]
        } else if is_selected {
            [0.98_f32, 0.99, 1.0, 0.95]
        } else {
            [0.92_f32, 0.94, 1.0, 0.88]
        };
        push_quad(
            verts,
            [b.center_x - hw, b.center_y - hh, 0.0],
            [b.center_x + hw, b.center_y - hh, 0.0],
            [b.center_x + hw, b.center_y + hh, 0.0],
            [b.center_x - hw, b.center_y + hh, 0.0],
            fill,
        );
        let (x0, y0, x1, y1) = box_corners(super::config::UiHudRect {
            center_x: b.center_x,
            center_y: b.center_y,
            width: b.width,
            height: b.height,
        });
        push_line_segment(verts, [x0, y0, 0.0], [x1, y0, 0.0], border);
        push_line_segment(verts, [x1, y0, 0.0], [x1, y1, 0.0], border);
        push_line_segment(verts, [x1, y1, 0.0], [x0, y1, 0.0], border);
        push_line_segment(verts, [x0, y1, 0.0], [x0, y0, 0.0], border);

        if is_selected && !is_editing && show_handles {
            let handle_color = [1.0_f32, 0.85, 0.2, 0.95];
            for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
                push_handle_disc(verts, cx, cy, HANDLE_RADIUS, handle_color);
            }
        }
    }
}

/// Estilo de una caja de texto: tinte y tamaño persistidos (px a 1080p
/// reescalados por la escala uniforme del layout, como el botón) dentro
/// del rect existente; la
/// caja no crece con el contenido (su tamaño lo fijan drag/resize). Fallback
/// histórico solo si `font_size` es `0`/no finito en memoria (instancia creada
/// por código sin pasar por el alta): tamaño derivado de la altura del rect
/// vía [`hud_style`] (`0.62·h`); con saves nuevos el campo siempre trae valor.
fn text_box_style(
    b: &PlayerUiTextBox,
    family: FontFamily,
    width_px: u32,
    height_px: u32,
    language: &str,
    vw: f32,
    vh: f32,
) -> TextStyle {
    if b.font_size > 0.0 && b.font_size.is_finite() {
        let font_size_px = b.font_size * super::config::hud_layout_scale(vw, vh);
        hud_button_style(
            family,
            width_px,
            height_px,
            b.text_color,
            Some(language),
            font_size_px,
        )
    } else {
        hud_style(family, width_px, height_px, b.text_color, Some(language))
    }
}

pub fn append_text_glyphs(state: &mut State, boxes: &[PlayerUiTextBox]) -> bool {
    let vw = state.size.width.max(1) as f32;
    let vh = state.size.height.max(1) as f32;
    for b in boxes {
        let Ok(resolved) = state.i18n.resolve(&b.text) else {
            log::warn!("[player-ui] no se pudo resolver texto para cuadro {}", b.id);
            continue;
        };
        let text = resolved.display;
        if text.trim().is_empty() {
            continue;
        }
        let family = match state.i18n.ensure_font(&b.font_path, &b.font_name) {
            Ok(family) => family,
            Err(error) => {
                log::warn!(
                    "[player-ui] no se pudo cargar fuente para cuadro {}: {error}",
                    b.id
                );
                continue;
            }
        };
        let rect = b.ui_hud_rect();
        let (width_px, height_px) = super::font::hud_pixel_size(rect, vw, vh);
        let language = state.i18n.text_shaping_language(&b.text);
        let style = text_box_style(b, family, width_px, height_px, &language, vw, vh);
        let cache_key = super::font::hud_text_cache_key(&text, &style);
        if !build_hud_label_glyph(
            state.i18n.text_system_mut(),
            &text,
            &style,
            &cache_key,
            rect,
            vw,
            vh,
            &mut state.player_ui_text_atlas,
            &mut state.player_ui_text_cache,
            &mut state.player_ui_hud_texture_cache,
            &mut state.player_ui_glyph_instances,
        ) {
            return false;
        }
    }
    true
}

pub fn rebuild_caret_buffer(state: &mut State, edit_id: u32) {
    let Some(b) = state.player_ui_boxes_for_id(edit_id).cloned() else {
        state.player_ui_caret_buffer = gizmo::build_from_vertices(&[]);
        return;
    };
    let Ok(resolved) = state.i18n.resolve(&b.text) else {
        state.player_ui_caret_buffer = gizmo::build_from_vertices(&[]);
        return;
    };
    let Ok(family) = state.i18n.ensure_font(&b.font_path, &b.font_name) else {
        state.player_ui_caret_buffer = gizmo::build_from_vertices(&[]);
        return;
    };
    let vw = state.size.width.max(1) as f32;
    let vh = state.size.height.max(1) as f32;
    let rect = super::config::effective_hud_rect(b.ui_hud_rect(), vw, vh);
    let (width_px, height_px) = super::font::hud_pixel_size(rect, vw, vh);
    let language = state.i18n.text_shaping_language(&b.text);
    // Mismo estilo que los glifos: el caret debe seguir al tamaño persistido.
    let style = text_box_style(&b, family, width_px, height_px, &language, vw, vh);
    let caret = state.player_ui_text_caret;
    let Some(line) = text_caret_line_ndc(
        state.i18n.text_system_mut(),
        &resolved.display,
        caret,
        &style,
        &rect,
        vw,
        vh,
    ) else {
        state.player_ui_caret_buffer = gizmo::build_from_vertices(&[]);
        return;
    };
    let mut verts = Vec::new();
    push_line_segment(
        &mut verts,
        [line.x, line.y0, 0.0],
        [line.x, line.y1, 0.0],
        [1.0, 1.0, 1.0, 0.95],
    );
    state.player_ui_caret_buffer = gizmo::build_from_vertices(&verts);
}
