//! Built-in CC0 texture library for figures.
//!
//! The manifest (`assets/texture-library.json`) is committed and embedded; the
//! images are fetched on demand (launcher, or `scripts/fetch-textures.mjs` in
//! development), so a material is only available when its file is present. A figure refers to one with
//! `library:<id>` as texture path, which the engine replaces with a copy
//! imported into the project.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

/// Prefix of a texture path that names a library material.
pub const REFERENCE_PREFIX: &str = "library:";

const MANIFEST: &str = include_str!("../../../assets/texture-library.json");
const DIR_NAME: &str = "texture-library";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: String,
    /// English name; the UI translates it.
    pub name: String,
    pub category: String,
    /// ambientCG asset id (CC0-1.0).
    pub asset: String,
    /// Real-world side covered by one repetition of the image.
    pub tile_meters: f32,
    /// ambientCG ZIP holding the files.
    pub url: String,
    /// Remaining keys; see [`Material::files`].
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

/// Downloaded images of a material.
#[derive(Debug, Clone)]
pub struct Sources {
    pub color: PathBuf,
    /// OpenGL convention (+Y up), as glTF.
    pub normal: PathBuf,
    pub roughness: PathBuf,
    pub metalness: Option<PathBuf>,
}

/// One image of a material, pinned by size and hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFile {
    /// File name inside the library folder.
    pub name: String,
    /// Archive holding it.
    pub url: String,
    /// Entry name inside the archive; never used as a path.
    pub entry: String,
    /// Uncompressed size.
    pub size: u64,
    pub sha256: String,
}

impl LibraryFile {
    /// Whether a complete copy is packaged or downloaded.
    pub fn is_present(&self) -> bool {
        search_dirs().any(|dir| {
            std::fs::metadata(dir.join(&self.name))
                .is_ok_and(|meta| meta.is_file() && meta.len() == self.size)
        })
    }
}

/// Per-user download folder; outside the install, so it survives updates.
pub fn download_dir() -> PathBuf {
    crate::platform::user_data_dir().join(DIR_NAME)
}

fn is_slug(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl Material {
    /// Every downloadable image: each manifest object with `entry`, `size` and
    /// `sha256`, read from its own `url` or else the material's. `color` is saved as `<id>.<ext>`, `thumb` as `<id>.<ext>` and
    /// any other key (normal, roughness...) as `<id>_<key>.<ext>`.
    pub fn files(&self) -> Vec<LibraryFile> {
        if !is_slug(&self.id) {
            return Vec::new();
        }
        self.extra
            .iter()
            .filter(|(key, _)| is_slug(key))
            .filter_map(|(key, value)| {
                let entry = value.get("entry")?.as_str()?;
                let (_, extension) = entry.rsplit_once('.')?;
                let extension = extension.to_ascii_lowercase();
                if !is_slug(&extension) {
                    return None;
                }
                let id = &self.id;
                let name = match key.as_str() {
                    "color" | "thumb" => format!("{id}.{extension}"),
                    _ => format!("{id}_{key}.{extension}"),
                };
                Some(LibraryFile {
                    name,
                    url: value
                        .get("url")
                        .and_then(|url| url.as_str())
                        .unwrap_or(&self.url)
                        .to_owned(),
                    entry: entry.to_owned(),
                    size: value.get("size")?.as_u64()?,
                    sha256: value.get("sha256")?.as_str()?.to_owned(),
                })
            })
            .collect()
    }

    /// 4K colour map on this machine, if it was fetched.
    pub fn color_path(&self) -> Option<PathBuf> {
        find_file(&format!("{}.jpg", self.id))
    }

    /// Every map on this machine, if all of them were fetched.
    pub fn sources(&self) -> Option<Sources> {
        let find = |suffix: &str| find_file(&format!("{}{suffix}.jpg", self.id));
        Some(Sources {
            color: find("")?,
            normal: find("_normal")?,
            roughness: find("_roughness")?,
            metalness: match self.extra.contains_key("metalness") {
                true => Some(find("_metalness")?),
                false => None,
            },
        })
    }

    /// Project-relative path of the cooked copy used by figures. The `_pbr`
    /// name keeps older colour-only copies (`lib_<id>.raiasset`) untouched.
    pub fn project_path(&self) -> String {
        format!("textures/shapes/lib_{}_pbr.raiasset", self.id)
    }

    /// Changes whenever a pinned source image does.
    pub fn source_key(&self) -> String {
        self.files()
            .iter()
            .filter(|file| !file.name.ends_with(".png"))
            .filter_map(|file| file.sha256.get(..8))
            .collect()
    }

    /// Small preview for pickers, if it was fetched.
    pub fn thumbnail_path(&self) -> Option<PathBuf> {
        find_file(&format!("{}.png", self.id))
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

/// Where the cooked copies shared by every project are kept.
pub fn cooked_dir() -> PathBuf {
    download_dir().join("cooked")
}

/// A packaged copy next to the executable wins over the user-data download.
fn find_file(name: &str) -> Option<PathBuf> {
    search_dirs()
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn search_dirs() -> impl Iterator<Item = PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join(DIR_NAME))
        .into_iter()
        .chain([download_dir()])
}

/// UV repeat that keeps a material at its real size on a figure of `size`
/// (width, height, depth) metres.
///
/// A figure has one `(u, v)` pair for every face: boxes use the largest face,
/// so floors and walls are never stretched; round shapes wrap the perimeter.
pub fn default_repeat(shape: &str, size: [f32; 3], tile_meters: f32) -> [f32; 2] {
    let [width, height, depth] = size.map(f32::abs);
    let around = std::f32::consts::PI * width.max(depth);
    let (u, v) = match shape {
        "cylinder" | "cone" | "capsule" | "tube" => (around, height),
        "sphere" | "hemisphere" | "torus" => (around, around * 0.5),
        _ => {
            let top = width * depth;
            if top >= width * height && top >= depth * height {
                (width, depth)
            } else if width >= depth {
                (width, height)
            } else {
                (depth, height)
            }
        }
    };
    let tile = tile_meters.max(0.01);
    [u, v].map(|side| ((side / tile) * 100.0).round().max(1.0) / 100.0)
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
        let mut names = std::collections::HashSet::new();
        for material in materials() {
            assert!(material.url.starts_with("https://"));
            let files = material.files();
            assert!(
                files
                    .iter()
                    .any(|f| f.name == format!("{}.jpg", material.id))
            );
            assert!(
                files
                    .iter()
                    .any(|f| f.name == format!("{}.png", material.id))
            );
            assert!(files.iter().any(|f| f.name.ends_with("_normal.jpg")));
            assert!(files.iter().any(|f| f.name.ends_with("_roughness.jpg")));
            for file in files {
                assert!(file.url.starts_with("https://"));
                assert!(file.size > 0 && file.size <= 64 * 1024 * 1024);
                assert_eq!(file.sha256.len(), 64);
                assert!(names.insert(file.name));
            }
        }
    }

    #[test]
    fn extra_maps_are_listed_without_code_changes() {
        let material: Material = serde_json::from_value(serde_json::json!({
            "id": "m", "name": "M", "category": "c", "asset": "A", "tileMeters": 1.0,
            "url": "https://example.invalid/a.zip", "note": "ignored",
            "normal": { "entry": "../../A_Normal.JPG", "size": 3, "sha256": "x" }
        }))
        .unwrap();
        let files = material.files();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "m_normal.jpg");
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
}
