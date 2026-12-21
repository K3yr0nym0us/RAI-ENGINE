//! Pure HUD text-layout helpers shared by engine 2D/3D font rasterization.

use crate::player_ui::config::UiHudRect;
use crate::text::{TextStyle, TextSystem};

/// Segmento vertical del cursor en NDC (z = 0).
pub struct TextCaretLineNdc {
    pub x: f32,
    pub y0: f32,
    pub y1: f32,
}

pub fn hud_pixel_size(box_rect: UiHudRect, viewport_w: f32, viewport_h: f32) -> (u32, u32) {
    (
        (box_rect.width * 0.5 * viewport_w).round().max(8.0) as u32,
        (box_rect.height * 0.5 * viewport_h).round().max(8.0) as u32,
    )
}

/// Posici�n horizontal del cursor derivada del mismo layout que el rasterizado.
pub fn text_caret_line_ndc(
    text_system: &mut TextSystem,
    text: &str,
    caret_char: usize,
    style: &TextStyle,
    box_rect: &UiHudRect,
    viewport_w: f32,
    viewport_h: f32,
) -> Option<TextCaretLineNdc> {
    if viewport_w <= 0.0 || viewport_h <= 0.0 {
        return None;
    }

    let (width_px, _) = hud_pixel_size(*box_rect, viewport_w, viewport_h);
    let caret_x_px = text_system
        .caret_x(text, caret_char, style)
        .unwrap_or(width_px as f32 * 0.5);

    let hw = box_rect.width * 0.5;
    let hh = box_rect.height * 0.5;
    let x0_ndc = box_rect.center_x - hw;
    let x0_px = (x0_ndc + 1.0) * 0.5 * viewport_w;
    let caret_px = x0_px + caret_x_px;
    let caret_ndc_x = (caret_px / viewport_w) * 2.0 - 1.0;

    let pad_y = box_rect.height * 0.1;
    Some(TextCaretLineNdc {
        x: caret_ndc_x,
        y0: box_rect.center_y - hh + pad_y,
        y1: box_rect.center_y + hh - pad_y,
    })
}

/// Clave de cach� para un glifo de texto HUD.
pub fn hud_text_cache_key(text: &str, style: &TextStyle) -> String {
    format!("{text:?}|{style:?}")
}
