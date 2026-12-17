//! Limited image decoding for model/asset sources (FBX, glTF, HUD textures).
//!
//! Every decode applies `image::Limits` so malformed or decompression-bomb
//! images fail with `None` instead of allocating unbounded memory or aborting.

use std::io::{BufRead, Cursor, Seek};
use std::path::Path;

use image::{DynamicImage, ImageReader, Limits};

/// Maximum accepted image side (width or height) in pixels.
pub const MAX_IMAGE_SIDE: u32 = 16_384;
/// Maximum accepted allocation during a single decode (512 MiB).
pub const MAX_IMAGE_ALLOC_BYTES: u64 = 512 * 1024 * 1024;

/// Decode limits shared by all asset/model image decoders.
pub fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    limits
}

/// Decode an image from a buffered reader, guessing the format by content.
pub fn decode_image_reader<R: BufRead + Seek>(reader: R) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(reader).with_guessed_format().ok()?;
    reader.limits(decode_limits());
    reader.decode().ok()
}

/// Decode an encoded image from memory with the asset decode limits.
pub fn decode_image_bytes(bytes: &[u8]) -> Option<DynamicImage> {
    decode_image_reader(Cursor::new(bytes))
}

/// Decode an image file from disk with the asset decode limits.
pub fn decode_image_file(path: &Path) -> Option<DynamicImage> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    reader.limits(decode_limits());
    reader.decode().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, ImageFormat, Rgba, RgbaImage};

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    /// PNG signature + valid IHDR chunk (8-bit RGBA) with no pixel data.
    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"IHDR");
        chunk.extend_from_slice(&width.to_be_bytes());
        chunk.extend_from_slice(&height.to_be_bytes());
        chunk.extend_from_slice(&[8, 6, 0, 0, 0]);
        out.extend_from_slice(&13u32.to_be_bytes());
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&crc32(&chunk).to_be_bytes());
        out
    }

    #[test]
    fn decode_limits_reject_oversized_dimensions() {
        let limits = decode_limits();
        assert_eq!(limits.max_image_width, Some(MAX_IMAGE_SIDE));
        assert_eq!(limits.max_image_height, Some(MAX_IMAGE_SIDE));
        assert_eq!(limits.max_alloc, Some(MAX_IMAGE_ALLOC_BYTES));
        assert!(
            limits
                .clone()
                .check_dimensions(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE)
                .is_ok()
        );
        assert!(
            limits
                .clone()
                .check_dimensions(MAX_IMAGE_SIDE + 1, 1)
                .is_err()
        );
        assert!(limits.check_dimensions(1, MAX_IMAGE_SIDE + 1).is_err());
    }

    #[test]
    fn rejects_png_with_oversized_header_and_malformed_bytes() {
        let too_wide = png_header(MAX_IMAGE_SIDE + 1, 1);
        assert!(decode_image_bytes(&too_wide).is_none());
        let too_tall = png_header(1, MAX_IMAGE_SIDE + 1);
        assert!(decode_image_bytes(&too_tall).is_none());
        assert!(decode_image_bytes(b"not an image").is_none());
        // Header within limits but truncated payload must still fail cleanly.
        assert!(decode_image_bytes(&png_header(2, 2)).is_none());
    }

    #[test]
    fn decodes_small_png_bytes_and_file() {
        let source = DynamicImage::ImageRgba8(RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 40])));
        let mut png = Vec::new();
        source
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .expect("encode png");
        let decoded = decode_image_bytes(&png).expect("decode bytes");
        assert_eq!(decoded.dimensions(), (3, 2));
        assert_eq!(decoded.to_rgba8().get_pixel(1, 1).0, [10, 20, 30, 40]);

        let path =
            std::env::temp_dir().join(format!("rai-image-decode-test-{}.png", std::process::id()));
        std::fs::write(&path, &png).expect("write temp png");
        let from_file = decode_image_file(&path).expect("decode file");
        assert_eq!(from_file.dimensions(), (3, 2));
        let _ = std::fs::remove_file(&path);
    }
}
