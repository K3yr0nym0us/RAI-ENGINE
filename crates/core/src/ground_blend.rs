//! Defaults of the blend of a model's base into the terrain, shared by the
//! editor (what it shows) and the engine (what a project without stored values
//! loads with).

/// Biomes of the world generator, in the order of the per-biome project arrays
/// (`worldGenBiomeTextures`, `worldGenBiomeScatter`, `worldGenBiomeFootsteps`).
pub const BIOME_IDS: [&str; 4] = ["grassland", "forest", "snow", "desert"];

/// Blend height offered when a model without a preset turns the blend on.
pub const DEFAULT_BLEND_HEIGHT: f32 = 0.15;

/// Whether a model blends into the ground, and how high in metres. Trees,
/// stumps and roots do; most of these carry their own patch of soil. Rocks,
/// logs and small plants do not.
#[must_use]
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
