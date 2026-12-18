//! Render visual de los elementos comunes HUD (forma + texto).
//!
//! Paleta constante del tipo (sin colores de botón en esta rebanada): fondo
//! oscuro, borde azul y texto claro, como el botón por defecto. En 2D no hay
//! interacción en play: se dibuja el estado guardado.

use crate::engine2d::gizmo::GizmoVertex;
use crate::engine2d::screen_hud_image::ScreenHudAtlas;
use crate::text::hud_button_style;

use super::config::{
    HasUiHudRect, PlayerUiRadioGroup, PlayerUiRange, PlayerUiSelect, PlayerUiTextInput, UiHudRect,
    box_corners, quantize_range_value,
};
use super::font::build_hud_label_glyph;
use super::ndc_draw::{
    append_rect_fill, append_rect_outline, push_handle_disc, push_line_segment, push_quad,
};

const COMMON_BG: [f32; 4] = [0.09, 0.10, 0.14, 0.94];
const COMMON_BORDER: [f32; 4] = [0.25, 0.52, 0.92, 1.0];
const COMMON_TEXT: [f32; 4] = [0.96, 0.97, 1.0, 1.0];
const COMMON_TEXT_MUTED: [f32; 4] = [0.55, 0.60, 0.72, 1.0];
const COMMON_TRACK: [f32; 4] = [0.30, 0.34, 0.44, 1.0];
const COMMON_THUMB: [f32; 4] = [0.35, 0.65, 1.0, 1.0];
const SELECTED_OUTLINE: [f32; 4] = [1.0, 0.85, 0.2, 0.95];
/// Padding interno del texto del select (fracción del ancho), el mismo que
/// deja el label del text input (`width * 0.92` centrado → `0.04` por lado).
const SELECT_TEXT_PAD_FRAC: f32 = 0.04;
/// Ancho del área propia del chevron (fracción del ancho de la caja).
const SELECT_CHEVRON_STRIP_FRAC: f32 = 0.13;

fn should_render(visible: bool, edit_active: bool) -> bool {
    edit_active || visible
}

fn append_selected_outline(verts: &mut Vec<GizmoVertex>, rect: UiHudRect, show_handles: bool) {
    append_rect_outline(verts, rect, SELECTED_OUTLINE);
    if show_handles {
        let (x0, y0, x1, y1) = box_corners(rect);
        for (cx, cy) in [(x0, y1), (x1, y1), (x0, y0), (x1, y0)] {
            push_handle_disc(verts, cx, cy, 0.006, SELECTED_OUTLINE);
        }
    }
}

fn append_box(verts: &mut Vec<GizmoVertex>, rect: UiHudRect) {
    append_rect_fill(verts, rect, COMMON_BG);
    append_rect_outline(verts, rect, COMMON_BORDER);
}

/// Fracción del valor dentro de su rango (`0..=1`), para pintar el thumb.
pub fn range_fraction(value: f32, min: f32, max: f32) -> f32 {
    if max <= min {
        return 0.0;
    }
    ((quantize_range_value(value, min, max, 0.0) - min) / (max - min)).clamp(0.0, 1.0)
}

fn append_range_thumb(verts: &mut Vec<GizmoVertex>, range: &PlayerUiRange) {
    let rect = range.ui_hud_rect();
    append_box(verts, rect);
    let frac = range_fraction(range.value, range.min, range.max);
    let inset_x = rect.width * 0.06;
    let track_h = (rect.height * 0.16).max(0.004);
    let (x0, y0, x1, y1) = box_corners(rect);
    push_quad(
        verts,
        [x0 + inset_x, rect.center_y + track_h * 0.5, 0.0],
        [x1 - inset_x, rect.center_y + track_h * 0.5, 0.0],
        [x1 - inset_x, rect.center_y - track_h * 0.5, 0.0],
        [x0 + inset_x, rect.center_y - track_h * 0.5, 0.0],
        COMMON_TRACK,
    );
    let thumb_x = x0 + inset_x + (rect.width - 2.0 * inset_x) * frac;
    let thumb_w = 0.012_f32.min(rect.width * 0.1);
    let thumb_h = rect.height * 0.42;
    push_quad(
        verts,
        [thumb_x - thumb_w * 0.5, rect.center_y + thumb_h, 0.0],
        [thumb_x + thumb_w * 0.5, rect.center_y + thumb_h, 0.0],
        [thumb_x + thumb_w * 0.5, rect.center_y - thumb_h, 0.0],
        [thumb_x - thumb_w * 0.5, rect.center_y - thumb_h, 0.0],
        COMMON_THUMB,
    );
    let _ = (y0, y1);
}

/// Ancho del área del chevron a la derecha de la caja cerrada.
fn select_chevron_strip_width(rect_width: f32) -> f32 {
    rect_width.max(0.0) * SELECT_CHEVRON_STRIP_FRAC
}

/// Rect del texto de la caja cerrada: empieza con el mismo padding interno
/// que un text input y termina antes del separador del chevron.
fn select_closed_label_rect(rect: UiHudRect) -> UiHudRect {
    let (x0, _, x1, _) = box_corners(rect);
    let pad = rect.width.max(0.0) * SELECT_TEXT_PAD_FRAC;
    let text_x0 = x0 + pad;
    let text_w = (x1 - select_chevron_strip_width(rect.width) - pad - text_x0).max(0.01);
    UiHudRect {
        center_x: text_x0 + text_w * 0.5,
        width: text_w,
        ..rect
    }
}

/// Rect del texto de una fila del panel abierto: mismo padding por lado que
/// la caja cerrada, alineado a la izquierda contra el borde del panel.
fn select_option_label_rect(row: UiHudRect) -> UiHudRect {
    UiHudRect {
        width: (row.width * (1.0 - 2.0 * SELECT_TEXT_PAD_FRAC)).max(0.01),
        ..row
    }
}

/// Separador interior + chevron del combo: apunta abajo cerrado y arriba
/// abierto, centrado en su área propia y siempre dentro de la caja.
fn append_select_chevron(verts: &mut Vec<GizmoVertex>, rect: UiHudRect, open: bool) {
    let (_, y0, x1, y1) = box_corners(rect);
    let strip_w = select_chevron_strip_width(rect.width);
    let sep_x = x1 - strip_w;
    push_line_segment(verts, [sep_x, y0, 0.0], [sep_x, y1, 0.0], COMMON_TRACK);
    let cx = sep_x + strip_w * 0.5;
    let cy = rect.center_y;
    let half_w = strip_w * 0.30;
    let half_h = rect.height * 0.20;
    let (base_y, apex_y) = if open {
        (cy - half_h, cy + half_h)
    } else {
        (cy + half_h, cy - half_h)
    };
    push_quad(
        verts,
        [cx - half_w, base_y, 0.0],
        [cx + half_w, base_y, 0.0],
        [cx, apex_y, 0.0],
        [cx - half_w, base_y, 0.0],
        COMMON_TEXT,
    );
}

/// Panel desplegable bajo la caja cerrada: un solo fondo con borde completo,
/// divisores finos entre filas y la opción seleccionada en acento.
fn append_select_open_panel(
    verts: &mut Vec<GizmoVertex>,
    select: &PlayerUiSelect,
    rect: UiHudRect,
) {
    let count = select.options.len();
    if count == 0 {
        return;
    }
    let row_h = rect.height;
    let panel_h = row_h * count as f32;
    let panel = UiHudRect {
        center_x: rect.center_x,
        center_y: rect.center_y - rect.height * 0.5 - panel_h * 0.5,
        width: rect.width,
        height: panel_h,
    };
    append_rect_fill(verts, panel, COMMON_BG);
    if select.selected < count {
        let row = option_row_rect(rect, select.selected + 1, row_h);
        append_rect_fill(verts, row, COMMON_BORDER);
    }
    let (px0, _, px1, _) = box_corners(panel);
    for index in 1..count {
        let y = rect.center_y - rect.height * 0.5 - row_h * index as f32;
        push_line_segment(verts, [px0, y, 0.0], [px1, y, 0.0], COMMON_TRACK);
    }
    append_rect_outline(verts, panel, COMMON_BORDER);
}

/// Rect de una fila de opciones (select abierto / radio).
pub fn option_row_rect(owner: UiHudRect, index: usize, row_height: f32) -> UiHudRect {
    UiHudRect {
        center_x: owner.center_x,
        center_y: owner.center_y - row_height * (index as f32 + 0.5),
        width: owner.width,
        height: row_height,
    }
}

pub fn append_text_input_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    text_inputs: &[PlayerUiTextInput],
    selected_ids: &[u32],
    edit_active: bool,
    show_handles: bool,
) {
    for item in text_inputs {
        if !should_render(item.visible, edit_active) {
            continue;
        }
        let rect = item.ui_hud_rect();
        append_box(verts, rect);
        if edit_active && selected_ids.contains(&item.id) {
            append_selected_outline(verts, rect, show_handles);
        }
    }
}

pub fn append_range_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    ranges: &[PlayerUiRange],
    selected_ids: &[u32],
    edit_active: bool,
    show_handles: bool,
) {
    for range in ranges {
        if !should_render(range.visible, edit_active) {
            continue;
        }
        append_range_thumb(verts, range);
        if edit_active && selected_ids.contains(&range.id) {
            append_selected_outline(verts, range.ui_hud_rect(), show_handles);
        }
    }
}

pub fn append_select_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    selects: &[PlayerUiSelect],
    selected_ids: &[u32],
    edit_active: bool,
    open_select_id: Option<u32>,
    show_handles: bool,
) {
    for select in selects {
        if !should_render(select.visible, edit_active) {
            continue;
        }
        let rect = select.ui_hud_rect();
        let is_open = open_select_id == Some(select.id);
        append_box(verts, rect);
        append_select_chevron(verts, rect, is_open);
        if edit_active && selected_ids.contains(&select.id) {
            append_selected_outline(verts, rect, show_handles);
        }
        if is_open {
            append_select_open_panel(verts, select, rect);
        }
    }
}

pub fn append_radio_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    radios: &[PlayerUiRadioGroup],
    selected_ids: &[u32],
    edit_active: bool,
    show_handles: bool,
) {
    for radio in radios {
        if !should_render(radio.visible, edit_active) {
            continue;
        }
        let rect = radio.ui_hud_rect();
        append_box(verts, rect);
        let rows = radio.options.len().max(1) as f32;
        let row_h = rect.height / rows;
        for index in 0..radio.options.len() {
            let row = UiHudRect {
                center_x: rect.center_x,
                center_y: rect.center_y + rect.height * 0.5 - row_h * (index as f32 + 0.5),
                width: rect.width,
                height: row_h,
            };
            let radius = (row_h * 0.26).clamp(0.004, 0.03);
            let cx = row.center_x - row.width * 0.5 + radius * 1.8;
            push_handle_disc(verts, cx, row.center_y, radius, COMMON_BORDER);
            push_handle_disc(
                verts,
                cx,
                row.center_y,
                radius * 0.62,
                if radio.selected == index {
                    COMMON_THUMB
                } else {
                    COMMON_BG
                },
            );
        }
        if edit_active && selected_ids.contains(&radio.id) {
            append_selected_outline(verts, rect, show_handles);
        }
    }
}

/// Agregado histórico en orden fijo por tipo; el orden por `z_index` de la
/// pantalla lo aplica el caller (`hud.rs`) llamando a las de arriba en el
/// recorrido unificado.
#[allow(clippy::too_many_arguments)]
pub fn append_common_gizmo_verts(
    verts: &mut Vec<GizmoVertex>,
    text_inputs: &[PlayerUiTextInput],
    ranges: &[PlayerUiRange],
    selects: &[PlayerUiSelect],
    radios: &[PlayerUiRadioGroup],
    edit_active: bool,
    selected_text_inputs: &[u32],
    selected_ranges: &[u32],
    selected_selects: &[u32],
    selected_radios: &[u32],
    open_select_id: Option<u32>,
    show_handles: bool,
) {
    append_text_input_gizmo_verts(
        verts,
        text_inputs,
        selected_text_inputs,
        edit_active,
        show_handles,
    );
    append_range_gizmo_verts(verts, ranges, selected_ranges, edit_active, show_handles);
    append_select_gizmo_verts(
        verts,
        selects,
        selected_selects,
        edit_active,
        open_select_id,
        show_handles,
    );
    append_radio_gizmo_verts(verts, radios, selected_radios, edit_active, show_handles);
}

fn font_size_px(font_size: f32, viewport_w: f32, viewport_h: f32) -> f32 {
    font_size * super::config::hud_layout_scale(viewport_w, viewport_h)
}

fn append_label(
    i18n: &mut crate::i18n::I18nRuntime,
    text: &str,
    font_path: &str,
    font_name: &str,
    font_size: f32,
    tint: [f32; 4],
    rect: UiHudRect,
    align: rai_engine_core::text::TextAlign,
    viewport_w: f32,
    viewport_h: f32,
    atlas: &mut ScreenHudAtlas,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    element_id: u32,
) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let family = match i18n.ensure_font(font_path, font_name) {
        Ok(family) => family,
        Err(error) => {
            log::warn!(
                "[player-ui] no se pudo cargar fuente para elemento común {element_id}: {error}"
            );
            return true;
        }
    };
    let (width_px, height_px) = super::font::hud_pixel_size(rect, viewport_w, viewport_h);
    let size_px = font_size_px(font_size, viewport_w, viewport_h);
    let mut style = hud_button_style(family, width_px, height_px, tint, None, size_px);
    style.align = align;
    let cache_key = super::font::hud_text_cache_key(text, &style);
    build_hud_label_glyph(
        i18n.text_system_mut(),
        text,
        &style,
        &cache_key,
        rect,
        viewport_w,
        viewport_h,
        atlas,
        text_cache,
        texture_cache,
        instances,
    )
}

/// Recorta `text` con `…` al ancho medido disponible (búsqueda del prefijo
/// más largo que cabe). Sin medida fiable se devuelve el texto tal cual y el
/// rasterizado lo recorta al rect como hasta ahora.
fn ellipsize_with(
    text: &str,
    max_width: f32,
    mut measure: impl FnMut(&str) -> Option<f32>,
) -> String {
    if text.is_empty() || max_width <= 0.0 {
        return text.to_owned();
    }
    let Some(full) = measure(text) else {
        return text.to_owned();
    };
    if full <= max_width {
        return text.to_owned();
    }
    const ELLIPSIS: &str = "…";
    if measure(ELLIPSIS).is_none_or(|width| width > max_width) {
        return String::new();
    }
    let mut lo = 0_usize;
    let mut hi = text.chars().count();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = text.chars().take(mid).collect::<String>() + ELLIPSIS;
        if measure(&candidate).is_some_and(|width| width <= max_width) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    text.chars().take(lo).collect::<String>() + ELLIPSIS
}

/// Trunca con ellipsis el texto de un select al ancho en píxeles de su rect
/// de etiqueta, midiendo con el mismo sistema/fuente/tamaño del glifo.
fn ellipsize_to_width(
    i18n: &mut crate::i18n::I18nRuntime,
    text: &str,
    font_path: &str,
    font_name: &str,
    font_size: f32,
    viewport_w: f32,
    viewport_h: f32,
    label_rect: UiHudRect,
) -> String {
    if text.is_empty() || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return text.to_owned();
    }
    let Ok(family) = i18n.ensure_font(font_path, font_name) else {
        return text.to_owned();
    };
    let max_width = super::font::hud_pixel_size(label_rect, viewport_w, viewport_h).0 as f32;
    let mut style = rai_engine_core::text::TextStyle::new(
        family,
        font_size_px(font_size, viewport_w, viewport_h),
    );
    style.wrap = rai_engine_core::text::TextWrap::None;
    style.align = rai_engine_core::text::TextAlign::Left;
    ellipsize_with(text, max_width, |candidate| {
        i18n.text_system_mut()
            .caret_x(candidate, candidate.chars().count(), &style)
    })
}

#[allow(clippy::too_many_arguments)]
pub fn append_text_input_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    text_inputs: &[PlayerUiTextInput],
    atlas: &mut ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    edit_active: bool,
) -> bool {
    for item in text_inputs {
        if !should_render(item.visible, edit_active) {
            continue;
        }
        let resolved = i18n.resolve(&item.text).map(|r| r.display);
        let (display, tint) = match resolved {
            Ok(text) if !text.trim().is_empty() => (text, COMMON_TEXT),
            _ => (item.placeholder.clone(), COMMON_TEXT_MUTED),
        };
        // Campo de texto: texto a la izquierda con pequeño padding interno,
        // como un input normal (no centrado como una etiqueta de botón).
        let rect = item.ui_hud_rect();
        let label_rect = UiHudRect {
            width: (rect.width * 0.92).max(0.01),
            ..rect
        };
        if !append_label(
            i18n,
            &display,
            &item.font_path,
            &item.font_name,
            item.font_size,
            tint,
            label_rect,
            rai_engine_core::text::TextAlign::Left,
            viewport_w,
            viewport_h,
            atlas,
            text_cache,
            texture_cache,
            instances,
            item.id,
        ) {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn append_select_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    selects: &[PlayerUiSelect],
    atlas: &mut ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    edit_active: bool,
    open_select_id: Option<u32>,
) -> bool {
    for select in selects {
        if !should_render(select.visible, edit_active) {
            continue;
        }
        let rect = select.ui_hud_rect();
        let is_open = open_select_id == Some(select.id);
        let current = select
            .options
            .get(select.selected)
            .cloned()
            .unwrap_or_default();
        // Caja de campo como un text input: texto a la izquierda con el
        // padding interno del campo, truncado con ellipsis antes del
        // separador del chevron (nunca centrado como etiqueta de botón).
        let label_rect = select_closed_label_rect(rect);
        let current = ellipsize_to_width(
            i18n,
            &current,
            &select.font_path,
            &select.font_name,
            select.font_size,
            viewport_w,
            viewport_h,
            label_rect,
        );
        if !append_label(
            i18n,
            &current,
            &select.font_path,
            &select.font_name,
            select.font_size,
            COMMON_TEXT,
            label_rect,
            rai_engine_core::text::TextAlign::Left,
            viewport_w,
            viewport_h,
            atlas,
            text_cache,
            texture_cache,
            instances,
            select.id,
        ) {
            return false;
        }
        if is_open {
            for (index, option) in select.options.iter().enumerate() {
                let row = option_row_rect(rect, index + 1, rect.height);
                let label_rect = select_option_label_rect(row);
                let option = ellipsize_to_width(
                    i18n,
                    option,
                    &select.font_path,
                    &select.font_name,
                    select.font_size,
                    viewport_w,
                    viewport_h,
                    label_rect,
                );
                if !append_label(
                    i18n,
                    &option,
                    &select.font_path,
                    &select.font_name,
                    select.font_size,
                    COMMON_TEXT,
                    label_rect,
                    rai_engine_core::text::TextAlign::Left,
                    viewport_w,
                    viewport_h,
                    atlas,
                    text_cache,
                    texture_cache,
                    instances,
                    select.id,
                ) {
                    return false;
                }
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn append_radio_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    radios: &[PlayerUiRadioGroup],
    atlas: &mut ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    edit_active: bool,
) -> bool {
    for radio in radios {
        if !should_render(radio.visible, edit_active) {
            continue;
        }
        let rect = radio.ui_hud_rect();
        let rows = radio.options.len().max(1) as f32;
        let row_h = rect.height / rows;
        for (index, option) in radio.options.iter().enumerate() {
            let row = UiHudRect {
                center_x: rect.center_x,
                center_y: rect.center_y + rect.height * 0.5 - row_h * (index as f32 + 0.5),
                width: rect.width,
                height: row_h,
            };
            let label_rect = UiHudRect {
                center_x: row.center_x + row.width * 0.07,
                width: (row.width * 0.80).max(0.01),
                ..row
            };
            if !append_label(
                i18n,
                option,
                &radio.font_path,
                &radio.font_name,
                radio.font_size,
                COMMON_TEXT,
                label_rect,
                rai_engine_core::text::TextAlign::Center,
                viewport_w,
                viewport_h,
                atlas,
                text_cache,
                texture_cache,
                instances,
                radio.id,
            ) {
                return false;
            }
        }
    }
    true
}

/// Agregado histórico en orden fijo por tipo; el orden por `z_index` de la
/// pantalla lo aplica el caller (`hud.rs`) llamando a las de arriba en el
/// recorrido unificado.
#[allow(clippy::too_many_arguments)]
pub fn append_common_hud_glyphs(
    i18n: &mut crate::i18n::I18nRuntime,
    text_inputs: &[PlayerUiTextInput],
    selects: &[PlayerUiSelect],
    radios: &[PlayerUiRadioGroup],
    atlas: &mut ScreenHudAtlas,
    instances: &mut Vec<crate::engine2d::mesh::InstanceData>,
    viewport_w: f32,
    viewport_h: f32,
    text_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    texture_cache: &mut std::collections::HashMap<
        String,
        crate::engine2d::screen_hud_image::ScreenHudPackedImage,
    >,
    edit_active: bool,
    open_select_id: Option<u32>,
) -> bool {
    if !append_text_input_hud_glyphs(
        i18n,
        text_inputs,
        atlas,
        instances,
        viewport_w,
        viewport_h,
        text_cache,
        texture_cache,
        edit_active,
    ) {
        return false;
    }
    if !append_select_hud_glyphs(
        i18n,
        selects,
        atlas,
        instances,
        viewport_w,
        viewport_h,
        text_cache,
        texture_cache,
        edit_active,
        open_select_id,
    ) {
        return false;
    }
    append_radio_hud_glyphs(
        i18n,
        radios,
        atlas,
        instances,
        viewport_w,
        viewport_h,
        text_cache,
        texture_cache,
        edit_active,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_select(options: &[&str], selected: usize) -> PlayerUiSelect {
        PlayerUiSelect {
            id: 1,
            key: "sel".to_owned(),
            visible: true,
            options: options.iter().map(|o| (*o).to_owned()).collect(),
            selected,
            font_path: String::new(),
            font_name: String::new(),
            font_size: 16.0,
            padding_x: 8.0,
            padding_y: 4.0,
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.1,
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

    fn render_select(select: &PlayerUiSelect, open: bool) -> Vec<GizmoVertex> {
        let mut verts = Vec::new();
        append_common_gizmo_verts(
            &mut verts,
            &[],
            &[],
            std::slice::from_ref(select),
            &[],
            false,
            &[],
            &[],
            &[],
            &[],
            if open { Some(select.id) } else { None },
            true,
        );
        verts
    }

    #[test]
    fn closed_label_matches_text_input_padding_and_avoids_chevron_strip() {
        let rect = UiHudRect {
            center_x: 0.0,
            center_y: 0.0,
            width: 0.4,
            height: 0.1,
        };
        let label = select_closed_label_rect(rect);
        let (x0, _, x1, _) = box_corners(rect);
        let (lx0, _, lx1, _) = box_corners(label);
        // Mismo padding izquierdo que un text input (4 % del ancho).
        assert!((lx0 - (x0 + 0.016)).abs() < 1e-6, "lx0={lx0}");
        // Termina antes del separador del chevron, con el mismo padding.
        let sep_x = x1 - select_chevron_strip_width(rect.width);
        assert!(
            (lx1 - (sep_x - 0.016)).abs() < 1e-6,
            "lx1={lx1} sep={sep_x}"
        );
        let option = select_option_label_rect(rect);
        let (ox0, _, ox1, _) = box_corners(option);
        assert!((ox0 - lx0).abs() < 1e-6 && (ox1 - (x1 - 0.016)).abs() < 1e-6);
    }

    #[test]
    fn chevron_points_down_closed_up_open_inside_the_strip() {
        let select = test_select(&["a"], 0);
        // Caja (30) + separador (6) preceden al triángulo: su ápice es el
        // tercer vértice del quad degenerado.
        let closed = render_select(&select, false);
        assert_eq!(closed.len(), 42, "caja 30 + separador 6 + triángulo 6");
        assert!(
            (closed[38].position[1] + 0.02).abs() < 1e-6,
            "cerrado: ápice abajo"
        );
        let open = render_select(&select, true);
        // Panel de 1 opción: fondo 6 + seleccionada 6 + borde 24 (sin divisores).
        assert_eq!(open.len(), 42 + 36);
        assert!(
            (open[38].position[1] - 0.02).abs() < 1e-6,
            "abierto: ápice arriba"
        );
        let (x0, y0, x1, y1) = box_corners(select.ui_hud_rect());
        let sep_x = x1 - select_chevron_strip_width(select.width);
        for vert in [&closed[36], &closed[37], &closed[38], &open[38]] {
            assert!(vert.position[0] >= sep_x - 1e-6 && vert.position[0] <= x1 + 1e-6);
            assert!(vert.position[1] >= y0 - 1e-6 && vert.position[1] <= y1 + 1e-6);
        }
        let _ = x0;
    }

    #[test]
    fn open_panel_is_one_box_with_dividers_not_per_row_boxes() {
        let select = test_select(&["a", "b", "c"], 1);
        let verts = render_select(&select, true);
        // Caja cerrada 42 + panel: fondo 6 + fila seleccionada 6 +
        // 2 divisores × 6 + borde completo 24 = 90 (antes: 30 por fila).
        assert_eq!(verts.len(), 42 + 48);
        assert_eq!(verts.len(), 90);
    }

    #[test]
    fn ellipsize_keeps_fitting_text_and_truncates_with_ellipsis() {
        let measure = |s: &str| Some(s.chars().count() as f32 * 10.0);
        assert_eq!(ellipsize_with("abc", 30.0, measure), "abc");
        assert_eq!(ellipsize_with("abcdef", 35.0, measure), "ab…");
        assert_eq!(ellipsize_with("abcdef", 5.0, measure), "");
        assert_eq!(ellipsize_with("abc", 30.0, |_| None), "abc");
    }
}
