pub(super) struct PreviewData {
    pub(super) rgba: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// `true` when every byte is zero, i.e. every pixel is transparent black
/// `(0,0,0,0)`. Such an enhanced texture renders black/invisible, so it is
/// rejected as failed backend output instead of being offered for Accept.
#[must_use]
pub fn pixels_are_all_transparent_black(rgba: &[u8]) -> bool {
    rgba.iter().all(|&byte| byte == 0)
}

/// Fits enhanced pixels to the exact requested tier size when the backend
/// returned a different size (no-op when they already match).
pub(super) fn fit_to_tier(
    pixels: &[u8],
    width: u32,
    height: u32,
    dst_width: u32,
    dst_height: u32,
) -> Result<Vec<u8>, String> {
    if width == dst_width && height == dst_height {
        return Ok(pixels.to_vec());
    }
    let buffer = image::ImageBuffer::from_raw(width, height, pixels.to_vec())
        .ok_or_else(|| "los píxeles mejorados no coinciden con sus dimensiones".to_string())?;
    let resized = image::DynamicImage::ImageRgba8(buffer).resize_exact(
        dst_width,
        dst_height,
        image::imageops::FilterType::Triangle,
    );
    Ok(resized.to_rgba8().into_raw())
}

pub(super) fn make_preview(rgba: &[u8], width: u32, height: u32) -> PreviewData {
    const MAX_SIDE: u32 = 1024;
    let longest = width.max(height).max(1);
    if longest <= MAX_SIDE {
        return PreviewData {
            rgba: rgba.to_vec(),
            width,
            height,
        };
    }
    let scale = MAX_SIDE as f32 / longest as f32;
    let dw = ((width as f32 * scale) as u32).max(1);
    let dh = ((height as f32 * scale) as u32).max(1);
    // Triangle (bilinear) downscale, not nearest-neighbour: a 4096 -> 1024
    // nearest preview keeps only 1/16 of the pixels, discarding the
    // high-frequency detail the upscale adds and making before/after
    // previews indistinguishable. Triangle averages each output pixel's
    // neighbourhood, so local contrast/detail differences survive. This
    // is preview-only; the enhanced PNGs written to disk are untouched.
    let Some(buffer) = image::ImageBuffer::from_raw(width, height, rgba.to_vec()) else {
        // Malformed buffer (length/dimension mismatch): keep the source
        // pixels instead of panicking like a manual sampler would.
        return PreviewData {
            rgba: rgba.to_vec(),
            width,
            height,
        };
    };
    let resized = image::DynamicImage::ImageRgba8(buffer).resize_exact(
        dw,
        dh,
        image::imageops::FilterType::Triangle,
    );
    PreviewData {
        rgba: resized.to_rgba8().into_raw(),
        width: dw,
        height: dh,
    }
}

/// One crop rect as `(x, y, width, height)`.
pub(super) type CropRect = (u32, u32, u32, u32);

/// Center-crop rects for the review's 100% mode: a square of side
/// `min(src_w, src_h, 512)` (at least 1) centered in the source, and the
/// matching rect in the destination scaled per-axis by the src->dst ratio
/// (rounded), clamped/shifted so it always stays inside the destination
/// with a non-zero size. Returns `((sx, sy, sw, sh), (dx, dy, dw, dh))`.
pub(super) fn crop_rects(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (CropRect, CropRect) {
    const MAX_SIDE: u32 = 512;
    let capped_side = src_w.min(src_h).min(MAX_SIDE);
    let side = capped_side.max(1);
    let sx = src_w.saturating_sub(side) / 2;
    let sy = src_h.saturating_sub(side) / 2;
    if src_w == 0 || src_h == 0 {
        return ((sx, sy, side, side), (0, 0, dst_w.max(1), dst_h.max(1)));
    }
    // Per-axis dst size from the scaled source side (rounded to nearest),
    // clamped into the destination; same scaling for the offset.
    let scaled = |value: u32, src_side: u32, dst_side: u32| -> u32 {
        let rounded = (u64::from(value) * u64::from(dst_side) + u64::from(src_side) / 2)
            / u64::from(src_side);
        u32::try_from(rounded).unwrap_or(u32::MAX)
    };
    let dw = scaled(side, src_w, dst_w).clamp(1, dst_w.max(1));
    let dh = scaled(side, src_h, dst_h).clamp(1, dst_h.max(1));
    let dx = scaled(sx, src_w, dst_w).min(dst_w.saturating_sub(dw));
    let dy = scaled(sy, src_h, dst_h).min(dst_h.saturating_sub(dh));
    ((sx, sy, side, side), (dx, dy, dw, dh))
}

/// Builds the center-crop before/after pair for the review's 100% mode:
/// the source crop at native resolution (no resize) and the destination
/// crop resized to the same square side, so both previews always share
/// dimensions. Malformed buffers (dimension/length mismatch) fall back to
/// the regular full-image preview pair.
pub(super) fn make_crop_pair(
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_rgba: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> (PreviewData, PreviewData) {
    let fallback = || {
        (
            make_preview(src_rgba, src_w, src_h),
            make_preview(dst_rgba, dst_w, dst_h),
        )
    };
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return fallback();
    }
    let (Some(src_buffer), Some(dst_buffer)) = (
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(src_w, src_h, src_rgba.to_vec()),
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(dst_w, dst_h, dst_rgba.to_vec()),
    ) else {
        return fallback();
    };
    let ((sx, sy, side, _), (dx, dy, dw, dh)) = crop_rects(src_w, src_h, dst_w, dst_h);
    let src_crop = image::imageops::crop_imm(&src_buffer, sx, sy, side, side).to_image();
    let before = PreviewData {
        rgba: src_crop.into_raw(),
        width: side,
        height: side,
    };
    let dst_crop = image::imageops::crop_imm(&dst_buffer, dx, dy, dw, dh).to_image();
    let resized = image::DynamicImage::ImageRgba8(dst_crop).resize_exact(
        side,
        side,
        image::imageops::FilterType::Triangle,
    );
    let after = PreviewData {
        rgba: resized.to_rgba8().into_raw(),
        width: side,
        height: side,
    };
    (before, after)
}

pub(super) fn preview_to_color_image(preview: &PreviewData) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [preview.width as usize, preview.height as usize],
        &preview.rgba,
    )
}
