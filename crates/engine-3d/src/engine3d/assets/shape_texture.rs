use std::path::{Path, PathBuf};

use rai_engine_core::assets::{BakeInput, SourceExt, TextureCompressionProfile};

pub(super) const TIERS: [u16; 4] = [512, 1024, 2048, 4096];
const MAX_TIER_SIDE: u32 = 4096;

/// Base side of an image baked at the highest tier: never upscaled.
fn base_real_side(width: u32, height: u32) -> u32 {
    width.max(height).max(1).min(MAX_TIER_SIDE)
}

/// Tier copies only exist strictly below the base's real side.
pub(super) fn tiers_strictly_below(base_side: u32) -> Vec<u16> {
    TIERS
        .into_iter()
        .filter(|&tier| u32::from(tier) < base_side)
        .collect()
}

/// Result of importing an external shape texture into a project.
#[derive(Debug, Clone)]
pub struct ImportedShapeTexture {
    /// Project-relative path to the base .raiasset (or the file name under textures/shapes).
    pub relative_path: String,
    /// Absolute path to the base .raiasset written on disk.
    pub base_path: PathBuf,
}

/// Imports an external image as a shape texture asset:
/// bakes the base `<name>.raiasset` at the largest real version and only the
/// standard tiers strictly smaller than it (4K: 2048/1024/512, 2K: 1024/512,
/// 1K: 512).
pub fn import_shape_texture_raiasset(
    source: &Path,
    project_extract_dir: &Path,
) -> Result<ImportedShapeTexture, String> {
    let base_name = sanitize_stem(
        source
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("shape_texture"),
    );
    let img = rai_engine_core::assets::image_decode::decode_image_file(source)
        .ok_or_else(|| "invalid image or out of limits".to_string())?
        .to_rgba8();
    let (width, height) = img.dimensions();
    let dst_dir = project_extract_dir.join("textures").join("shapes");
    bake_shape_texture(source, &img, width, height, &dst_dir, &base_name)
}

/// Bakes a user texture next to its image, inside the folder it owns.
pub fn bake_user_shape_texture(source: &Path) -> Result<PathBuf, String> {
    let folder = source.parent().ok_or("texture without folder")?;
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let base_name = sanitize_stem(stem);
    let baked = folder.join(format!("{base_name}.raiasset"));
    if !baked.is_file() {
        let img = rai_engine_core::assets::image_decode::decode_image_file(source)
            .ok_or_else(|| "invalid image or out of limits".to_string())?
            .to_rgba8();
        let (width, height) = img.dimensions();
        bake_shape_texture(source, &img, width, height, folder, &base_name)?;
    }
    Ok(baked)
}

fn bake_shape_texture(
    source: &Path,
    img: &image::RgbaImage,
    width: u32,
    height: u32,
    dst_dir: &Path,
    base_name: &str,
) -> Result<ImportedShapeTexture, String> {
    let (source_size, source_mtime_secs) = std::fs::metadata(source)
        .map(|meta| {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (meta.len(), mtime)
        })
        .unwrap_or((0, 0));

    std::fs::create_dir_all(dst_dir).map_err(|e| e.to_string())?;

    let (file_name, dst) = unique_raiasset_name(dst_dir, base_name);
    let real_side = base_real_side(width, height);
    let source = BakeSource {
        source_size,
        source_mtime_secs,
        img,
        width,
        height,
    };

    for tier in tiers_strictly_below(real_side) {
        let path = tier_path(&dst, u32::from(tier));
        source.write_tier(&path, tier)?;
    }
    // The base is the largest version and is written last.
    let base_tier = TIERS[TIERS.len() - 1];
    source.write_tier(&dst, base_tier)?;

    Ok(ImportedShapeTexture {
        relative_path: format!("textures/shapes/{file_name}"),
        base_path: dst,
    })
}

struct BakeSource<'a> {
    source_size: u64,
    source_mtime_secs: u64,
    img: &'a image::RgbaImage,
    width: u32,
    height: u32,
}

impl BakeSource<'_> {
    fn write_tier(&self, path: &Path, tier: u16) -> Result<(), String> {
        let (tw, th, pixels) =
            downscale_rgba_to_max_side(self.img.as_raw(), self.width, self.height, u32::from(tier));
        let texture = rai_engine_core::assets::compress_rtex_image(
            &pixels,
            tw,
            th,
            TextureCompressionProfile::Bc7Alpha,
        )?;
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Unknown,
            source_size: self.source_size,
            source_mtime_secs: self.source_mtime_secs,
            source_sha256: None,
            bake_tier: tier,
            textures: vec![texture],
            materials: Vec::new(),
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        rai_engine_core::assets::write_raiasset_atomic(path, &input).map_err(|e| e.to_string())
    }
}

fn sanitize_stem(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        out.push_str("shape_texture");
    }
    out
}

fn unique_raiasset_name(dir: &Path, base_name: &str) -> (String, PathBuf) {
    let mut file_name = format!("{base_name}.raiasset");
    let mut dst = dir.join(&file_name);
    let mut counter = 1u32;
    while dst.exists() {
        file_name = format!("{base_name}_{counter}.raiasset");
        dst = dir.join(&file_name);
        counter += 1;
    }
    (file_name, dst)
}

pub(super) fn tier_path(base: &Path, side: u32) -> PathBuf {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("texture");
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}_t{side}.raiasset"))
}

pub(super) fn downscale_rgba_to_max_side(
    rgba: &[u8],
    width: u32,
    height: u32,
    max_side: u32,
) -> (u32, u32, Vec<u8>) {
    let w = width.max(1);
    let h = height.max(1);
    let max_dim = w.max(h);
    if max_dim <= max_side {
        return (w, h, rgba.to_vec());
    }
    let scale = max_side as f32 / max_dim as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    // Averages the source pixels; nearest sampling aliases photographic detail.
    match image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, rgba) {
        Some(view) => (nw, nh, image::imageops::thumbnail(&view, nw, nh).into_raw()),
        None => (w, h, rgba.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::assets::read_raiasset_texture_side;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rai-shape-texture-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn tier_plan_follows_real_base_side_for_4k_2k_1k_and_3000() {
        assert_eq!(base_real_side(4096, 4096), 4096);
        assert_eq!(tiers_strictly_below(4096), vec![512, 1024, 2048]);

        assert_eq!(base_real_side(2048, 2048), 2048);
        assert_eq!(tiers_strictly_below(2048), vec![512, 1024]);

        assert_eq!(base_real_side(1024, 1024), 1024);
        assert_eq!(tiers_strictly_below(1024), vec![512]);

        assert_eq!(base_real_side(3000, 1800), 3000);
        assert_eq!(tiers_strictly_below(3000), vec![512, 1024, 2048]);

        assert_eq!(base_real_side(512, 512), 512);
        assert!(tiers_strictly_below(512).is_empty());
        assert_eq!(base_real_side(8192, 8192), 4096);
    }

    #[test]
    fn bake_writes_only_tiers_strictly_below_the_real_base_side() {
        let dir = TempDir::new("bake");
        let img = image::RgbaImage::from_pixel(520, 520, image::Rgba([20, 40, 60, 255]));
        let result =
            bake_shape_texture(Path::new("source.png"), &img, 520, 520, &dir.0, "odd").unwrap();
        assert_eq!(result.relative_path, "textures/shapes/odd.raiasset");
        assert_eq!(read_raiasset_texture_side(&result.base_path), Some(520));
        let tier_512 = dir.0.join("odd_t512.raiasset");
        assert_eq!(read_raiasset_texture_side(&tier_512), Some(512));
        for side in [1024u32, 2048, 4096] {
            assert!(
                !dir.0.join(format!("odd_t{side}.raiasset")).exists(),
                "unexpected tier {side}"
            );
        }
    }
}
