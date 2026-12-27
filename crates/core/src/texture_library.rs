//! Built-in CC0 texture library for figures.
//!
//! The manifest (`assets/texture-library.json`) is committed and embedded; the
//! images are fetched by `scripts/fetch-textures.mjs`, so a material is only
//! available when its file is present. A figure refers to one with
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
}

impl Material {
    /// 4K colour map on this machine, if it was fetched.
    pub fn color_path(&self) -> Option<PathBuf> {
        find_file(&format!("{}.jpg", self.id))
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
            log::error!("[textures] manifiesto de la librería inválido: {err}");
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

/// A packaged copy next to the executable wins over the user-data download.
fn find_file(name: &str) -> Option<PathBuf> {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    bundled
        .into_iter()
        .chain([crate::platform::user_data_dir()])
        .map(|dir| dir.join(DIR_NAME).join(name))
        .find(|path| path.is_file())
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
    fn references_resolve_only_with_the_prefix() {
        assert!(material_for_reference("library:brick").is_some());
        assert!(material_for_reference("brick").is_none());
        assert!(material_for_reference("library:nope").is_none());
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
