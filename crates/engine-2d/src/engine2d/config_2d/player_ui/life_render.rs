//! Renderizado NDC de barras de vida HUD: fondo completo, relleno según
//! `current/max`, borde con grosor, selección en edición y texto
//! `actual/max` centrado. Las esquinas son rectas en este camino (el campo
//! `round` solo lo aplica el pase egui 3D; misma asimetría documentada que
//! los colores hover/pressed del botón en 2D).

use crate::engine2d::gizmo::GizmoVertex;
use crate::engine2d::screen_hud_image::ScreenHudAtlas;
use crate::text::hud_button_style;

use super::config::{HasUiHudRect, PlayerUiLifeBar, UiHudRect, box_corners};
use super::font::{build_hud_label_glyph, hud_pixel_size};
use super::ndc_draw::{append_rect_fill, append_rect_outline, push_handle_disc};
use super::text_render::HANDLE_RADIUS;

/// Contrato de visibilidad (core, `PlayerUiLifeBar::visible`): en play manda
/// `visible`; en edición el editor siempre muestra la barra.
fn life_bar_should_render(bar: &PlayerUiLifeBar, edit_active: bool) -> bool {
    edit_active || bar.visible
}

fn effective(color: [f32; 4], transparency: f32) -> [f32; 4] {
    let mut c = color;
    c[3] *= transparency.clamp(0.0, 1.0);
    c
}

/// Rect reducido por un grosor en cada lado (para el borde con peso).
fn inset_rect(rect: UiHudRect, inset: f32) -> UiHudRect {
    UiHudRect {
        center_x: rect.center_x,
        center_y: rect.center_y,
        width: (rect.width - inset * 2.0).max(0.0),
        height: (rect.height - inset * 2.0).max(0.0),
    }
}

pub fn append_life_bar_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    bars: &[PlayerUiLifeBar],
    selected_ids: &[u32],
    edit_active: bool,
    show_handles: bool,
) {
    // Grosor de borde: px de referencia 1080 → NDC isotrópico (como el botón).
    const NDC_PER_PX: f32 = 2.0 / 1080.0;
    for bar in bars {
        if !life_bar_should_render(bar, edit_active) {
            continue;
        }
        let rect = bar.ui_hud_rect();
        let thickness = if bar.border_weight > 0.0 && bar.border_weight.is_finite() {
            (bar.border_weight * NDC_PER_PX)
                .min((rect.width * 0.5).max(0.0))
                .min((rect.height * 0.5).max(0.0))
        } else {
            0.0
        };
        // Borde como rect exterior, y fondo/relleno dentro del grosor.
        if thickness > 0.0 {
            append_rect_fill(verts, rect, bar.border_color);
        }
        let inner = inset_rect(rect, thickness);
        append_rect_fill(
            verts,
            inner,
            effective(bar.background_color, bar.transparency_background),
        );
        let fraction = bar.fraction();
        if fraction > 0.0 {
            let fill_width = inner.width * fraction;
            let fill_rect = UiHudRect {
                center_x: inner.center_x - inner.width * 0.5 + fill_width * 0.5,
                center_y: inner.center_y,
                width: fill_width,
                height: inner.height,
            };
            append_rect_fill(
                verts,
                fill_rect,
                effective(bar.fill_color, bar.transparency_fill),
            );
        }
        if edit_active && selected_ids.contains(&bar.id) {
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

pub fn append_life_bar_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    bars: &[PlayerUiLifeBar],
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
    edit_active: bool,
) -> bool {
    for bar in bars {
        if !life_bar_should_render(bar, edit_active) || !bar.show_text {
            continue;
        }
        let text = bar.display_text();
        if text.trim().is_empty() {
            continue;
        }
        let family = match i18n.ensure_font(&bar.font_path, &bar.font_name) {
            Ok(family) => family,
            Err(error) => {
                log::warn!(
                    "[player-ui] no se pudo cargar fuente para barra de vida {}: {error}",
                    bar.id
                );
                continue;
            }
        };
        let tint = effective(bar.text_color, bar.transparency_text);
        let rect = bar.ui_hud_rect();
        let (width_px, height_px) = hud_pixel_size(rect, viewport_w, viewport_h);
        let font_size_px = bar.font_size * super::config::hud_layout_scale(viewport_w, viewport_h);
        let style = hud_button_style(family, width_px, height_px, tint, None, font_size_px);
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
