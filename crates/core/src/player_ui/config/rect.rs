/// Rectángulo en NDC (centro + tamaño).
#[derive(Clone, Copy, Debug)]
pub struct UiHudRect {
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
}

pub trait HasUiHudRect {
    fn ui_hud_rect(&self) -> UiHudRect;
}

macro_rules! impl_hud_rect {
    ($ty:ty) => {
        impl $crate::player_ui::config::HasUiHudRect for $ty {
            fn ui_hud_rect(&self) -> $crate::player_ui::config::UiHudRect {
                $crate::player_ui::config::UiHudRect {
                    center_x: self.center_x,
                    center_y: self.center_y,
                    width: self.width,
                    height: self.height,
                }
            }
        }
    };
}
pub(super) use impl_hud_rect;

/// `true` si el punto NDC cae dentro del rect (bordes inclusivos).
pub fn point_in_hud_rect(rect: UiHudRect, x: f32, y: f32) -> bool {
    let (x0, y0, x1, y1) = box_corners(rect);
    x >= x0 && x <= x1 && y >= y0 && y <= y1
}

/// Bounding box of a vertex set as an NDC rect (`None` when empty).
pub fn vertices_bbox(vertices: &[[f32; 2]]) -> Option<UiHudRect> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for [x, y] in vertices {
        min_x = min_x.min(*x);
        max_x = max_x.max(*x);
        min_y = min_y.min(*y);
        max_y = max_y.max(*y);
    }
    if vertices.is_empty() {
        return None;
    }
    Some(UiHudRect {
        center_x: (min_x + max_x) * 0.5,
        center_y: (min_y + max_y) * 0.5,
        width: (max_x - min_x).max(0.0),
        height: (max_y - min_y).max(0.0),
    })
}

/// NDC height that preserves the stored physical aspect at this viewport:
/// with `width_px = width_ndc * viewport_w / 2` fixed by the caller, the
/// height in px must be `width_px / source_aspect`, i.e.
/// `height_ndc = width_ndc * viewport_w / (viewport_h * source_aspect)`.
/// (The previous `width_ndc * viewport_h / (viewport_w * source_aspect)`
/// form only restored the height at the reference viewport and distorted
/// the shape at any other aspect.)
pub fn ndc_height_for_width(
    width_ndc: f32,
    source_aspect: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> f32 {
    if source_aspect <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return width_ndc;
    }
    width_ndc * viewport_w / (viewport_h * source_aspect)
}

/// Syncs the authored height so the rect keeps its physical aspect at the
/// given viewport. Shared by HUD element types that store
/// `width/height/source_aspect`.
pub(super) fn sync_height_for_viewport(
    height: &mut f32,
    width: f32,
    source_aspect: f32,
    viewport_w: f32,
    viewport_h: f32,
) {
    *height = ndc_height_for_width(width, source_aspect, viewport_w, viewport_h);
}

/// Builds a [`UiHudRect`] from the common HUD rect fields.
pub(super) fn ui_hud_rect_fields(
    center_x: f32,
    center_y: f32,
    width: f32,
    height: f32,
) -> UiHudRect {
    UiHudRect {
        center_x,
        center_y,
        width,
        height,
    }
}

/// Physical width/height ratio (px) of an NDC rect at the given viewport:
/// `(width_ndc * viewport_w) / (height_ndc * viewport_h)`. Passing the
/// reference size (1920x1080) yields the ratio the rect has at 1080p.
pub fn source_aspect_from_ndc_rect(
    width_ndc: f32,
    height_ndc: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> f32 {
    if height_ndc <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
        return 1.0;
    }
    (width_ndc * viewport_w / (height_ndc * viewport_h)).max(0.01)
}

/// Uniform layout scale from the reference viewport to the given one:
/// `min(vw / 1920, vh / 1080)`. Every authored physical size (rects,
/// vertices, glyph sizes) renders at `reference_px * s` on both axes, so
/// the whole authored canvas fits the viewport (letterboxed about the
/// centre) at any aspect: shapes keep their physical ratio, gaps/pitches
/// keep their proportion, and shrinking either dimension shrinks the
/// whole layout once that dimension is the limiting one. (The previous
/// Y-only aspect factor amplified centres past the edges whenever the
/// embedded viewport aspect differed from 16:9.)
pub fn hud_layout_scale(viewport_w: f32, viewport_h: f32) -> f32 {
    if viewport_w <= 0.0 || viewport_h <= 0.0 {
        return 1.0;
    }
    (viewport_w / HUD_REFERENCE_WIDTH_PX).min(viewport_h / HUD_REFERENCE_HEIGHT_PX)
}

/// Per-axis NDC factors of the uniform layout scale: authored NDC
/// coordinates multiply by `(fx, fy)` to render at this viewport. Both
/// factors are `<= 1`, so anything authored inside the reference canvas
/// stays inside the viewport at any aspect.
pub fn hud_layout_factors(viewport_w: f32, viewport_h: f32) -> (f32, f32) {
    if viewport_w <= 0.0 || viewport_h <= 0.0 {
        return (1.0, 1.0);
    }
    let s = hud_layout_scale(viewport_w, viewport_h);
    (
        HUD_REFERENCE_WIDTH_PX * s / viewport_w,
        HUD_REFERENCE_HEIGHT_PX * s / viewport_h,
    )
}

/// Authored rect rendered at a viewport (uniform layout scale about the
/// screen centre). Pure function of the authored model, so re-rendering
/// at any size never drifts (the model is never mutated).
pub fn effective_hud_rect(authored: UiHudRect, viewport_w: f32, viewport_h: f32) -> UiHudRect {
    let (fx, fy) = hud_layout_factors(viewport_w, viewport_h);
    UiHudRect {
        center_x: authored.center_x * fx,
        center_y: authored.center_y * fy,
        width: authored.width * fx,
        height: authored.height * fy,
    }
}

/// Rendered NDC point back to authored space: the exact inverse of the
/// render-time transform above (divide each axis by its factor).
pub fn rendered_to_authored_ndc(rendered: [f32; 2], viewport_w: f32, viewport_h: f32) -> [f32; 2] {
    let (fx, fy) = hud_layout_factors(viewport_w, viewport_h);
    [rendered[0] / fx, rendered[1] / fy]
}

pub fn default_image_width_ndc(source_aspect: f32) -> f32 {
    let _ = source_aspect;
    0.28_f32
}

pub fn parse_hex_color_rgba(hex: &str, alpha_percent: f32) -> [f32; 4] {
    let v = hex.trim().trim_start_matches('#');
    let (r, g, b) = if v.len() == 3 {
        (
            u8::from_str_radix(&v[0..1], 16).unwrap_or(0),
            u8::from_str_radix(&v[1..2], 16).unwrap_or(0),
            u8::from_str_radix(&v[2..3], 16).unwrap_or(0),
        )
    } else if v.len() >= 6 {
        (
            u8::from_str_radix(&v[0..2], 16).unwrap_or(0),
            u8::from_str_radix(&v[2..4], 16).unwrap_or(0),
            u8::from_str_radix(&v[4..6], 16).unwrap_or(0),
        )
    } else {
        (37, 99, 235)
    };
    let a = (alpha_percent.clamp(0.0, 100.0) / 100.0).clamp(0.0, 1.0);
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

pub fn box_corners(rect: UiHudRect) -> (f32, f32, f32, f32) {
    let hw = rect.width * 0.5;
    let hh = rect.height * 0.5;
    (
        rect.center_x - hw,
        rect.center_y - hh,
        rect.center_x + hw,
        rect.center_y + hh,
    )
}

pub const BOX_STACK_GAP: f32 = 0.11;

/// Esquinas para redimensionar elementos HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerUiResizeHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Redimensiona un rectángulo HUD manteniendo `source_aspect` (escala uniforme desde la esquina opuesta).
pub fn apply_resize_locked_aspect(
    rect: &mut UiHudRect,
    start: UiHudRect,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
    source_aspect: f32,
    viewport_w: f32,
    viewport_h: f32,
    min_width: f32,
) {
    let (sx0, sy0, sx1, sy1) = box_corners(start);
    let min_height = min_width * 0.25;

    let (anchor_x, anchor_y) = match handle {
        PlayerUiResizeHandle::TopLeft => (sx1, sy0),
        PlayerUiResizeHandle::TopRight => (sx0, sy0),
        PlayerUiResizeHandle::BottomLeft => (sx1, sy1),
        PlayerUiResizeHandle::BottomRight => (sx0, sy1),
    };

    let mut free = start;
    apply_resize_free(
        &mut free,
        start,
        handle,
        start_mouse,
        cur_mouse,
        min_width,
        min_height,
    );

    let (fx0, fy0, fx1, fy1) = box_corners(free);
    let mut cand_w = (fx1 - fx0).max(min_width);
    let mut cand_h = (fy1 - fy0).max(min_height);

    if source_aspect > 0.0 && viewport_w > 0.0 && viewport_h > 0.0 {
        let pixel_aspect = viewport_w / viewport_h;
        let w_from_h = cand_h * source_aspect / pixel_aspect;
        let h_from_w = ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h);
        if w_from_h >= cand_w {
            cand_w = w_from_h.max(min_width);
            cand_h =
                ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h).max(min_height);
        } else {
            cand_h = h_from_w.max(min_height);
            cand_w = (cand_h * source_aspect / pixel_aspect).max(min_width);
            cand_h =
                ndc_height_for_width(cand_w, source_aspect, viewport_w, viewport_h).max(min_height);
        }
    }

    let (x0, y0, x1, y1) = match handle {
        PlayerUiResizeHandle::TopLeft => (anchor_x - cand_w, anchor_y, anchor_x, anchor_y + cand_h),
        PlayerUiResizeHandle::TopRight => {
            (anchor_x, anchor_y, anchor_x + cand_w, anchor_y + cand_h)
        }
        PlayerUiResizeHandle::BottomLeft => {
            (anchor_x - cand_w, anchor_y - cand_h, anchor_x, anchor_y)
        }
        PlayerUiResizeHandle::BottomRight => {
            (anchor_x, anchor_y - cand_h, anchor_x + cand_w, anchor_y)
        }
    };

    rect.center_x = (x0 + x1) * 0.5;
    rect.center_y = (y0 + y1) * 0.5;
    rect.width = (x1 - x0).max(min_width);
    rect.height = (y1 - y0).max(min_height);
}

/// Redimensiona un rectángulo HUD sin bloquear proporción (ancho y alto independientes).
pub fn apply_resize_free(
    rect: &mut UiHudRect,
    start: UiHudRect,
    handle: PlayerUiResizeHandle,
    start_mouse: [f32; 2],
    cur_mouse: [f32; 2],
    min_width: f32,
    min_height: f32,
) {
    let (sx0, sy0, sx1, sy1) = box_corners(start);
    let dx = cur_mouse[0] - start_mouse[0];
    let dy = cur_mouse[1] - start_mouse[1];
    let (mut x0, mut y0, mut x1, mut y1) = (sx0, sy0, sx1, sy1);
    match handle {
        PlayerUiResizeHandle::TopLeft => {
            x0 = (sx0 + dx).min(sx1 - min_width);
            y1 = (sy1 + dy).max(sy0 + min_height);
        }
        PlayerUiResizeHandle::TopRight => {
            x1 = (sx1 + dx).max(sx0 + min_width);
            y1 = (sy1 + dy).max(sy0 + min_height);
        }
        PlayerUiResizeHandle::BottomLeft => {
            x0 = (sx0 + dx).min(sx1 - min_width);
            y0 = (sy0 + dy).min(sy1 - min_height);
        }
        PlayerUiResizeHandle::BottomRight => {
            x1 = (sx1 + dx).max(sx0 + min_width);
            y0 = (sy0 + dy).min(sy1 - min_height);
        }
    }
    rect.center_x = (x0 + x1) * 0.5;
    rect.center_y = (y0 + y1) * 0.5;
    rect.width = (x1 - x0).max(min_width);
    rect.height = (y1 - y0).max(min_height);
}

/// Altura de referencia (px) para los campos de botón expresados en píxeles
/// (`round`, `border_weight`, `font_size`, `padding`): la misma constante
/// isotrópica que ya usan los renders HUD (`2 / 1080` NDC por px).
pub const HUD_REFERENCE_HEIGHT_PX: f32 = 1080.0;

/// Ancho de referencia (px) del viewport canónico 1920×1080 para convertir
/// tamaños/posiciones horizontales a NDC por eje (`px·2/1920`, la inversa
/// de `hud_pixel_size` en el eje X). La escala isotrópica `2/1080` solo
/// vale para el eje Y a esta referencia: aplicada también al ancho, un
/// elemento «cuadrado» en px se dibuja 1.78× más ancho que alto.
pub const HUD_REFERENCE_WIDTH_PX: f32 = 1920.0;
