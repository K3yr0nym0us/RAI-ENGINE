//! Texture downscaling and encoding for GLB export.
//!
//! Base colour (sRGB) is averaged in linear light; normals are averaged as
//! vectors and renormalized per pixel. Opaque base colour becomes JPEG; maps
//! with alpha, normals and linear metallic-roughness/occlusion stay PNG.

use image::codecs::jpeg::JpegEncoder;

/// High enough for 4K assets without PNG-scale files.
const JPEG_QUALITY: u8 = 90;

pub(crate) struct ImageRgba {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(crate) struct GlbImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub extension: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextureRole {
    /// Base colour or emissive: sRGB transfer, JPEG when opaque.
    Srgb,
    /// Tangent-space normal map: linear vectors, always PNG.
    Normal,
    /// Metallic-roughness/occlusion: linear channels, always PNG.
    Linear,
}

pub(crate) fn process_texture(
    image: ImageRgba,
    role: TextureRole,
    max_side: u32,
) -> Result<GlbImage, String> {
    let expected = u64::from(image.width)
        .saturating_mul(u64::from(image.height))
        .saturating_mul(4);
    if image.width == 0 || image.height == 0 || image.rgba.len() as u64 != expected {
        return Err("invalid RGBA buffer".to_string());
    }
    let opaque = role == TextureRole::Srgb && !has_alpha(&image.rgba);
    let resized = fit_image(image, max_side, role);
    if opaque {
        encode_jpeg(resized)
    } else {
        encode_png(resized)
    }
}

/// Block compression (BC7) returns 254 for fully opaque texels, so alpha is
/// only real below this.
const OPAQUE_ALPHA_MIN: u8 = 250;

fn has_alpha(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] < OPAQUE_ALPHA_MIN)
}

fn fit_image(image: ImageRgba, max_side: u32, role: TextureRole) -> ImageRgba {
    if max_side == 0 || (image.width <= max_side && image.height <= max_side) {
        return image;
    }
    let (width, height) = fit_dimensions(image.width, image.height, max_side);
    let rgba = resample(&image, width, height, role);
    ImageRgba {
        width,
        height,
        rgba,
    }
}

pub(crate) fn fit_dimensions(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    if width <= max_side && height <= max_side {
        return (width, height);
    }
    if width >= height {
        let scaled =
            (u64::from(height) * u64::from(max_side) + u64::from(width) / 2) / u64::from(width);
        (max_side, (scaled as u32).max(1))
    } else {
        let scaled =
            (u64::from(width) * u64::from(max_side) + u64::from(height) / 2) / u64::from(height);
        ((scaled as u32).max(1), max_side)
    }
}

/// Exact area (box) resampling, separable in both axes. It is evaluated in the
/// role's working space: linear light for sRGB, vectors for normals, raw linear
/// channels for MR/occlusion.
fn resample(image: &ImageRgba, dw: u32, dh: u32, role: TextureRole) -> Vec<u8> {
    let sw = image.width as usize;
    let sh = image.height as usize;
    let dw = dw as usize;
    let dh = dh as usize;
    let srgb_lut: [f32; 256] = std::array::from_fn(|i| srgb_to_linear(i as f32 / 255.0));
    let to_sample = |px: [u8; 4]| -> [f32; 4] {
        match role {
            TextureRole::Srgb => {
                let alpha = f32::from(px[3]) / 255.0;
                [
                    srgb_lut[px[0] as usize] * alpha,
                    srgb_lut[px[1] as usize] * alpha,
                    srgb_lut[px[2] as usize] * alpha,
                    alpha,
                ]
            }
            TextureRole::Normal => [
                f32::from(px[0]) / 255.0 * 2.0 - 1.0,
                f32::from(px[1]) / 255.0 * 2.0 - 1.0,
                f32::from(px[2]) / 255.0 * 2.0 - 1.0,
                f32::from(px[3]) / 255.0,
            ],
            TextureRole::Linear => [
                f32::from(px[0]) / 255.0,
                f32::from(px[1]) / 255.0,
                f32::from(px[2]) / 255.0,
                f32::from(px[3]) / 255.0,
            ],
        }
    };

    let x_weights = axis_weights(sw, dw);
    let mut horizontal = vec![[0.0f32; 4]; dw * sh];
    for sy in 0..sh {
        for (dx, weights) in x_weights.iter().enumerate() {
            let mut sum = [0.0f32; 4];
            for &(sx, weight) in weights {
                let at = (sy * sw + sx) * 4;
                let sample = to_sample([
                    image.rgba[at],
                    image.rgba[at + 1],
                    image.rgba[at + 2],
                    image.rgba[at + 3],
                ]);
                for channel in 0..4 {
                    sum[channel] += sample[channel] * weight;
                }
            }
            horizontal[sy * dw + dx] = sum;
        }
    }

    let y_weights = axis_weights(sh, dh);
    let mut out = vec![0u8; dw * dh * 4];
    for (dy, weights) in y_weights.iter().enumerate() {
        for dx in 0..dw {
            let mut sum = [0.0f32; 4];
            for &(sy, weight) in weights {
                let sample = horizontal[sy * dw + dx];
                for channel in 0..4 {
                    sum[channel] += sample[channel] * weight;
                }
            }
            let px = from_sample(sum, role);
            let at = (dy * dw + dx) * 4;
            out[at..at + 4].copy_from_slice(&px);
        }
    }
    out
}

fn from_sample(sample: [f32; 4], role: TextureRole) -> [u8; 4] {
    match role {
        TextureRole::Srgb => {
            let alpha = sample[3].clamp(0.0, 1.0);
            let (r, g, b) = if alpha > 1e-6 {
                (sample[0] / alpha, sample[1] / alpha, sample[2] / alpha)
            } else {
                (0.0, 0.0, 0.0)
            };
            [
                linear_to_srgb_u8(r),
                linear_to_srgb_u8(g),
                linear_to_srgb_u8(b),
                unit_to_u8(alpha),
            ]
        }
        TextureRole::Normal => {
            let mut x = sample[0];
            let mut y = sample[1];
            let mut z = sample[2];
            let length = (x * x + y * y + z * z).sqrt();
            if length > 1e-6 {
                x /= length;
                y /= length;
                z /= length;
            } else {
                x = 0.0;
                y = 0.0;
                z = 1.0;
            }
            [
                unit_to_u8(x * 0.5 + 0.5),
                unit_to_u8(y * 0.5 + 0.5),
                unit_to_u8(z * 0.5 + 0.5),
                unit_to_u8(sample[3].clamp(0.0, 1.0)),
            ]
        }
        TextureRole::Linear => [
            unit_to_u8(sample[0]),
            unit_to_u8(sample[1]),
            unit_to_u8(sample[2]),
            unit_to_u8(sample[3]),
        ],
    }
}

/// Normalized source-pixel weights for each destination pixel, covering its
/// full footprint in source space.
fn axis_weights(source: usize, destination: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = source as f64 / destination as f64;
    (0..destination)
        .map(|dst| {
            let start = dst as f64 * scale;
            let end = ((dst + 1) as f64 * scale).min(source as f64);
            let span = end - start;
            if span <= 0.0 {
                let nearest = (start.floor() as usize).min(source.saturating_sub(1));
                return vec![(nearest, 1.0)];
            }
            let first = start.floor() as usize;
            let last = (end.ceil() as usize).min(source);
            let mut weights = Vec::new();
            for index in first..last {
                let overlap = end.min((index + 1) as f64) - start.max(index as f64);
                if overlap > 0.0 {
                    weights.push((index, (overlap / span) as f32));
                }
            }
            if weights.is_empty() {
                weights.push((first.min(source.saturating_sub(1)), 1.0));
            }
            weights
        })
        .collect()
}

fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_u8(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let srgb = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn unit_to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn encode_png(image: ImageRgba) -> Result<GlbImage, String> {
    let buffer = image::RgbaImage::from_raw(image.width, image.height, image.rgba)
        .ok_or_else(|| "invalid RGBA buffer".to_string())?;
    let mut out = Vec::new();
    buffer
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(GlbImage {
        bytes: out,
        mime: "image/png",
        extension: "png",
    })
}

fn encode_jpeg(image: ImageRgba) -> Result<GlbImage, String> {
    let mut rgb = Vec::with_capacity((image.width as usize) * (image.height as usize) * 3);
    for pixel in image.rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&pixel[..3]);
    }
    let rgb = image::RgbImage::from_raw(image.width, image.height, rgb)
        .ok_or_else(|| "invalid RGB buffer".to_string())?;
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|error| error.to_string())?;
    Ok(GlbImage {
        bytes: out,
        mime: "image/jpeg",
        extension: "jpg",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, pixel: [u8; 4]) -> ImageRgba {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&pixel);
        }
        ImageRgba {
            width,
            height,
            rgba,
        }
    }

    fn resized(image: ImageRgba, max_side: u32, role: TextureRole) -> ImageRgba {
        fit_image(image, max_side, role)
    }

    #[test]
    fn opaque_colour_becomes_jpeg_and_alpha_png() {
        let opaque = process_texture(solid(2, 2, [200, 100, 50, 255]), TextureRole::Srgb, 1024)
            .expect("opaque");
        assert_eq!(opaque.mime, "image/jpeg");
        assert_eq!(opaque.extension, "jpg");
        assert_eq!(&opaque.bytes[..3], &[0xFF, 0xD8, 0xFF]);

        let alpha = process_texture(solid(2, 2, [200, 100, 50, 128]), TextureRole::Srgb, 1024)
            .expect("alpha");
        assert_eq!(alpha.mime, "image/png");
        assert_eq!(alpha.extension, "png");
        assert_eq!(&alpha.bytes[..4], b"\x89PNG");
    }

    #[test]
    fn normal_and_linear_maps_stay_png() {
        for role in [TextureRole::Normal, TextureRole::Linear] {
            let image =
                process_texture(solid(2, 2, [128, 128, 255, 255]), role, 1024).expect("encoded");
            assert_eq!(image.mime, "image/png");
            assert_eq!(&image.bytes[..4], b"\x89PNG");
        }
    }

    #[test]
    fn fit_dimensions_keeps_aspect_ratio_and_caps_longest_side() {
        assert_eq!(fit_dimensions(4096, 2048, 1024), (1024, 512));
        assert_eq!(fit_dimensions(2048, 4096, 1024), (512, 1024));
        assert_eq!(fit_dimensions(600, 300, 512), (512, 256));
        assert_eq!(fit_dimensions(512, 512, 512), (512, 512));
        assert_eq!(fit_dimensions(600, 1, 512), (512, 1));
    }

    #[test]
    fn srgb_downscale_averages_in_linear_light() {
        let image = ImageRgba {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 255, 255, 255, 255],
        };
        let result = resized(image, 1, TextureRole::Srgb);
        assert_eq!((result.width, result.height), (1, 1));
        // Linear 0.5 encodes to sRGB ~188, not the gamma-space average 128.
        assert!(result.rgba[0].abs_diff(188) <= 2, "got {}", result.rgba[0]);
        assert_eq!(result.rgba[3], 255);
    }

    #[test]
    fn colour_downscale_premultiplies_alpha() {
        let image = ImageRgba {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 0, 0],
        };
        let result = resized(image, 1, TextureRole::Srgb);
        // Transparent black must not darken the opaque red when unpremultiplied.
        assert!(result.rgba[0] >= 253, "got {}", result.rgba[0]);
        assert!(result.rgba[1] <= 2, "got {}", result.rgba[1]);
        assert!(result.rgba[3].abs_diff(128) <= 1, "got {}", result.rgba[3]);
    }

    #[test]
    fn normal_downscale_renormalizes() {
        // (0.6, +0.8, 0) and (0.6, -0.8, 0) average to (0.6, 0, 0), not unit.
        let first = [
            unit_to_u8(0.6 * 0.5 + 0.5),
            unit_to_u8(0.8 * 0.5 + 0.5),
            128,
            255,
        ];
        let second = [
            unit_to_u8(0.6 * 0.5 + 0.5),
            unit_to_u8(-0.8 * 0.5 + 0.5),
            128,
            255,
        ];
        let image = ImageRgba {
            width: 2,
            height: 1,
            rgba: [first, second].concat(),
        };
        let result = resized(image, 1, TextureRole::Normal);
        assert!(result.rgba[0] >= 250, "x {}", result.rgba[0]);
        assert!(result.rgba[1].abs_diff(128) <= 4, "y {}", result.rgba[1]);
        assert!(result.rgba[2].abs_diff(128) <= 4, "z {}", result.rgba[2]);
    }

    #[test]
    fn linear_mr_downscale_averages_channels_directly() {
        let image = ImageRgba {
            width: 2,
            height: 1,
            rgba: vec![0, 255, 0, 255, 0, 0, 255, 255],
        };
        let result = resized(image, 1, TextureRole::Linear);
        assert_eq!(result.rgba[0], 0);
        assert!(result.rgba[1].abs_diff(128) <= 1, "g {}", result.rgba[1]);
        assert!(result.rgba[2].abs_diff(128) <= 1, "b {}", result.rgba[2]);
        assert_eq!(result.rgba[3], 255);
    }
}
