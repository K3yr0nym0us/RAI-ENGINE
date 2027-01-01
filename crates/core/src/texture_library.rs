//! Built-in CC0 texture library for figures.
//!
//! The manifest (`assets/texture-library.json`) is embedded and the images
//! ship with the engine: next to the executable in a package, in
//! `assets/texture-library` in a checkout (both written by the maintainer tool
//! `scripts/fetch-textures.mjs`). A figure refers to one with `library:<id>` as
//! texture path, which the engine replaces with a copy imported into the
//! project.

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;

mod terrain;
pub use terrain::{TERRAIN_LAYERS, TerrainLayer};

/// Prefix of a texture path that names a library material.
pub const REFERENCE_PREFIX: &str = "library:";

const MANIFEST: &str = include_str!("../../../assets/texture-library.json");
const DIR_NAME: &str = "texture-library";
const CHECKOUT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/texture-library");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: String,
    /// English name; the UI translates it.
    pub name: String,
    pub category: String,
    /// Source asset id (CC0-1.0).
    pub asset: String,
    /// Real-world side covered by one repetition of the image.
    pub tile_meters: f32,
    /// Source page or ZIP archive holding the original files.
    pub url: String,
    /// RGB factors the packer applied to the shipped colour and thumbnail.
    pub color_gain: Option<[f32; 3]>,
    /// Remaining keys: the pinned original images (`download: "direct"` marks
    /// files fetched from their own URLs instead of a ZIP archive).
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

/// Packaged images of a material.
#[derive(Debug, Clone)]
pub struct Sources {
    pub color: PathBuf,
    /// OpenGL convention (+Y up), as glTF.
    pub normal: PathBuf,
    pub roughness: PathBuf,
    pub metalness: Option<PathBuf>,
}

impl Material {
    /// 4K colour map, if the library has it.
    pub fn color_path(&self) -> Option<PathBuf> {
        find_file(&format!("{}.webp", self.id))
    }

    /// Every map, if the library has all of them.
    pub fn sources(&self) -> Option<Sources> {
        let find = |name: &str| find_file(&format!("{}_{name}", self.id));
        Some(Sources {
            color: self.color_path()?,
            normal: find("normal.jpg")?,
            roughness: find("roughness.webp")?,
            metalness: match self.extra.contains_key("metalness") {
                true => Some(find("metalness.webp")?),
                false => None,
            },
        })
    }

    /// Project-relative path of the cooked copy used by figures. The `_pbr`
    /// name keeps it apart from colour-only copies (`lib_<id>.raiasset`).
    pub fn project_path(&self) -> String {
        format!("textures/shapes/lib_{}_pbr.raiasset", self.id)
    }

    /// Project-relative path of the copy the 2D engine draws.
    pub fn image_path_2d(&self) -> String {
        format!("textures/library/{}.png", self.id)
    }

    /// Changes whenever a pinned original image does.
    pub fn source_key(&self) -> String {
        self.extra
            .iter()
            .filter(|(key, _)| key.as_str() != "thumb")
            .filter_map(|(_, file)| file.get("sha256")?.as_str()?.get(..8))
            .collect()
    }

    /// Small preview for pickers, if the library has it.
    pub fn thumbnail_path(&self) -> Option<PathBuf> {
        find_file(&format!("{}_thumb.webp", self.id))
    }
}

#[derive(Deserialize)]
struct Manifest {
    license: String,
    materials: Vec<Material>,
}

fn manifest() -> &'static Manifest {
    static MANIFEST_DATA: OnceLock<Manifest> = OnceLock::new();
    MANIFEST_DATA.get_or_init(|| {
        serde_json::from_str(MANIFEST).unwrap_or_else(|err| {
            log::error!("[textures] manifiesto de la librer├¡a inv├ílido: {err}");
            Manifest {
                license: String::new(),
                materials: Vec::new(),
            }
        })
    })
}

pub fn materials() -> &'static [Material] {
    &manifest().materials
}

pub fn license() -> &'static str {
    &manifest().license
}

/// Material named by `library:<id>`; `None` for any other path.
pub fn material_for_reference(path: &str) -> Option<&'static Material> {
    let id = path.trim().strip_prefix(REFERENCE_PREFIX)?;
    materials().iter().find(|material| material.id == id)
}

/// Material of a project copy (`.../lib_<id>[_pbr].raiasset`).
pub fn material_for_project_path(path: &str) -> Option<&'static Material> {
    let file = path.rsplit(['/', '\\']).next()?;
    let stem = file.strip_prefix("lib_")?.strip_suffix(".raiasset")?;
    let id = stem.strip_suffix("_pbr").unwrap_or(stem);
    materials().iter().find(|material| material.id == id)
}

/// Library reference (`library:<id>`) for a project copy of a library
/// material, or `None` for any other path.
pub fn reference_for_path(path: &str) -> Option<String> {
    material_for_project_path(path).map(|material| format!("{REFERENCE_PREFIX}{}", material.id))
}

/// Where the cooked copies shared by every project are kept.
pub fn cooked_dir() -> PathBuf {
    crate::platform::user_data_dir()
        .join(DIR_NAME)
        .join("cooked")
}

/// The copy next to the executable wins over the checkout's.
fn find_file(name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(DIR_NAME)))
        .into_iter()
        .chain([PathBuf::from(CHECKOUT_DIR)])
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// Real-world metres covered by one `(u, v)` repetition on a figure of
/// `size` (width, height, depth).
///
/// A figure has one `(u, v)` pair for every face: boxes use the largest face,
/// so floors and walls are never stretched; round shapes wrap the perimeter.
pub fn uv_extents(shape: &str, size: [f32; 3]) -> [f32; 2] {
    let [width, height, depth] = size.map(f32::abs);
    let around = std::f32::consts::PI * width.max(depth);
    match shape {
        "cylinder" | "cone" | "capsule" | "tube" => [around, height],
        "sphere" | "hemisphere" | "torus" => [around, around * 0.5],
        _ => {
            let top = width * depth;
            if top >= width * height && top >= depth * height {
                [width, depth]
            } else if width >= depth {
                [width, height]
            } else {
                [depth, height]
            }
        }
    }
}

/// UV repeat that keeps a material at its real size on a figure of `size`
/// (width, height, depth) metres.
pub fn default_repeat(shape: &str, size: [f32; 3], tile_meters: f32) -> [f32; 2] {
    let tile = tile_meters.max(0.01);
    uv_extents(shape, size).map(|side| ((side / tile) * 100.0).round().max(1.0) / 100.0)
}

/// New repeat for a figure resized from `old_size` to `new_size`: keeps the
/// tile's real-world size (the same material density) across the size change.
pub fn resize_repeat(
    shape: &str,
    repeat: [f32; 2],
    old_size: [f32; 3],
    new_size: [f32; 3],
) -> [f32; 2] {
    let before = uv_extents(shape, old_size);
    let after = uv_extents(shape, new_size);
    let axis = |value: f32, old: f32, new: f32| {
        if !value.is_finite() || value <= 0.0 {
            return 0.01;
        }
        let factor = if old.is_finite() && old > 1e-6 && new.is_finite() && new > 0.0 {
            new / old
        } else {
            1.0
        };
        (((value * factor).max(0.01) * 10_000.0).round() / 10_000.0).max(0.01)
    };
    [
        axis(repeat[0], before[0], after[0]),
        axis(repeat[1], before[1], after[1]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_lists_unique_safe_materials() {
        let mut ids: Vec<&str> = materials().iter().map(|m| m.id.as_str()).collect();
        assert!(ids.len() >= 20);
        assert_eq!(license(), "CC0-1.0");
        assert!(ids.iter().all(|id| {
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }));
        assert!(materials().iter().all(|m| m.tile_meters > 0.0));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), materials().len());
    }

    #[test]
    fn manifest_files_are_pinned_and_safe() {
        for material in materials() {
            assert!(material.url.starts_with("https://"));
            for key in ["color", "normal", "roughness"] {
                assert!(material.extra.contains_key(key), "{}: {key}", material.id);
            }
            for (key, file) in &material.extra {
                if key == "download" || !file.is_object() {
                    continue;
                }
                let url = file
                    .get("url")
                    .map_or(Some(material.url.as_str()), |u| u.as_str());
                assert!(url.is_some_and(|url| url.starts_with("https://")), "{key}");
                assert!(file["entry"].is_string());
                let size = file["size"].as_u64().unwrap_or(0);
                assert!(size > 0 && size <= 64 * 1024 * 1024);
                assert_eq!(file["sha256"].as_str().map(str::len), Some(64));
            }
        }
    }

    #[test]
    fn checkout_ships_every_material() {
        let dir = std::path::Path::new(CHECKOUT_DIR);
        assert!(dir.join("LICENSE.txt").is_file());
        for material in materials() {
            assert!(material.sources().is_some(), "{}", material.id);
            if material.extra.contains_key("thumb") {
                assert!(material.thumbnail_path().is_some(), "{}", material.id);
            }
        }
    }

    #[test]
    fn references_resolve_only_with_the_prefix() {
        assert!(material_for_reference("library:brick").is_some());
        assert!(material_for_reference("brick").is_none());
        assert!(material_for_reference("library:nope").is_none());
    }

    #[test]
    fn project_copies_name_their_material() {
        let brick = material_for_reference("library:brick").expect("brick");
        assert_eq!(
            brick.project_path(),
            "textures/shapes/lib_brick_pbr.raiasset"
        );
        for path in [
            brick.project_path().as_str(),
            "C:\\p\\textures\\shapes\\lib_brick.raiasset",
        ] {
            let found = material_for_project_path(path).map(|m| m.id.as_str());
            assert_eq!(found, Some("brick"));
        }
        assert!(material_for_project_path("textures/shapes/brick.raiasset").is_none());
        assert!(materials().iter().all(|m| m.source_key().len() >= 24));
    }

    #[test]
    fn repeat_follows_the_largest_face() {
        // Floor, wall along x, wall along z and a column.
        assert_eq!(default_repeat("cube", [10.0, 0.2, 6.0], 2.0), [5.0, 3.0]);
        assert_eq!(default_repeat("cube", [8.0, 4.0, 0.2], 2.0), [4.0, 2.0]);
        assert_eq!(default_repeat("cube", [0.2, 4.0, 8.0], 2.0), [4.0, 2.0]);
        assert_eq!(
            default_repeat("cylinder", [3.0, 2.0, 3.0], 1.0),
            [9.42, 2.0]
        );
    }

    #[test]
    fn resize_repeat_keeps_the_real_size_of_the_tile() {
        let before = [2.0, 1.0, 2.0];
        let after = [4.0, 1.0, 6.0];
        let old = default_repeat("cube", before, 1.0);
        let resized = resize_repeat("cube", old, before, after);
        assert_eq!(resized, default_repeat("cube", after, 1.0));
        assert_eq!(resize_repeat("cube", resized, after, before), old);

        let wall_before = [4.0, 2.0, 0.2];
        let wall_after = [8.0, 4.0, 0.2];
        let wall_old = default_repeat("cube", wall_before, 1.0);
        assert_eq!(
            resize_repeat("cube", wall_old, wall_before, wall_after),
            default_repeat("cube", wall_after, 1.0)
        );

        let cylinder_old = default_repeat("cylinder", [2.0, 2.0, 2.0], 1.0);
        let cylinder_new =
            resize_repeat("cylinder", cylinder_old, [2.0, 2.0, 2.0], [4.0, 2.0, 4.0]);
        assert!((cylinder_new[0] - 12.57).abs() < 0.02, "{cylinder_new:?}");
        assert_eq!(cylinder_new[1], 2.0);
    }
}
