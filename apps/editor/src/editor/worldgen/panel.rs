use rai_plugin_api::worldgen_limits::{WorldFeature, desert_share_cap};
use serde_json::{Value, json};

use super::biomes::{
    BIOME_IDS, SIZE_DEFAULT, SIZE_MAX, SIZE_MIN, clamp_biomes, feature_cap, feature_sizes,
    height_for_radius, limit_desert_share, model_instance_cap, normalize_biome_shares,
    size_to_radius,
};
use super::catalog::{
    default_worldgen_env_models_for_biome, model_scatter_rules_at_size, worldgen_env_model,
    worldgen_env_models_for_biome,
};

/// Same per-model hard cap as the plugin (`MAX_SCATTER_INSTANCES`).
const MAX_SCATTER_INSTANCES: u32 = 200_000;

/// Count at `size` for a default defined as a count at 256 m: area scaling
/// `(size / 256)^2`, clamped by the room of the map and the plugin cap.
#[must_use]
pub fn scatter_count_at_size(base_count: u32, size: u32, min_distance: f32) -> u32 {
    if base_count == 0 {
        return 0;
    }
    let ratio = size as f32 / SIZE_DEFAULT as f32;
    let scaled = (base_count as f32 * ratio * ratio).round().max(1.0) as u32;
    scaled
        .min(model_instance_cap(size, min_distance))
        .min(MAX_SCATTER_INSTANCES)
}

/// Panel principal: valores por defecto equivalentes a `DEFAULT_PANEL`.
#[derive(Debug, Clone)]
pub struct PanelState {
    pub seed: u32,
    pub size: u32,
    pub voxel_size: f32,
    pub mountains: u32,
    pub hills: u32,
    pub plains: u32,
    pub lakes: u32,
    pub rivers: u32,
    pub caves: u32,
    pub biomes: [bool; 4],
    pub biome_shares: [u32; 4],
    pub biome_texture_overrides: [Option<String>; 4],
    /// Own photo of the mud of rivers and lakes; `None` = library texture.
    pub mud_texture_override: Option<String>,
    /// Sound of the steps on that mud; empty = default footstep.
    pub mud_footstep_sound: String,
    /// Entradas de scatter por bioma (modelo del plugin + reglas configurables).
    pub biome_scatter_entries: [Vec<BiomeScatterEntry>; 4],
    /// Sound id assigned to each biome's footsteps (`BIOME_IDS` order).
    pub biome_footstep_sounds: [String; 4],
    pub replace_world: bool,
    /// Lakes and rivers come filled with mass water.
    pub fill_water: bool,
    /// Strength of the 1–10 m relief (`0` = none).
    pub relief: f32,
    /// Density of the grass, pebbles and twigs near the camera (`0` = none).
    pub cover: f32,
    /// Strength of the warped shapes and erosion (`0` = none).
    pub erosion: f32,
}

fn random_seed() -> u32 {
    let mut bytes = [0u8; 4];
    if getrandom::fill(&mut bytes).is_ok() {
        u32::from_le_bytes(bytes)
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as u32)
            .unwrap_or(1)
    }
}

impl Default for PanelState {
    fn default() -> Self {
        let biomes = clamp_biomes(&[true; 4], size_to_radius(SIZE_DEFAULT));
        let shares = normalize_biome_shares(&[0; 4], &biomes);
        let mut panel = Self {
            seed: random_seed(),
            size: SIZE_DEFAULT,
            voxel_size: 1.0,
            mountains: 4,
            hills: 2,
            plains: 2,
            lakes: 2,
            rivers: 2,
            caves: 3,
            biomes,
            biome_shares: shares,
            biome_texture_overrides: std::array::from_fn(|_| None),
            mud_texture_override: None,
            mud_footstep_sound: rai_engine_core::footsteps::DEFAULT_MUD_FOOTSTEP.to_string(),
            biome_scatter_entries: default_biome_scatter_entries(),
            biome_footstep_sounds: rai_engine_core::footsteps::default_biome_footsteps(),
            replace_world: true,
            fill_water: true,
            relief: 1.0,
            cover: 1.0,
            erosion: 1.0,
        };
        panel.clamp_counts();
        let cap = panel.desert_cap();
        limit_desert_share(&mut panel.biome_shares, &mut panel.biomes, cap);
        panel
    }
}

impl PanelState {
    /// Cuts every requested count down to [`feature_cap`] for the size.
    fn clamp_counts(&mut self) {
        for (count, feature) in [
            (&mut self.mountains, WorldFeature::Mountains),
            (&mut self.hills, WorldFeature::Hills),
            (&mut self.plains, WorldFeature::Plains),
            (&mut self.lakes, WorldFeature::Lakes),
            (&mut self.rivers, WorldFeature::Rivers),
            (&mut self.caves, WorldFeature::Caves),
        ] {
            *count = (*count).min(feature_cap(feature, self.size));
        }
    }

    pub fn clamp_to_size(mut self, size: u32) -> Self {
        let size = size.clamp(SIZE_MIN, SIZE_MAX);
        if size != self.size {
            for (biome, entries) in self.biome_scatter_entries.iter_mut().enumerate() {
                for entry in entries {
                    if !entry.customized {
                        entry.rules = model_scatter_rules_at_size(&entry.model_id, biome, size);
                    }
                }
            }
        }
        self.size = size;
        self.clamp_counts();
        self.biomes = clamp_biomes(&self.biomes, size_to_radius(self.size));
        self.biome_shares = normalize_biome_shares(&self.biome_shares, &self.biomes);
        self.biome_scatter_entries =
            normalize_biome_scatter_entries(&self.biome_scatter_entries, &self.biomes);
        let cap = self.desert_cap();
        limit_desert_share(&mut self.biome_shares, &mut self.biomes, cap);
        self
    }

    /// Largest desert share for the rivers and lakes asked for.
    pub fn desert_cap(&self) -> u32 {
        desert_share_cap(self.size as f32, self.rivers, self.lakes)
    }

    /// JSON camelCase de `WorldGenConfig` esperado por el motor.
    pub fn config_json(&self) -> String {
        let radius = size_to_radius(self.size);
        let sizes = feature_sizes(radius);
        let feature = |count: u32, key: &str, kind: WorldFeature| {
            let count = count.min(feature_cap(kind, self.size));
            let mut object = json!({ "enabled": count > 0, "maxCount": count })
                .as_object()
                .unwrap()
                .clone();
            if let Some(Value::Object(extra)) = sizes.get(key) {
                for (name, value) in extra {
                    object.insert(name.clone(), value.clone());
                }
            }
            Value::Object(object)
        };
        let mut biome_object = serde_json::Map::new();
        for (index, id) in BIOME_IDS.iter().enumerate() {
            biome_object.insert((*id).to_string(), json!(self.biomes[index]));
        }
        let mut shares = serde_json::Map::new();
        for (index, id) in BIOME_IDS.iter().enumerate() {
            shares.insert((*id).to_string(), json!(self.biome_shares[index]));
        }
        biome_object.insert("shares".into(), Value::Object(shares));

        let caves = self.caves.min(feature_cap(WorldFeature::Caves, self.size));

        json!({
            "seed": self.seed,
            "bounds": { "width": self.size, "length": self.size, "height": height_for_radius(radius) },
            "resolution": { "voxelSize": self.voxel_size, "lodEnabled": true },
            "mountains": feature(self.mountains, "mountains", WorldFeature::Mountains),
            "hills": feature(self.hills, "hills", WorldFeature::Hills),
            "plains": feature(self.plains, "plains", WorldFeature::Plains),
            "lakes": feature(self.lakes, "lakes", WorldFeature::Lakes),
            "rivers": feature(self.rivers, "rivers", WorldFeature::Rivers),
            "caves": {
                "enabled": caves > 0, "maxCount": caves,
                "radius": 3,
            },
            "biomes": Value::Object(biome_object),
            "water": { "fill": self.fill_water },
            "terrain": {
                "relief": self.relief,
                "cover": self.cover,
                "erosion": self.erosion,
            },
        })
        .to_string()
    }
}

/// Reglas de distribución de un modelo (scatter).
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterRules {
    pub max_instances: u32,
    pub density: u32,
    pub min_distance: f32,
    pub altitude_min: f32,
    pub altitude_max: f32,
    pub max_slope_deg: f32,
    pub scale_min: u32,
    pub scale_max: u32,
    pub random_rotation: bool,
    pub cluster_enabled: bool,
    pub cluster_size: u32,
    /// The lower part of the model takes the terrain material under it.
    pub blend_ground: bool,
    /// Height of that blend in metres, at scale 100 %.
    pub blend_height: f32,
    /// Scattered instances get a static collider ("With collision").
    pub collision: bool,
}

pub use rai_engine_core::ground_blend::DEFAULT_BLEND_HEIGHT;

impl Default for ScatterRules {
    fn default() -> Self {
        Self {
            max_instances: 200,
            density: 50,
            min_distance: 4.0,
            altitude_min: 0.0,
            altitude_max: 200.0,
            max_slope_deg: 35.0,
            scale_min: 80,
            scale_max: 130,
            random_rotation: true,
            cluster_enabled: false,
            cluster_size: 12,
            blend_ground: false,
            blend_height: DEFAULT_BLEND_HEIGHT,
            collision: false,
        }
    }
}

impl ScatterRules {
    /// Blend height the engine gets: 0 turns it off.
    pub fn ground_blend(&self) -> f32 {
        if self.blend_ground {
            self.blend_height
        } else {
            0.0
        }
    }

    /// Instances the plugin aims for: `max_instances` scaled by the density.
    pub fn quota(&self) -> u32 {
        (self.max_instances as f32 * (self.density.min(100) as f32 / 100.0)).round() as u32
    }
}

pub fn biome_scatter_rules(biome_index: usize) -> ScatterRules {
    biome_scatter_rules_at_size(biome_index, SIZE_DEFAULT)
}

pub fn biome_scatter_rules_at_size(biome_index: usize, size: u32) -> ScatterRules {
    let base = match biome_index {
        // Grassland: clumps/flowers/shrubs.
        0 => ScatterRules {
            max_instances: 400,
            density: 100,
            min_distance: 2.4,
            altitude_min: 0.0,
            altitude_max: 1000.0,
            max_slope_deg: 30.0,
            scale_min: 80,
            scale_max: 140,
            random_rotation: true,
            cluster_enabled: true,
            cluster_size: 10,
            ..ScatterRules::default()
        },
        // Forest: ferns/logs/stumps.
        1 => ScatterRules {
            max_instances: 200,
            density: 100,
            min_distance: 3.0,
            altitude_min: 0.0,
            altitude_max: 1000.0,
            max_slope_deg: 35.0,
            scale_min: 80,
            scale_max: 140,
            random_rotation: true,
            cluster_enabled: true,
            cluster_size: 8,
            ..ScatterRules::default()
        },
        // Snow: tundra grass.
        2 => ScatterRules {
            max_instances: 180,
            density: 100,
            min_distance: 2.7,
            altitude_min: 0.0,
            altitude_max: 2000.0,
            max_slope_deg: 30.0,
            scale_min: 70,
            scale_max: 130,
            random_rotation: true,
            cluster_enabled: true,
            cluster_size: 8,
            ..ScatterRules::default()
        },
        _ => return ScatterRules::default(),
    };
    ScatterRules {
        max_instances: scatter_count_at_size(base.max_instances, size, base.min_distance),
        ..base
    }
}

/// Entrada de scatter por bioma: modelo del plugin + reglas configurables.
/// `customized` = el usuario editó las reglas y se conservan al cambiar tamaño.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeScatterEntry {
    pub id: String,
    pub model_id: String,
    pub rules: ScatterRules,
    pub customized: bool,
}

/// Default entries of one biome, whether or not it is enabled: enabling the
/// biome later already has its models.
pub fn default_biome_scatter_entries_for_biome_at_size(
    biome: usize,
    size: u32,
) -> Vec<BiomeScatterEntry> {
    default_worldgen_env_models_for_biome(biome)
        .iter()
        .enumerate()
        .map(|(n, model_id)| BiomeScatterEntry {
            id: format!("wg-biome-{biome}-{n}"),
            model_id: (*model_id).to_string(),
            rules: model_scatter_rules_at_size(model_id, biome, size),
            customized: false,
        })
        .collect()
}

/// Default entries of every biome, including the ones disabled at the
/// current world size (they are only scattered while the biome is enabled).
pub fn default_biome_scatter_entries() -> [Vec<BiomeScatterEntry>; 4] {
    default_biome_scatter_entries_at_size(SIZE_DEFAULT)
}

pub fn default_biome_scatter_entries_at_size(size: u32) -> [Vec<BiomeScatterEntry>; 4] {
    std::array::from_fn(|biome| default_biome_scatter_entries_for_biome_at_size(biome, size))
}

/// Replaces empty biome lists (e.g. a project saved while the biome was
/// disabled and the list stayed empty) with their default entries. Lists that
/// already have entries are kept.
pub fn seed_empty_biome_scatter_entries_at_size(
    entries: &mut [Vec<BiomeScatterEntry>; 4],
    size: u32,
) {
    for (biome, list) in entries.iter_mut().enumerate() {
        if list.is_empty() {
            *list = default_biome_scatter_entries_for_biome_at_size(biome, size);
        }
    }
}

pub fn normalize_biome_scatter_entries(
    current: &[Vec<BiomeScatterEntry>; 4],
    _biomes: &[bool; 4],
) -> [Vec<BiomeScatterEntry>; 4] {
    std::array::from_fn(|i| {
        let allowed = worldgen_env_models_for_biome(i);
        current[i]
            .iter()
            .filter_map(|entry| {
                let model_id = entry.model_id.trim();
                if model_id.is_empty() {
                    return None;
                }
                // Catalog defaults keep their per-biome list; any other id is
                // an engine model (e.g. discovered user models) and is kept.
                if worldgen_env_model(model_id).is_some() && !allowed.contains(&model_id) {
                    return None;
                }
                Some(BiomeScatterEntry {
                    id: if entry.id.trim().is_empty() {
                        format!("wg-biome-{i}-{}", entry.model_id)
                    } else {
                        entry.id.clone()
                    },
                    model_id: model_id.to_string(),
                    rules: entry.rules.clone(),
                    customized: entry.customized,
                })
            })
            .collect()
    })
}
