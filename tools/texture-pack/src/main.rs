//! Maintainer tool: compresses the original CC0 images into the texture
//! library committed to the repository (`assets/texture-library`).
//!
//! Usage: `rai-texture-pack <originals dir> <library dir> [<id>=<r>,<g>,<b>]...`,
//! normally run by `scripts/fetch-textures.mjs`. A gain darkens the colour map
//! and thumbnail of one material (manifest `colorGain`).
//! Bump `COOK_VERSION` in the engine's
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
/// Role and packed name of an original file; `None` for anything else.
fn classify(name: &str) -> Option<(Kind, String)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        return None;
    }
    // Thumbnails: `<id>_thumb.<ext>` or legacy `<id>.png` with no role suffix.
    if let Some(id) = stem.strip_suffix("_thumb") {
        return Some((Kind::Thumbnail, format!("{id}_thumb.webp")));
    }
    let is_role = ["_normal", "_roughness", "_metalness", "_color", "_diff"]
        .iter()
        .any(|s| stem.ends_with(s));
    if !is_role && matches!(ext.as_str(), "png") {
        return Some((Kind::Thumbnail, format!("{stem}_thumb.webp")));
    }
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

/// `<id>=<r>,<g>,<b>`, each factor in 0..=1.
fn parse_gain(argument: &str) -> Option<(String, [f32; 3])> {
    let (id, factors) = argument.split_once('=')?;
    let mut factors = factors.split(',').map(|factor| factor.parse::<f32>().ok());
    let gain = [factors.next()??, factors.next()??, factors.next()??];
    (factors.next().is_none() && gain.iter().all(|f| (0.0..=1.0).contains(f)))
        .then(|| (id.to_string(), gain))
}

/// Multiplies RGB, weighted by alpha so a transparent backdrop keeps its value.
fn darken(image: &mut image::RgbaImage, gain: [f32; 3]) {
    for pixel in image.pixels_mut() {
        let coverage = f32::from(pixel[3]) / 255.0;
        for (value, factor) in pixel.0.iter_mut().zip(gain) {
            *value = (f32::from(*value) * (1.0 - coverage * (1.0 - factor))).round() as u8;
        }
    }
}

fn pack(source: &Path, kind: Kind, target: &Path, gain: Option<[f32; 3]>) -> Result<(), String> {
    let mut decoded = image::open(source).map_err(|e| e.to_string())?;
    if let Some(gain) = gain.filter(|_| matches!(kind, Kind::Color | Kind::Thumbnail)) {
        let mut rgba = decoded.into_rgba8();
        darken(&mut rgba, gain);
        decoded = rgba.into();
    }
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

fn run(originals: &Path, library: &Path, gains: &[(String, [f32; 3])]) -> Result<usize, String> {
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
                        let gain = gains
                            .iter()
                            .find(|(id, _)| {
                                source.file_stem().is_some_and(|stem| stem == id.as_str())
                            })
                            .map(|(_, gain)| *gain);
                        pack(source, *kind, target, gain)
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
    let mut args = std::env::args_os().skip(1);
    let (originals, library) = (args.next(), args.next());
    let gains: Option<Vec<_>> = args.map(|arg| parse_gain(arg.to_str()?)).collect();
    let (Some(originals), Some(library), Some(gains)) = (originals, library, gains) else {
        eprintln!("usage: rai-texture-pack <originals dir> <library dir> [<id>=<r>,<g>,<b>]...");
        return std::process::ExitCode::from(2);
    };
    let (originals, library) = (PathBuf::from(originals), PathBuf::from(library));
    match run(&originals, &library, &gains) {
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
    fn gain_darkens_colour_but_not_a_transparent_backdrop() {
        let (id, gain) = parse_gain("mud=0.5,0.4,0.2").unwrap();
        assert_eq!(id, "mud");
        assert_eq!(parse_gain("mud=2,1,1"), None);
        assert_eq!(parse_gain("mud=1,1"), None);
        let mut image =
            image::RgbaImage::from_raw(2, 1, vec![100, 100, 100, 255, 255, 255, 255, 0])
                .expect("2x1");
        darken(&mut image, gain);
        assert_eq!(image.into_raw(), [50, 40, 20, 255, 255, 255, 255, 0]);
    }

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
