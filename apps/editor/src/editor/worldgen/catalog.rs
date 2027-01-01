//! Environment models used by worldgen and how each biome uses them.

use super::panel::{ScatterRules, biome_scatter_rules_at_size, scatter_count_at_size};
use crate::editor::assets::{AssetEntry, AssetLists};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
pub use rai_engine_core::ground_blend::model_ground_blend;

#[derive(Debug, Clone, Copy)]
pub struct WorldgenEnvModel {
    pub id: &'static str,
    pub name: &'static str,
    /// Ruta relativa dentro de `assets/models-library/`.
    pub relative_path: &'static str,
}

/// Poly Haven (CC0) models live in `environment/<id>/<id>.gltf`, at real-world scale.
macro_rules! polyhaven {
    ($id:literal, $name:literal) => {
        WorldgenEnvModel {
            id: $id,
            name: $name,
            relative_path: concat!("environment/", $id, "/", $id, ".gltf"),
        }
    };
}

pub const WORLDGEN_ENV_MODELS: &[WorldgenEnvModel] = &[
    polyhaven!("grass_medium_01", "Meadow Grass"),
    polyhaven!("grass_medium_02", "Dry Grass"),
    polyhaven!("dandelion_01", "Dandelions"),
    polyhaven!("fern_02", "Fern"),
    polyhaven!("shrub_sorrel_01", "Sorrel"),
    polyhaven!("shrub_02", "Leafy Shrub"),
    polyhaven!("shrub_03", "Low Shrub"),
    polyhaven!("jacaranda_tree", "Jacaranda Tree"),
    polyhaven!("tree_small_02", "Small Tree"),
    polyhaven!("fir_tree_01", "Fir Tree"),
    polyhaven!("pine_tree_01", "Pine Tree"),
    polyhaven!("pine_sapling_small", "Pine Sapling"),
    polyhaven!("tree_stump_01", "Tree Stump"),
    polyhaven!("tree_stump_02", "Old Tree Stump"),
    polyhaven!("dead_tree_trunk", "Fallen Trunk"),
    polyhaven!("dead_tree_trunk_02", "Fallen Log"),
    polyhaven!("dry_branches_medium_01", "Dry Branches"),
    polyhaven!("pine_roots", "Pine Roots"),
    polyhaven!("rock_moss_set_01", "Mossy Rock"),
    polyhaven!("boulder_01", "Boulder"),
    polyhaven!("cheiridopsis_succulent", "Succulent"),
    polyhaven!("dead_quiver_trunk", "Dead Quiver Trunk"),
    polyhaven!("sand_rocks_small_01", "Sand Rocks"),
    WorldgenEnvModel {
        id: "grass_vegitation_mix",
        name: "Grass Vegetation Mix",
        relative_path: "environment/grass_vegitation_mix/scene.gltf",
    },
];

pub fn worldgen_env_model(id: &str) -> Option<&'static WorldgenEnvModel> {
    WORLDGEN_ENV_MODELS.iter().find(|model| model.id == id)
}

fn normalized_model_path(path: &str) -> String {
    path.trim().replace('\\', "/").to_ascii_lowercase()
}

pub(super) fn engine_model_matches(entry: &AssetEntry, model_id: &str) -> bool {
    let model_id = model_id.trim();
    if model_id.is_empty() {
        return false;
    }
    entry.model_id.as_deref() == Some(model_id)
        || entry.id.as_deref() == Some(model_id)
        || normalized_model_path(&entry.path) == normalized_model_path(model_id)
        || entry
            .asset
            .as_deref()
            .is_some_and(|asset| normalized_model_path(asset) == normalized_model_path(model_id))
}

pub(super) fn engine_model_for_id<'a>(
    models: &'a [AssetEntry],
    model_id: &str,
) -> Option<&'a AssetEntry> {
    models
        .iter()
        .find(|entry| engine_model_matches(entry, model_id))
}

fn default_model_matches_path(model: &WorldgenEnvModel, path: &str) -> bool {
    let path = normalized_model_path(path);
    if path.is_empty() {
        return false;
    }
    let source = normalized_model_path(model.relative_path);
    let raiasset = match source.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.raiasset"),
        None => format!("{source}.raiasset"),
    };
    path.ends_with(&source) || path.ends_with(&raiasset)
}

/// `true` for a discovered engine entry that is one of the catalog defaults
/// (it is already offered by its stable default id).
fn is_default_model_source(entry: &AssetEntry) -> bool {
    WORLDGEN_ENV_MODELS
        .iter()
        .any(|model| default_model_matches_path(model, &entry.path))
}

/// Engine asset entry of a catalog default, if the engine registered it
/// (source path or `.raiasset` left after installed cleanup).
pub(super) fn default_model_engine_entry<'a>(
    models: &'a [AssetEntry],
    model: &WorldgenEnvModel,
) -> Option<&'a AssetEntry> {
    models
        .iter()
        .find(|entry| default_model_matches_path(model, &entry.path))
}

/// Models offered in a biome: its catalog defaults followed by every selectable
/// engine model, including user models added under `models-library`.
pub fn worldgen_model_ids_for_biome(biome_index: usize, assets: &AssetLists) -> Vec<String> {
    let mut ids: Vec<String> = worldgen_env_models_for_biome(biome_index)
        .iter()
        .map(|id| (*id).to_string())
        .collect();
    for entry in &assets.models {
        if !entry.is_selectable() || entry.path.trim().is_empty() {
            continue;
        }
        let resource_id = entry.resource_id().trim();
        let model_id = if resource_id.is_empty() {
            entry.path.trim()
        } else {
            resource_id
        };
        if model_id.is_empty()
            || assets.is_model_pack(model_id)
            || assets.is_pack_part(model_id)
            || assets.is_model_pack(entry.model_id.as_deref().unwrap_or_default())
            || is_default_model_source(entry)
            || ids.iter().any(|existing| existing == model_id)
        {
            continue;
        }
        ids.push(model_id.to_string());
    }
    ids
}

/// Visible name of a scatter model: catalog defaults are translated as before;
/// engine models use the name reported by the engine and unknown ids stay raw.
pub fn worldgen_model_display_name(
    locale: Locale,
    model_id: &str,
    models: &[AssetEntry],
) -> String {
    let model_id = model_id.trim();
    if let Some(model) = worldgen_env_model(model_id) {
        return tr(locale, model.name).to_string();
    }
    engine_model_for_id(models, model_id)
        .map(|entry| entry.name.clone())
        .unwrap_or_else(|| model_id.to_string())
}

/// Models offered in each biome, in `BIOME_IDS` order.
pub fn worldgen_env_models_for_biome(biome_index: usize) -> &'static [&'static str] {
    match biome_index {
        // Grassland.
        0 => &[
            "grass_medium_01",
            "grass_medium_02",
            "dandelion_01",
            "shrub_sorrel_01",
            "shrub_02",
            "tree_small_02",
            "jacaranda_tree",
            "rock_moss_set_01",
            "grass_vegitation_mix",
        ],
        // Forest.
        1 => &[
            "fir_tree_01",
            "pine_tree_01",
            "tree_small_02",
            "pine_sapling_small",
            "fern_02",
            "shrub_03",
            "shrub_02",
            "shrub_sorrel_01",
            "dandelion_01",
            "tree_stump_01",
            "tree_stump_02",
            "dead_tree_trunk",
            "dead_tree_trunk_02",
            "dry_branches_medium_01",
            "pine_roots",
            "rock_moss_set_01",
        ],
        // Snow.
        2 => &[
            "pine_sapling_small",
            "fir_tree_01",
            "pine_tree_01",
            "dead_tree_trunk",
            "boulder_01",
        ],
        // Desert: no grass nor small stones. Being out of this list also
        // drops them from saved projects.
        3 => &[
            "cheiridopsis_succulent",
            "dead_quiver_trunk",
            "dry_branches_medium_01",
            "boulder_01",
        ],
        _ => &[],
    }
}

/// Entries a new panel starts with: every bundled model is in at least one of
/// these lists, so a new world shows all of them.
pub fn default_worldgen_env_models_for_biome(biome_index: usize) -> &'static [&'static str] {
    match biome_index {
        0 => &[
            "grass_medium_01",
            "grass_medium_02",
            "dandelion_01",
            "tree_small_02",
            "rock_moss_set_01",
            "shrub_sorrel_01",
            "shrub_02",
            "jacaranda_tree",
            "grass_vegitation_mix",
        ],
        1 => &[
            "fir_tree_01",
            "pine_tree_01",
            "fern_02",
            "shrub_03",
            "tree_stump_01",
            "dead_tree_trunk",
            "dead_tree_trunk_02",
            "tree_stump_02",
            "pine_roots",
        ],
        2 => &["pine_sapling_small", "fir_tree_01", "boulder_01"],
        3 => &[
            "cheiridopsis_succulent",
            "dead_quiver_trunk",
            "dry_branches_medium_01",
            "boulder_01",
        ],
        _ => &[],
    }
}

/// Rules at `size`: `max_instances` is a per-area density defined as its
/// count at 256 m and scaled with the world area.
pub fn model_scatter_rules_at_size(model_id: &str, biome_index: usize, size: u32) -> ScatterRules {
    // (instances at 256 m, min distance m, scale % range, max slope deg, cluster size)
    let (count, min_distance, (scale_min, scale_max), max_slope_deg, cluster) = match model_id {
        "grass_medium_01" | "grass_medium_02" => (2400, 1.0, (80, 130), 35.0, 12),
        "dandelion_01" => (200, 0.7, (80, 120), 25.0, 8),
        "fern_02" => (175, 1.2, (70, 120), 35.0, 8),
        "shrub_sorrel_01" => (180, 0.9, (80, 120), 30.0, 8),
        "cheiridopsis_succulent" => (240, 1.2, (80, 130), 30.0, 6),
        "shrub_02" => (140, 2.0, (80, 120), 35.0, 5),
        "shrub_03" => (288, 1.8, (80, 120), 35.0, 5),
        "fir_tree_01" | "pine_tree_01" => (140, 4.5, (60, 100), 30.0, 5),
        "pine_sapling_small" => (200, 1.7, (80, 140), 30.0, 6),
        "tree_small_02" => (40, 5.0, (80, 120), 25.0, 0),
        "jacaranda_tree" => (16, 10.0, (70, 100), 20.0, 0),
        "tree_stump_01" | "tree_stump_02" => (18, 5.0, (80, 120), 25.0, 0),
        // Forest only: snow offers the trunk too and keeps its amount.
        "dead_tree_trunk" | "dead_tree_trunk_02" => {
            let count = if biome_index == 1 { 10 } else { 16 };
            (count, 6.5, (80, 120), 20.0, 0)
        }
        "dead_quiver_trunk" => (16, 8.5, (80, 120), 25.0, 0),
        "dry_branches_medium_01" => (50, 2.5, (80, 130), 30.0, 0),
        "pine_roots" => (18, 5.0, (80, 110), 20.0, 0),
        "rock_moss_set_01" => (32, 3.5, (60, 150), 40.0, 4),
        "boulder_01" => (30, 5.0, (50, 150), 40.0, 3),
        "sand_rocks_small_01" => (30, 3.5, (60, 140), 40.0, 4),
        "grass_vegitation_mix" => (160, 2.4, (80, 120), 30.0, 6),
        _ => return biome_scatter_rules_at_size(biome_index, size),
    };
    let (blend_ground, blend_height) = model_ground_blend(model_id);
    // The grass stops growing here: the largest worlds would hold ~150k each.
    let most = match model_id {
        "grass_medium_01" | "grass_medium_02" => 40_000,
        _ => u32::MAX,
    };
    ScatterRules {
        blend_ground,
        blend_height,
        max_instances: scatter_count_at_size(count, size, min_distance).min(most),
        density: 100,
        min_distance,
        altitude_min: 0.0,
        altitude_max: 2000.0,
        max_slope_deg,
        scale_min,
        scale_max,
        random_rotation: true,
        cluster_enabled: cluster > 0,
        cluster_size: cluster.max(2),
        collision: false,
    }
}
