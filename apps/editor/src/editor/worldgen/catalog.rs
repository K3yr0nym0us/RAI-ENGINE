//! Environment models bundled with the worldgen plugin and how each biome uses them.

use super::panel::{DEFAULT_BLEND_HEIGHT, ScatterRules, biome_scatter_rules};

#[derive(Debug, Clone, Copy)]
pub struct WorldgenEnvModel {
    pub id: &'static str,
    pub name: &'static str,
    /// Ruta relativa dentro de `plugins/worldgen/assets/models/`.
    pub relative_path: &'static str,
}

/// Poly Haven (CC0) models live in `polyhaven/<id>/<id>.gltf`, at real-world scale.
macro_rules! polyhaven {
    ($id:literal, $name:literal) => {
        WorldgenEnvModel {
            id: $id,
            name: $name,
            relative_path: concat!("polyhaven/", $id, "/", $id, ".gltf"),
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
    WorldgenEnvModel {
        id: "grass_vegitation_mix",
        name: "Grass Vegetation Mix",
        relative_path: "grass_vegitation_mix_gltf/scene.gltf",
    },
];

pub fn worldgen_env_model(id: &str) -> Option<&'static WorldgenEnvModel> {
    WORLDGEN_ENV_MODELS.iter().find(|model| model.id == id)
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
        // Desert.
        3 => &[
            "cheiridopsis_succulent",
            "dead_quiver_trunk",
            "dry_branches_medium_01",
            "boulder_01",
        ],
        // Volcanic.
        4 => &["boulder_01", "dead_tree_trunk_02", "dead_quiver_trunk"],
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
        4 => &["boulder_01", "dead_tree_trunk_02"],
        _ => &[],
    }
}

/// Whether a model blends into the ground, and how high in metres. Trees,
/// stumps and roots do; most of these carry their own patch of soil. Rocks,
/// logs and small plants do not.
pub fn model_ground_blend(model_id: &str) -> (bool, f32) {
    match model_id {
        "tree_stump_01" | "tree_stump_02" => (true, 0.3),
        "fir_tree_01" | "pine_tree_01" | "jacaranda_tree" => (true, 0.25),
        "tree_small_02" => (true, 0.12),
        "pine_roots" | "dead_quiver_trunk" => (true, 0.1),
        "pine_sapling_small" => (true, 0.08),
        _ => (false, DEFAULT_BLEND_HEIGHT),
    }
}

/// Rules of a freshly added entry: `max_instances` is the whole-world count.
pub fn model_scatter_rules(model_id: &str, biome_index: usize) -> ScatterRules {
    // (instances, min distance m, scale % range, max slope deg, cluster size)
    let (count, min_distance, (scale_min, scale_max), max_slope_deg, cluster) = match model_id {
        "grass_medium_01" | "grass_medium_02" => (110, 1.2, (80, 130), 35.0, 12),
        "dandelion_01" => (40, 0.8, (80, 120), 25.0, 8),
        "fern_02" => (180, 1.5, (70, 120), 35.0, 8),
        "shrub_sorrel_01" => (40, 1.0, (80, 120), 30.0, 8),
        "cheiridopsis_succulent" => (60, 1.5, (80, 130), 30.0, 6),
        "shrub_02" => (30, 2.5, (80, 120), 35.0, 5),
        "shrub_03" => (80, 2.5, (80, 120), 35.0, 5),
        "fir_tree_01" | "pine_tree_01" => (70, 5.0, (60, 100), 30.0, 5),
        "pine_sapling_small" => (100, 2.0, (80, 140), 30.0, 6),
        "tree_small_02" => (20, 6.0, (80, 120), 25.0, 0),
        "jacaranda_tree" => (8, 12.0, (70, 100), 20.0, 0),
        "tree_stump_01" | "tree_stump_02" => (10, 6.0, (80, 120), 25.0, 0),
        "dead_tree_trunk" | "dead_tree_trunk_02" => (8, 8.0, (80, 120), 20.0, 0),
        "dead_quiver_trunk" => (8, 10.0, (80, 120), 25.0, 0),
        "dry_branches_medium_01" => (25, 3.0, (80, 130), 30.0, 0),
        "pine_roots" => (10, 6.0, (80, 110), 20.0, 0),
        "rock_moss_set_01" => (16, 4.0, (60, 150), 40.0, 4),
        "boulder_01" => (20, 6.0, (50, 150), 40.0, 3),
        "grass_vegitation_mix" => (30, 3.0, (80, 120), 30.0, 6),
        _ => return biome_scatter_rules(biome_index),
    };
    let (blend_ground, blend_height) = model_ground_blend(model_id);
    ScatterRules {
        blend_ground,
        blend_height,
        max_instances: count,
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
    }
}
