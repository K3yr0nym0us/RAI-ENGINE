use rai_plugin_api::worldgen_limits::WorldFeature;
use serde_json::{Value, json};

use super::biomes::{
    BIOME_IDS, SIZE_DEFAULT, SIZE_MAX, SIZE_MIN, clamp_biomes, feature_cap, feature_sizes,
    height_for_radius, normalize_biome_shares, size_to_radius,
};
use super::catalog::{
    default_worldgen_env_models_for_biome, model_scatter_rules, worldgen_env_models_for_biome,
};

/// Panel principal: valores por defecto equivalentes a `DEFAULT_PANEL`.
#[derive(Debug, Clone)]
pub struct PanelState {
    pub seed: u32,
    pub size: u32,
    pub voxel_size: f32,
    pub mountains: u32,
    pub hills: u32,
    pub valleys: u32,
    pub plains: u32,
    pub cliffs: u32,
    pub lakes: u32,
    pub rivers: u32,
    pub caves: u32,
    pub waterfalls: u32,
    pub biomes: [bool; 5],
    pub biome_shares: [u32; 5],
    pub biome_texture_overrides: [Option<String>; 5],
    /// Entradas de scatter por bioma (modelo del plugin + reglas configurables).
    pub biome_scatter_entries: [Vec<BiomeScatterEntry>; 5],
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
        let biomes = clamp_biomes(&[true; 5], size_to_radius(SIZE_DEFAULT));
        let shares = normalize_biome_shares(&[0; 5], &biomes);
        Self {
            seed: random_seed(),
            size: SIZE_DEFAULT,
            voxel_size: 1.0,
            mountains: 4,
            hills: 2,
            valleys: 3,
            plains: 2,
            cliffs: 2,
            lakes: 2,
            rivers: 2,
            caves: 3,
            waterfalls: 2,
            biomes,
            biome_shares: shares,
            biome_texture_overrides: std::array::from_fn(|_| None),
            biome_scatter_entries: default_biome_scatter_entries(&biomes),
            replace_world: true,
            fill_water: true,
            relief: 1.0,
            cover: 1.0,
            erosion: 1.0,
        }
    }
}

impl PanelState {
    /// The counts stay as asked for: the world gets [`feature_cap`] of them at
    /// most, and a larger size brings them back.
    pub fn clamp_to_size(mut self, size: u32) -> Self {
        self.size = size.clamp(SIZE_MIN, SIZE_MAX);
        self.biomes = clamp_biomes(&self.biomes, size_to_radius(self.size));
        self.biome_shares = normalize_biome_shares(&self.biome_shares, &self.biomes);
        self.biome_scatter_entries =
            normalize_biome_scatter_entries(&self.biome_scatter_entries, &self.biomes);
        self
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
        let waterfalls = self
            .waterfalls
            .min(feature_cap(WorldFeature::Waterfalls, self.size));

        json!({
            "seed": self.seed,
            "bounds": { "width": self.size, "length": self.size, "height": height_for_radius(radius) },
            "resolution": { "voxelSize": self.voxel_size, "lodEnabled": true },
            "mountains": feature(self.mountains, "mountains", WorldFeature::Mountains),
            "hills": feature(self.hills, "hills", WorldFeature::Hills),
            "valleys": feature(self.valleys, "valleys", WorldFeature::Valleys),
            "plains": feature(self.plains, "plains", WorldFeature::Plains),
            "cliffs": feature(self.cliffs, "cliffs", WorldFeature::Cliffs),
            "lakes": feature(self.lakes, "lakes", WorldFeature::Lakes),
            "rivers": feature(self.rivers, "rivers", WorldFeature::Rivers),
            "caves": {
                "enabled": caves > 0, "maxCount": caves,
                "depthMin": 10, "depthMax": 50, "radius": 3,
                "roomChance": 0.2, "segments": 18,
            },
            "waterfalls": {
                "enabled": waterfalls > 0, "maxCount": waterfalls, "minDrop": 6,
            },
            "biomes": Value::Object(biome_object),
            "water": { "fill": self.fill_water },
            "terrain": {
                "version": 2,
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
}

/// Blend height offered when a model without a preset turns the blend on.
pub const DEFAULT_BLEND_HEIGHT: f32 = 0.15;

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
    match biome_index {
        // Grassland: clumps/flowers/shrubs.
        0 => ScatterRules {
            max_instances: 350,
            density: 45,
            min_distance: 3.0,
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
            max_instances: 260,
            density: 35,
            min_distance: 4.0,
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
            max_instances: 220,
            density: 30,
            min_distance: 3.5,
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
        _ => ScatterRules::default(),
    }
}

/// Entrada de scatter por bioma: modelo del plugin + reglas configurables.
#[derive(Debug, Clone, PartialEq)]
pub struct BiomeScatterEntry {
    pub id: String,
    pub model_id: String,
    pub rules: ScatterRules,
}

pub fn default_biome_scatter_entries(biomes: &[bool; 5]) -> [Vec<BiomeScatterEntry>; 5] {
    std::array::from_fn(|i| {
        if !biomes[i] {
            return Vec::new();
        }
        default_worldgen_env_models_for_biome(i)
            .iter()
            .enumerate()
            .map(|(n, model_id)| BiomeScatterEntry {
                id: format!("wg-biome-{i}-{n}"),
                model_id: (*model_id).to_string(),
                rules: model_scatter_rules(model_id, i),
            })
            .collect()
    })
}

pub fn normalize_biome_scatter_entries(
    current: &[Vec<BiomeScatterEntry>; 5],
    _biomes: &[bool; 5],
) -> [Vec<BiomeScatterEntry>; 5] {
    std::array::from_fn(|i| {
        let allowed = worldgen_env_models_for_biome(i);
        current[i]
            .iter()
            .filter_map(|entry| {
                let model_id = entry.model_id.trim();
                if model_id.is_empty() || !allowed.contains(&model_id) {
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
                })
            })
            .collect()
    })
}
