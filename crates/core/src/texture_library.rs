//! Built-in CC0 texture library for figures.
//!
//! The images ship with the engine: next to the executable in a package, in
//! `assets/texture-library` in a checkout. Each subfolder is a category and
//! every material is discovered from its files: `<Name>-<tileMeters>` plus the
//! optional `_normal`, `_roughness`, `_metalness` and `_thumb` sidecars. A
//! figure refers to one with `library:<id>` as texture path, which the engine
//! replaces with a copy imported into the project.

use std::path::PathBuf;

mod discovery;
mod terrain;
pub use terrain::{TERRAIN_LAYERS, TerrainLayer};

/// Prefix of a texture path that names a library material.
pub const REFERENCE_PREFIX: &str = "library:";

const DIR_NAME: &str = "texture-library";
const CHECKOUT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/texture-library");
/// Image extensions accepted for library materials, in lookup preference order.
const IMAGE_EXTENSIONS: [&str; 4] = ["webp", "png", "jpg", "jpeg"];

#[derive(Debug, Clone)]
pub struct Material {
    pub id: String,
    /// English name; the UI translates it.
    pub name: String,
    pub category: String,
    /// Real-world side covered by one repetition of the image.
    pub tile_meters: f32,
    /// Files resolved at scan time.
    files: discovery::DiscoveredFiles,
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
        self.files.color.is_file().then(|| self.files.color.clone())
    }

    /// Optional sidecar map (`normal`, `roughness`, `metalness`, `thumb`).
    fn sidecar_path(&self, suffix: &str) -> Option<PathBuf> {
        let path = match suffix {
            "normal" => &self.files.normal,
            "roughness" => &self.files.roughness,
            "metalness" => &self.files.metalness,
            "thumb" => &self.files.thumb,
            _ => return None,
        };
        path.as_ref().filter(|path| path.is_file()).cloned()
    }

    /// Normal map, if the material has one.
    pub fn normal_path(&self) -> Option<PathBuf> {
        self.sidecar_path("normal")
    }

    /// Roughness map, if the material has one.
    pub fn roughness_path(&self) -> Option<PathBuf> {
        self.sidecar_path("roughness")
    }

    /// Metalness map, if the material has one.
    pub fn metalness_path(&self) -> Option<PathBuf> {
        self.sidecar_path("metalness")
    }

    /// Every map, if the library has all of them.
    pub fn sources(&self) -> Option<Sources> {
        Some(Sources {
            color: self.color_path()?,
            normal: self.normal_path()?,
            roughness: self.roughness_path()?,
            metalness: self.metalness_path(),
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
        self.files.source_key.clone()
    }

    /// Small preview for pickers, if the library has it.
    pub fn thumbnail_path(&self) -> Option<PathBuf> {
        self.sidecar_path("thumb")
    }
}

pub fn materials() -> &'static [Material] {
    discovery::materials()
}

/// Re-checks the library folders now and rebuilds the catalog if they changed.
/// Returns whether any discovered material was added, removed or replaced.
pub fn refresh() -> bool {
    discovery::refresh()
}

/// Increases whenever the discovered materials change.
pub fn revision() -> u64 {
    discovery::revision()
}

pub fn license() -> &'static str {
    "CC0-1.0"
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

    /// `(id, name, category, tileMetres)` of the packaged library.
    const EXPECTED: [(&str, &str, &str, f32); 46] = [
        ("oak_wood", "Oak wood", "wood", 0.8),
        ("wood_planks", "Wood planks", "wood", 2.0),
        ("rock", "Rock", "stone", 2.0),
        ("brick", "Brick", "masonry", 1.05),
        ("concrete", "Concrete", "masonry", 2.0),
        ("plaster", "Plaster", "masonry", 2.0),
        ("floor_tiles", "Floor tiles", "masonry", 2.0),
        ("marble", "Marble", "stone", 1.5),
        ("roof_tiles", "Roof tiles", "masonry", 3.2),
        ("metal", "Metal", "metal", 1.0),
        ("rusty_metal", "Rusty metal", "metal", 1.0),
        ("dirt", "Dirt", "ground", 2.5),
        ("clay", "Clay", "ground", 2.0),
        ("mud", "Mud", "ground", 1.3),
        ("forest_floor", "Forest floor", "ground", 2.3),
        ("sand", "Sand", "ground", 2.0),
        ("grass", "Grass", "ground", 1.4),
        ("gravel", "Gravel", "ground", 1.6),
        ("asphalt", "Asphalt", "ground", 2.5),
        ("snow", "Snow", "ground", 2.0),
        ("bark", "Bark", "organic", 1.0),
        ("fabric", "Fabric", "organic", 0.4),
        ("leather", "Leather", "organic", 0.45),
        ("brown_soil", "Brown soil", "ground", 2.0),
        ("cliff_rock", "Cliff rock", "stone", 2.0),
        ("dark_rock", "Dark rock", "stone", 2.0),
        ("desert_rock", "Desert rock", "stone", 2.0),
        ("rough_wood", "Rough wood", "wood", 1.2),
        ("wood_siding", "Wood siding", "wood", 2.0),
        ("beige_brick", "Beige brick", "masonry", 1.05),
        ("cobblestone", "Cobblestone", "stone", 2.0),
        ("stone_paving", "Stone paving", "stone", 2.0),
        ("mossy_paving", "Mossy paving", "stone", 2.0),
        ("dark_tiles", "Dark tiles", "masonry", 2.0),
        ("diamond_plate", "Diamond plate", "metal", 1.0),
        ("painted_metal", "Painted metal", "metal", 1.0),
        ("metal_plates", "Metal plates", "metal", 2.0),
        ("clay_roof_tiles", "Clay roof tiles", "masonry", 3.2),
        ("wet_asphalt", "Wet asphalt", "ground", 2.5),
        ("corrugated_iron", "Corrugated iron", "metal", 2.0),
        ("vintage_glass", "Vintage glass", "masonry", 1.5),
        ("broken_glass", "Broken glass", "masonry", 1.0),
        ("water_waves", "Water waves", "ground", 2.0),
        ("rain_ripples", "Rain ripples", "ground", 2.0),
        ("brick_wall", "Brick Wall", "masonry", 2.0),
        ("football", "Football", "organic", 1.0),
    ];

    #[test]
    fn discovers_every_packaged_material_with_expected_metadata() {
        let materials = materials();
        assert_eq!(license(), "CC0-1.0");
        let mut ids: Vec<&str> = materials.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids.len(), EXPECTED.len());
        assert!(ids.iter().all(|id| {
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }));
        assert!(materials.iter().all(|m| m.tile_meters > 0.0));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), materials.len());

        for (id, name, category, tile_meters) in EXPECTED {
            let material = materials
                .iter()
                .find(|material| material.id == id)
                .unwrap_or_else(|| panic!("missing material {id}"));
            assert_eq!(material.name, name, "{id}");
            assert_eq!(material.category, category, "{id}");
            assert!(
                (material.tile_meters - tile_meters).abs() < 0.0001,
                "{id}: {}",
                material.tile_meters
            );
        }
    }

    #[test]
    fn checkout_ships_every_material() {
        let dir = std::path::Path::new(CHECKOUT_DIR);
        assert!(dir.join("LICENSE.txt").is_file());
        for material in materials() {
            let color = material
                .color_path()
                .unwrap_or_else(|| panic!("{}: missing color", material.id));
            assert!(color.is_file(), "{}", material.id);
            if let Some(sources) = material.sources() {
                assert!(sources.color.is_file(), "{}", material.id);
                assert!(sources.normal.is_file(), "{}", material.id);
                assert!(sources.roughness.is_file(), "{}", material.id);
                if let Some(metalness) = sources.metalness {
                    assert!(metalness.is_file(), "{}", material.id);
                }
            }
            if let Some(thumb) = material.thumbnail_path() {
                assert!(thumb.is_file(), "{}", material.id);
            }
        }
    }

    #[test]
    fn resolved_paths_use_the_category_folder() {
        for material in materials() {
            let color = material.color_path().expect(&material.id);
            let folder = color
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str());
            assert_eq!(folder, Some(material.category.as_str()), "{}", material.id);
            let extension = color
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default();
            assert!(
                IMAGE_EXTENSIONS.contains(&extension),
                "{}: {extension}",
                material.id
            );
            if let Some(thumb) = material.thumbnail_path() {
                let folder = thumb
                    .parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str());
                assert_eq!(folder, Some(material.category.as_str()), "{}", material.id);
                let stem = thumb
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or_default();
                assert!(stem.ends_with("_thumb"), "{}: {stem}", material.id);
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
        assert!(materials().iter().all(|m| !m.source_key().is_empty()));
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
