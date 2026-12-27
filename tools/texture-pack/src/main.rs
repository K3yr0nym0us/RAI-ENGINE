//! Maintainer tool: compresses the original ambientCG images into the texture
//! library committed to the repository (`assets/texture-library`).
//!
//! Usage: `rai-texture-pack <originals dir> <library dir>`, normally run by
//! `scripts/fetch-textures.mjs`. Bump `COOK_VERSION` in the engine's
//! `library_cook` when a setting here changes.
//!
//! Colour keeps its resolution as WebP; normal maps stay JPEG without chroma
//! subsampling, because lossy WebP halves the resolution of the X/Y channels.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

const WEBP_QUALITY: f32 = 90.0;
const NORMAL_QUALITY: u8 = 90;
const THUMBNAIL_SIDE: u32 = 128;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Color,
    Normal,
    Roughness,
    Metalness,
    Thumbnail,
}

/// Role and packed name of an original file; `None` for anything else.
fn classify(name: &str) -> Option<(Kind, String)> {
    if let Some(id) = name.strip_suffix(".png") {
        return Some((Kind::Thumbnail, format!("{id}_thumb.webp")));
    }
    let stem = name.strip_suffix(".jpg")?;
    Some(if stem.ends_with("_normal") {
        (Kind::Normal, format!("{stem}.jpg"))
    } else if stem.ends_with("_roughness") {
        (Kind::Roughness, format!("{stem}.webp"))
    } else if stem.ends_with("_metalness") {
        (Kind::Metalness, format!("{stem}.webp"))
    } else {
        (Kind::Color, format!("{stem}.webp"))
    })
}

fn webp(image: &image::RgbImage, lossless: bool) -> Result<Vec<u8>, String> {
    let mut config = webp::WebPConfig::new().map_err(|()| "invalid WebP configuration")?;
    config.lossless = i32::from(lossless);
    config.quality = if lossless { 100.0 } else { WEBP_QUALITY };
    config.method = 6;
    config.use_sharp_yuv = 1;
    webp::Encoder::from_rgb(image.as_raw(), image.width(), image.height())
        .encode_advanced(&config)
        .map(|memory| memory.to_vec())
        .map_err(|error| format!("{error:?}"))
}

fn normal_jpeg(image: &image::RgbImage) -> Result<Vec<u8>, String> {
    let side = |value: u32| u16::try_from(value).map_err(|e| e.to_string());
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, NORMAL_QUALITY);
    encoder.set_sampling_factor(SamplingFactor::F_1_1);
    encoder.set_optimized_huffman_tables(true);
    encoder
        .encode(
            image.as_raw(),
            side(image.width())?,
            side(image.height())?,
            ColorType::Rgb,
        )
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn pack(source: &Path, kind: Kind, target: &Path) -> Result<(), String> {
    let decoded = image::open(source).map_err(|e| e.to_string())?;
    let bytes = match kind {
        Kind::Color | Kind::Roughness => webp(&decoded.into_rgb8(), false)?,
        Kind::Metalness => webp(&decoded.into_rgb8(), true)?,
        Kind::Thumbnail => webp(
            &decoded
                .thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE)
                .into_rgb8(),
            false,
        )?,
        Kind::Normal => normal_jpeg(&decoded.into_rgb8())?,
    };
    std::fs::write(target, bytes).map_err(|e| e.to_string())
}

fn run(originals: &Path, library: &Path) -> Result<usize, String> {
    let jobs: Vec<(PathBuf, Kind, PathBuf)> = std::fs::read_dir(originals)
        .map_err(|e| format!("{}: {e}", originals.display()))?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let (kind, name) = classify(entry.file_name().to_str()?)?;
            Some((entry.path(), kind, library.join(name)))
        })
        .collect();
    if jobs.is_empty() {
        return Err(format!("no images in {}", originals.display()));
    }
    std::fs::create_dir_all(library).map_err(|e| e.to_string())?;
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    while let Some((source, kind, target)) =
                        jobs.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        pack(source, *kind, target)
                            .map_err(|e| format!("{}: {e}", source.display()))?;
                    }
                    Ok::<(), String>(())
                })
            })
            .collect();
        handles.into_iter().try_for_each(|handle| {
            handle
                .join()
                .unwrap_or_else(|_| Err("encoder panicked".into()))
        })
    })?;
    Ok(jobs.len())
}

fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(originals), Some(library)) = (args.next(), args.next()) else {
        eprintln!("usage: rai-texture-pack <originals dir> <library dir>");
        return std::process::ExitCode::from(2);
    };
    match run(&originals, &library) {
        Ok(count) => {
            println!("{count} images packed into {}", library.display());
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_role_of_each_image() {
        let packed = |name: &str| classify(name).map(|(_, packed)| packed);
        assert_eq!(packed("wood_planks.jpg").unwrap(), "wood_planks.webp");
        assert_eq!(
            packed("wood_planks_normal.jpg").unwrap(),
            "wood_planks_normal.jpg"
        );
        assert_eq!(
            packed("brick_roughness.jpg").unwrap(),
            "brick_roughness.webp"
        );
        assert_eq!(packed("brick.png").unwrap(), "brick_thumb.webp");
        assert_eq!(packed("brick.jpg.part"), None);
    }
}
