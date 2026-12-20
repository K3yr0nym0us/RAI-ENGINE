//! Estado de la ventana nativa del generador de mundo.
//!
//! Toda la configuración vive en Rust: límites de la UI, reparto de biomas,
//! JSON camelCase de `WorldGenConfig` y seguimiento de los eventos del motor
//! (`world_gen_*`).

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetEntry;

/// Diámetro del disco en metros (la UI usa diámetro, el motor radio).
/// Espejo de `MIN_WORLD_FACE_3D * 2` / `MAX_WORLD_FACE_3D * 2` del motor y de
/// `MIN/MAX_WORLDGEN_RADIUS` del plugin (`worldgen/src/scale.rs`).
pub const SIZE_MIN: u32 = 64;
pub const SIZE_MAX: u32 = 2000;
pub const SIZE_DEFAULT: u32 = 256;
pub const MIN_BIOME_SHARE: u32 = 10;

/// Orden de prioridad de la UI (distinto del índice canónico del crate worldgen).
pub const BIOME_IDS: [&str; 5] = ["grassland", "forest", "snow", "desert", "volcanic"];

#[derive(Debug, Clone, Copy)]
pub struct WorldgenEnvModel {
    pub id: &'static str,
    pub name: &'static str,
    /// Ruta relativa dentro de `plugins/worldgen/assets/models/`.
    pub relative_path: &'static str,
}

pub const WORLDGEN_ENV_MODELS: &[WorldgenEnvModel] = &[
    WorldgenEnvModel {
        id: "boxwood",
        name: "Boxwood",
        relative_path: "boxwood_wfypfa3ha_high/Boxwood_wfypfa3ha_High_wfypfa3ha_VarA_LOD1.fbx",
    },
    WorldgenEnvModel {
        id: "grass_clumps",
        name: "Grass Clumps",
        relative_path: "grass_clumps_rbdoo_high/Grass_Clumps_rbdoo_High_rbdoo_VarA_LOD1.fbx",
    },
    WorldgenEnvModel {
        id: "grass_vegitation_mix",
        name: "Grass Vegetation Mix",
        relative_path: "grass_vegitation_mix_gltf/scene.gltf",
    },
    WorldgenEnvModel {
        id: "lady_fern",
        name: "Lady Fern",
        relative_path: "lady_fern_wdvlditia_high/Lady_Fern_wdvlditia_High_wdvlditia_VarA_LOD1.fbx",
    },
    WorldgenEnvModel {
        id: "mossy_log",
        name: "Mossy Log",
        relative_path: "mossy_log_tjrtcibda_high/Mossy_Log_tjrtcibda_High.fbx",
    },
    WorldgenEnvModel {
        id: "mossy_stump",
        name: "Mossy Stump",
        relative_path: "mossy_stump_ti3mdirda_high/Mossy_Stump_ti3mdirda_High.fbx",
    },
    WorldgenEnvModel {
        id: "tundra_grass",
        name: "Tundra Grass",
        relative_path: "tundra_grass_wk2oaeyqx_high/Tundra_Grass_wk2oaeyqx_High_wk2oaeyqx_VarA_LOD1.fbx",
    },
    WorldgenEnvModel {
        id: "vegetation",
        name: "Vegetation",
        relative_path: "vegetation/Vegetation/Models/Vegetation.fbx",
    },
    WorldgenEnvModel {
        id: "violet_wood_sorrel",
        name: "Violet Wood Sorrel",
        relative_path: "violet_wood_sorrel_uchkajuia_high/Violet_Wood_Sorrel_uchkajuia_High_uchkajuia_VarA_LOD1.fbx",
    },
];

pub fn worldgen_env_model(id: &str) -> Option<&'static WorldgenEnvModel> {
    WORLDGEN_ENV_MODELS.iter().find(|model| model.id == id)
}

pub fn worldgen_env_models_for_biome(biome_index: usize) -> &'static [&'static str] {
    match biome_index {
        0 => &[
            "grass_clumps",
            "grass_vegitation_mix",
            "violet_wood_sorrel",
            "boxwood",
        ],
        1 => &[
            "lady_fern",
            "mossy_log",
            "mossy_stump",
            "boxwood",
            "vegetation",
            "violet_wood_sorrel",
        ],
        2 => &["tundra_grass"],
        _ => &[],
    }
}

pub fn default_worldgen_env_model_for_biome(biome_index: usize) -> Option<&'static str> {
    match biome_index {
        0 => Some("grass_clumps"),
        1 => Some("lady_fern"),
        2 => Some("tundra_grass"),
        _ => None,
    }
}

// (legacy single-model helpers removed; scatter uses per-biome entries)

pub fn resolve_worldgen_env_model_path(
    library_path: &str,
    model_id: &str,
) -> Option<std::path::PathBuf> {
    let model = worldgen_env_model(model_id)?;
    let base = std::path::Path::new(library_path).parent()?;
    Some(base.join("models").join(model.relative_path))
}

pub fn size_to_radius(size: u32) -> f64 {
    f64::from(size) * 0.5
}

pub fn height_for_radius(radius: f64) -> u32 {
    (radius * 0.55).clamp(48.0, 640.0).round() as u32
}

pub fn max_biome_slots(radius: f64) -> usize {
    if radius < 80.0 {
        2
    } else if radius < 160.0 {
        3
    } else if radius < 280.0 {
        4
    } else {
        5
    }
}

fn max_sites_in_disk(radius: f64, spacing: f64) -> u32 {
    const SITE_EDGE: f64 = 24.0;
    let usable = (radius - SITE_EDGE).max(0.0);
    let space = spacing.max(8.0);
    if usable < space * 0.35 {
        return u32::from(usable > 8.0);
    }
    let area = std::f64::consts::PI * usable * usable;
    let cell = std::f64::consts::PI * (space * 0.5).powi(2);
    ((area / cell) * 0.45).floor().max(0.0) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureCaps {
    pub mountains: u32,
    pub hills: u32,
    pub valleys: u32,
    pub plains: u32,
    pub cliffs: u32,
    pub lakes: u32,
    pub rivers: u32,
    pub caves: u32,
    pub waterfalls: u32,
}

pub fn feature_caps(radius: f64) -> FeatureCaps {
    let cap = |fraction: f64| max_sites_in_disk(radius, radius * fraction).max(1);
    FeatureCaps {
        mountains: cap(0.62),
        hills: cap(0.28),
        valleys: cap(0.36),
        plains: cap(0.32),
        cliffs: cap(0.30),
        lakes: cap(0.38),
        rivers: cap(0.55),
        caves: ((radius / 22.0).floor() as u32).clamp(1, 16),
        waterfalls: cap(0.70),
    }
}

fn feature_sizes(radius: f64) -> serde_json::Map<String, Value> {
    let round = |value: f64| serde_json::Value::from(value.round() as i64);
    let mut map = serde_json::Map::new();
    map.insert(
        "mountains".into(),
        json!({
            "minSize": round(radius * 0.10), "maxSize": round(radius * 0.22),
            "minSeparation": round(radius * 0.62),
            "maxHeight": round((radius * 0.22).min(64.0)), "sharpness": 1.8,
        }),
    );
    map.insert(
        "hills".into(),
        json!({
            "minSize": round(radius * 0.06), "maxSize": round(radius * 0.12),
            "minSeparation": round(radius * 0.28),
            "maxHeight": round((radius * 0.035).min(12.0)),
        }),
    );
    map.insert(
        "valleys".into(),
        json!({
            "minSize": round(radius * 0.12), "maxSize": round(radius * 0.3),
            "minSeparation": round(radius * 0.36),
            "maxDepth": round((radius * 0.14).min(30.0)),
        }),
    );
    map.insert(
        "plains".into(),
        json!({
            "minSize": round(radius * 0.16), "maxSize": round(radius * 0.4),
            "minSeparation": round(radius * 0.32), "maxRoughness": 1.5,
        }),
    );
    map.insert(
        "cliffs".into(),
        json!({
            "minSize": round(radius * 0.08), "maxSize": round(radius * 0.22),
            "minSeparation": round(radius * 0.3), "dropHeight": 18,
        }),
    );
    map.insert(
        "lakes".into(),
        json!({
            "minSize": round(radius * 0.07), "maxSize": round(radius * 0.2),
            "minSeparation": round(radius * 0.38), "maxDepth": 10,
        }),
    );
    map.insert(
        "rivers".into(),
        json!({
            "lengthMin": round((radius * 0.45 * 0.45).max(20.0)),
            "lengthMax": round((radius * 1.5).max(40.0)),
            "width": 8, "depth": 1.8,
        }),
    );
    map
}

fn distribute_integer(total: i64, weights: &[i64]) -> Vec<i64> {
    if weights.is_empty() {
        return Vec::new();
    }
    let sum: i64 = weights.iter().sum();
    let safe: Vec<i64> = if sum > 0 {
        weights.to_vec()
    } else {
        vec![1; weights.len()]
    };
    let safe_sum = if sum > 0 { sum } else { weights.len() as i64 };
    let exact: Vec<f64> = safe
        .iter()
        .map(|weight| total as f64 * *weight as f64 / safe_sum as f64)
        .collect();
    let mut result: Vec<i64> = exact.iter().map(|value| value.floor() as i64).collect();
    let mut left = total - result.iter().sum::<i64>();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    order.sort_by(|a, b| {
        let rest_a = exact[*a] - exact[*a].floor();
        let rest_b = exact[*b] - exact[*b].floor();
        rest_b
            .partial_cmp(&rest_a)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for index in order {
        if left <= 0 {
            break;
        }
        result[index] += 1;
        left -= 1;
    }
    result
}

fn distribute_with_minimum(total: i64, wanted: &[u32]) -> Vec<u32> {
    let extra = distribute_integer(
        total - MIN_BIOME_SHARE as i64 * wanted.len() as i64,
        &wanted
            .iter()
            .map(|value| (*value).saturating_sub(MIN_BIOME_SHARE) as i64)
            .collect::<Vec<_>>(),
    );
    extra
        .into_iter()
        .map(|value| (value + MIN_BIOME_SHARE as i64).max(0) as u32)
        .collect()
}

fn enabled_indices(enabled: &[bool; 5]) -> Vec<usize> {
    (0..5).filter(|index| enabled[*index]).collect()
}

fn shares_from(indices: &[usize], values: Vec<u32>) -> [u32; 5] {
    let mut shares = [0u32; 5];
    for (index, value) in indices.iter().zip(values) {
        shares[*index] = value;
    }
    shares
}

pub fn normalize_biome_shares(shares: &[u32; 5], enabled: &[bool; 5]) -> [u32; 5] {
    let indices = enabled_indices(enabled);
    shares_from(
        &indices,
        distribute_with_minimum(
            100,
            &indices
                .iter()
                .map(|index| shares[*index])
                .collect::<Vec<_>>(),
        ),
    )
}

pub fn biome_share_range(enabled_count: usize) -> (u32, u32) {
    if enabled_count <= 1 {
        (100, 100)
    } else {
        (
            MIN_BIOME_SHARE,
            100 - MIN_BIOME_SHARE * (enabled_count as u32 - 1),
        )
    }
}

pub fn rebalance_biome_shares(
    shares: &[u32; 5],
    enabled: &[bool; 5],
    changed: usize,
    value: u32,
) -> [u32; 5] {
    if !enabled[changed] {
        return normalize_biome_shares(shares, enabled);
    }
    let others: Vec<usize> = enabled_indices(enabled)
        .into_iter()
        .filter(|index| *index != changed)
        .collect();
    if others.is_empty() {
        return shares_from(&[changed], vec![100]);
    }
    let (min, max) = biome_share_range(others.len() + 1);
    let fixed = value.clamp(min, max);
    let rest = distribute_with_minimum(
        (100 - fixed) as i64,
        &others
            .iter()
            .map(|index| shares[*index])
            .collect::<Vec<_>>(),
    );
    let mut indices = vec![changed];
    indices.extend(others);
    let mut values = vec![fixed];
    values.extend(rest);
    shares_from(&indices, values)
}

pub fn toggle_biome_share(shares: &[u32; 5], enabled: &[bool; 5], toggled: usize) -> [u32; 5] {
    if !enabled[toggled] {
        let mut copy = *shares;
        copy[toggled] = 0;
        return normalize_biome_shares(&copy, enabled);
    }
    let count = enabled_indices(enabled).len();
    rebalance_biome_shares(
        shares,
        enabled,
        toggled,
        (100.0 / count as f64).round() as u32,
    )
}

pub fn clamp_biomes(biomes: &[bool; 5], radius: f64) -> [bool; 5] {
    let slots = max_biome_slots(radius);
    let mut next = *biomes;
    let mut kept = 0;
    for enabled in &mut next {
        if *enabled {
            if kept >= slots {
                *enabled = false;
            } else {
                kept += 1;
            }
        }
    }
    if !(0..5).any(|index| next[index]) {
        next[0] = true;
    }
    next
}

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
        }
    }
}

impl PanelState {
    pub fn clamp_to_size(mut self, size: u32) -> Self {
        self.size = size.clamp(SIZE_MIN, SIZE_MAX);
        let caps = feature_caps(size_to_radius(self.size));
        self.mountains = self.mountains.min(caps.mountains);
        self.hills = self.hills.min(caps.hills);
        self.valleys = self.valleys.min(caps.valleys);
        self.plains = self.plains.min(caps.plains);
        self.cliffs = self.cliffs.min(caps.cliffs);
        self.lakes = self.lakes.min(caps.lakes);
        self.rivers = self.rivers.min(caps.rivers);
        self.caves = self.caves.min(caps.caves);
        self.waterfalls = self.waterfalls.min(caps.waterfalls);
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
        let feature = |count: u32, key: &str| {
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

        json!({
            "seed": self.seed,
            "bounds": { "width": self.size, "length": self.size, "height": height_for_radius(radius) },
            "resolution": { "voxelSize": self.voxel_size, "lodEnabled": true },
            "mountains": feature(self.mountains, "mountains"),
            "hills": feature(self.hills, "hills"),
            "valleys": feature(self.valleys, "valleys"),
            "plains": feature(self.plains, "plains"),
            "cliffs": feature(self.cliffs, "cliffs"),
            "lakes": feature(self.lakes, "lakes"),
            "rivers": feature(self.rivers, "rivers"),
            "caves": {
                "enabled": self.caves > 0, "maxCount": self.caves,
                "depthMin": 10, "depthMax": 50, "radius": 3,
                "roomChance": 0.2, "segments": 18,
            },
            "waterfalls": {
                "enabled": self.waterfalls > 0, "maxCount": self.waterfalls, "minDrop": 6,
            },
            "biomes": Value::Object(biome_object),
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
}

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
        }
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
        let Some(model_id) = default_worldgen_env_model_for_biome(i) else {
            return Vec::new();
        };
        vec![BiomeScatterEntry {
            id: format!("wg-biome-{i}-0"),
            model_id: model_id.to_string(),
            rules: biome_scatter_rules(i),
        }]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationPhase {
    Scan,
    Mesh,
}

/// Tipo visual del aviso flotante del generador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldGenToastKind {
    Success,
    Error,
    Info,
}

/// Aviso flotante: no ocupa sitio en el formulario.
#[derive(Debug, Clone)]
pub struct WorldGenToast {
    pub message: String,
    pub kind: WorldGenToastKind,
    pub start_time: Option<f64>,
}

/// Progreso de generación mostrado en el botón principal.
#[derive(Debug, Clone, Copy)]
pub struct Generation {
    pub completed: u32,
    pub total: u32,
    pub phase: GenerationPhase,
}

#[derive(Debug, Clone)]
struct PendingWorldgenScatter {
    source_path: String,
    model_name: String,
    category: String,
    biome_id: String,
    blueprint_id: String,
    rules: ScatterRules,
}

fn normalized_model_path(path: &str) -> String {
    path.trim().replace('\\', "/").to_ascii_lowercase()
}

fn model_ready_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models
            .iter()
            .any(|model| model.is_selectable() && normalized_model_path(&model.path) == needle)
}

fn model_importing_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models.iter().any(|model| {
            model.state.as_deref() == Some("importing")
                && normalized_model_path(&model.path) == needle
        })
}

fn model_failed_for_source(models: &[AssetEntry], source_path: &str) -> bool {
    let needle = normalized_model_path(source_path);
    !needle.is_empty()
        && models.iter().any(|model| {
            model.state.as_deref() == Some("failed") && normalized_model_path(&model.path) == needle
        })
}

fn scatter_commands(scatter: &PendingWorldgenScatter) -> [Value; 2] {
    let rules = &scatter.rules;
    [
        json!({
            "cmd": "register_blueprint",
            "blueprint": {
                "blueprint_id": scatter.blueprint_id,
                "model": scatter.source_path,
                "template_name": scatter.model_name,
                "category": scatter.category,
                "colision": false,
                "physics_type": "static",
            }
        }),
        json!({
            "cmd": "world_gen_scatter",
            "rules_json": json!({
                "blueprintId": scatter.blueprint_id,
                "biomes": [scatter.biome_id],
                "altitudeMin": rules.altitude_min,
                "altitudeMax": rules.altitude_max,
                "maxSlopeDeg": rules.max_slope_deg,
                "maxInstances": rules.max_instances,
                "density": rules.density as f32 / 100.0,
                "scaleMin": rules.scale_min as f32 / 100.0,
                "scaleMax": rules.scale_max as f32 / 100.0,
                "randomRotation": rules.random_rotation,
                "minDistance": rules.min_distance,
                "cluster": { "enabled": rules.cluster_enabled, "size": rules.cluster_size, "radius": 0 },
            })
            .to_string(),
        }),
    ]
}

/// Estado completo de la ventana nativa.
#[derive(Debug, Clone, Default)]
pub struct WorldGenState {
    pub open: bool,
    /// `true` mientras exista un mundo generado (habilita el botón Clear).
    pub world_generated: bool,
    pub panel: PanelState,
    pub toast: Option<WorldGenToast>,
    pub generation: Option<Generation>,
    pub distributing: bool,
    pub library_path: Option<String>,
    pub pending_scatter: u32,
    pub finish_handled: bool,
    pub commands: Vec<Value>,
    /// Índice de bioma cuya textura se está previsualizando en modal.
    pub biome_texture_preview: Option<usize>,
    /// Índice de bioma pendiente de confirmar quitar textura.
    pub biome_texture_remove_confirm: Option<usize>,
    /// Sync inicial de overrides panel<->project_state realizado.
    pub biome_textures_synced: bool,
    /// Acordeón de scatter abierto (índice de bioma).
    pub open_scatter_biome: Option<usize>,
    /// Distribución pendiente de arrancar cuando la lista de modelos esté disponible.
    needs_distribution: bool,
    /// Scatters esperando a que su modelo termine de importarse.
    pending_scatters: Vec<PendingWorldgenScatter>,
    /// Rutas fuente ya solicitadas para importaci\u00f3n en esta distribuci\u00f3n.
    pending_import_paths: Vec<String>,
}

impl WorldGenState {
    pub fn inputs_locked(&self) -> bool {
        self.generation.is_some() || self.distributing
    }

    pub fn clear_distribution(&mut self) {
        self.pending_scatter = 0;
        self.distributing = false;
        self.needs_distribution = false;
        self.pending_scatters.clear();
        self.pending_import_paths.clear();
    }

    pub fn show_toast(&mut self, kind: WorldGenToastKind, message: impl Into<String>) {
        self.toast = Some(WorldGenToast {
            message: message.into(),
            kind,
            start_time: None,
        });
    }

    /// Aplica los eventos `world_gen_*` del motor para actualizar la UI.
    pub fn apply_event(&mut self, name: &str, event: &Value) {
        match name {
            "world_gen_progress" => {
                let phase = if event.get("phase").and_then(Value::as_str) == Some("scan") {
                    GenerationPhase::Scan
                } else {
                    GenerationPhase::Mesh
                };
                let completed = event.get("completed").and_then(Value::as_u64).unwrap_or(0) as u32;
                let total = event.get("total").and_then(Value::as_u64).unwrap_or(0) as u32;
                self.generation = Some(Generation {
                    completed,
                    total,
                    phase,
                });
            }
            "world_gen_error" => {
                self.finish_handled = true;
                self.pending_scatter = 0;
                self.generation = None;
                self.distributing = false;
                self.needs_distribution = false;
                self.pending_scatters.clear();
                self.pending_import_paths.clear();
                let message = event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("World generation failed")
                    .to_string();
                self.show_toast(WorldGenToastKind::Error, message);
            }
            "world_gen_completed" => {
                self.generation = None;
                self.world_generated = true;
                if !self.finish_handled {
                    self.finish_handled = true;
                    self.needs_distribution = true;
                }
            }
            "world_gen_status" => {
                if event.get("state").and_then(Value::as_str) == Some("complete") {
                    self.generation = None;
                    self.world_generated = true;
                    if !self.finish_handled {
                        self.finish_handled = true;
                        self.needs_distribution = true;
                    }
                } else if event.get("state").and_then(Value::as_str) == Some("library_error") {
                    self.finish_handled = true;
                    self.pending_scatter = 0;
                    self.generation = None;
                    self.distributing = false;
                    self.needs_distribution = false;
                    self.pending_scatters.clear();
                    self.pending_import_paths.clear();
                    self.show_toast(WorldGenToastKind::Error, "World generation failed");
                }
            }
            "world_gen_scatter_done" => {
                self.pending_scatter = self.pending_scatter.saturating_sub(1);
                if self.pending_scatter == 0
                    && self.pending_scatters.is_empty()
                    && !self.needs_distribution
                {
                    self.distributing = false;
                    self.show_toast(WorldGenToastKind::Success, "World ready");
                }
            }
            _ => {}
        }
    }

    /// Encola los comandos de scatter: entradas por bioma activo (catálogo bundled del plugin).
    /// Si el modelo fuente no está importado como `.raiasset`, dispara la importación
    /// (comando `load_model_asset`, misma lógica que Recursos) y difiere el scatter
    /// hasta que el modelo esté listo.
    pub fn start_distribution(&mut self, models: &[AssetEntry]) {
        self.generation = None;
        let Some(library_path) = self.library_path.clone() else {
            self.distributing = false;
            self.needs_distribution = false;
            self.show_toast(WorldGenToastKind::Error, "Worldgen plugin not installed");
            return;
        };
        self.needs_distribution = false;
        self.pending_scatters.clear();
        self.pending_import_paths.clear();

        let mut commands = Vec::new();
        let mut pending_count: u32 = 0;
        for (index, biome_id) in BIOME_IDS.iter().enumerate() {
            if !self.panel.biomes[index] {
                continue;
            }
            let entries = &self.panel.biome_scatter_entries[index];
            for (entry_index, entry) in entries.iter().enumerate() {
                let Some(model) = worldgen_env_model(&entry.model_id) else {
                    continue;
                };
                let Some(model_path) = resolve_worldgen_env_model_path(&library_path, model.id)
                else {
                    continue;
                };
                let model_path = model_path.to_string_lossy().into_owned();
                let entry_key = if entry.id.trim().is_empty() {
                    format!("{entry_index}")
                } else {
                    entry.id.clone()
                };
                let blueprint_id = format!("worldgen:biome:{biome_id}:{}:{entry_key}", model.id);
                let scatter = PendingWorldgenScatter {
                    source_path: model_path.clone(),
                    model_name: model.name.to_string(),
                    category: "environment".to_string(),
                    biome_id: (*biome_id).to_string(),
                    blueprint_id,
                    rules: entry.rules.clone(),
                };
                if model_ready_for_source(models, &model_path) {
                    commands.extend(scatter_commands(&scatter));
                    pending_count += 1;
                } else {
                    if !model_importing_for_source(models, &model_path)
                        && !self
                            .pending_import_paths
                            .iter()
                            .any(|p| normalized_model_path(p) == normalized_model_path(&model_path))
                    {
                        commands.push(json!({
                            "cmd": "load_model_asset",
                            "path": model_path,
                            "name": model.name,
                            "category": "environment",
                        }));
                        self.pending_import_paths.push(scatter.source_path.clone());
                    }
                    self.pending_scatters.push(scatter);
                }
            }
        }

        if pending_count == 0 && self.pending_scatters.is_empty() {
            self.distributing = false;
            self.show_toast(WorldGenToastKind::Success, "World ready");
            return;
        }

        self.pending_scatter = pending_count;
        self.distributing = pending_count > 0 || !self.pending_scatters.is_empty();
        if !self.pending_scatters.is_empty() {
            self.show_toast(
                WorldGenToastKind::Info,
                "Importing world models before placing them.",
            );
        }
        self.commands.extend(commands);
    }

    /// Reintenta la distribución pendiente cuando cambia la lista de modelos.
    pub fn sync_pending_models(&mut self, models: &[AssetEntry]) {
        if self.needs_distribution {
            self.start_distribution(models);
        }
        if self.pending_scatters.is_empty() {
            if self.distributing && self.pending_scatter == 0 {
                self.distributing = false;
                self.show_toast(WorldGenToastKind::Success, "World ready");
            }
            return;
        }

        let mut commands = Vec::new();
        let mut still_pending: Vec<PendingWorldgenScatter> = Vec::new();
        let mut failed_names: Vec<String> = Vec::new();
        let mut saw_importing = false;

        for scatter in std::mem::take(&mut self.pending_scatters) {
            if model_ready_for_source(models, &scatter.source_path) {
                commands.extend(scatter_commands(&scatter));
                self.pending_scatter += 1;
            } else if model_failed_for_source(models, &scatter.source_path) {
                failed_names.push(scatter.model_name.clone());
            } else {
                if model_importing_for_source(models, &scatter.source_path) {
                    saw_importing = true;
                } else {
                    let key = normalized_model_path(&scatter.source_path);
                    let already_requested = self
                        .pending_import_paths
                        .iter()
                        .any(|p| normalized_model_path(p) == key);
                    if !already_requested {
                        commands.push(json!({
                            "cmd": "load_model_asset",
                            "path": scatter.source_path,
                            "name": scatter.model_name,
                            "category": scatter.category,
                        }));
                        self.pending_import_paths.push(scatter.source_path.clone());
                    }
                }
                still_pending.push(scatter);
            }
        }

        if !failed_names.is_empty() {
            failed_names.sort();
            failed_names.dedup();
            self.show_toast(
                WorldGenToastKind::Error,
                format!("Model import failed: {}", failed_names.join(", ")),
            );
        }

        self.pending_scatters = still_pending;
        self.commands.extend(commands);

        if self.pending_scatters.is_empty() && self.pending_scatter == 0 && !saw_importing {
            self.distributing = false;
            if failed_names.is_empty() {
                self.show_toast(WorldGenToastKind::Success, "World ready");
            }
        } else {
            self.distributing =
                self.distributing || !self.pending_scatters.is_empty() || self.pending_scatter > 0;
        }
    }
}

/// Envía todos los comandos pendientes del estado al motor.
pub fn flush_commands(app: &mut EditorApp) {
    let commands = std::mem::take(&mut app.worldgen.commands);
    for command in commands {
        app.send_engine(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_panel_keeps_three_biomes_with_shares_summing_100() {
        let panel = PanelState::default();
        assert!(panel.replace_world);
        assert_eq!(panel.biomes.iter().filter(|enabled| **enabled).count(), 3);
        assert_eq!(panel.biome_shares.iter().sum::<u32>(), 100);
        assert!(
            panel
                .biome_shares
                .iter()
                .zip(panel.biomes)
                .filter(|(_, enabled)| *enabled)
                .all(|(share, _)| *share >= MIN_BIOME_SHARE)
        );
    }

    #[test]
    fn biome_slots_grow_with_radius() {
        assert_eq!(max_biome_slots(64.0), 2);
        assert_eq!(max_biome_slots(128.0), 3);
        assert_eq!(max_biome_slots(1000.0), 5);
    }

    #[test]
    fn rebalance_keeps_total_at_100() {
        let panel = PanelState::default();
        let shares = rebalance_biome_shares(&panel.biome_shares, &panel.biomes, 1, 60);
        assert_eq!(shares.iter().sum::<u32>(), 100);
        assert_eq!(shares[1], 60);
    }

    #[test]
    fn config_json_has_expected_shape() {
        let config: Value = serde_json::from_str(&PanelState::default().config_json()).unwrap();
        assert_eq!(config["bounds"]["width"], json!(SIZE_DEFAULT));
        assert_eq!(config["resolution"]["lodEnabled"], json!(true));
        assert!(config["biomes"]["shares"].is_object());
        assert!(config["mountains"].is_object());
    }

    #[test]
    fn scatter_distribution_enqueues_one_model_per_active_biome() {
        let mut state = WorldGenState {
            library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
            ..WorldGenState::default()
        };
        state.panel.biomes = [true, false, true, false, false];
        state.panel.biome_scatter_entries = default_biome_scatter_entries(&state.panel.biomes);
        let models = vec![
            AssetEntry {
                name: "Grass Clumps".to_string(),
                path: resolve_worldgen_env_model_path(
                    "/plugins/world-gen/rai_worldgen.dll",
                    "grass_clumps",
                )
                .unwrap()
                .to_string_lossy()
                .into_owned(),
                model_id: Some("grass_clumps".to_string()),
                asset: None,
                category: Some("environment".to_string()),
                state: Some("ready".to_string()),
                scene_id: None,
            },
            AssetEntry {
                name: "Tundra Grass".to_string(),
                path: resolve_worldgen_env_model_path(
                    "/plugins/world-gen/rai_worldgen.dll",
                    "tundra_grass",
                )
                .unwrap()
                .to_string_lossy()
                .into_owned(),
                model_id: Some("tundra_grass".to_string()),
                asset: None,
                category: Some("environment".to_string()),
                state: Some("ready".to_string()),
                scene_id: None,
            },
        ];
        state.start_distribution(&models);
        assert!(state.distributing);
        assert!(state.toast.is_none());
        assert_eq!(state.commands.len(), 4);
        assert_eq!(state.commands[0]["cmd"], json!("register_blueprint"));
        assert_eq!(state.commands[1]["cmd"], json!("world_gen_scatter"));
        let rules: Value =
            serde_json::from_str(state.commands[1]["rules_json"].as_str().unwrap()).unwrap();
        assert_eq!(rules["biomes"], json!(["grassland"]));
        assert!(
            state.commands[0]["blueprint"]["model"]
                .as_str()
                .unwrap()
                .contains("grass_clumps")
        );
        let rules2: Value =
            serde_json::from_str(state.commands[3]["rules_json"].as_str().unwrap()).unwrap();
        assert_eq!(rules2["biomes"], json!(["snow"]));
    }

    #[test]
    fn scatter_distribution_uses_configured_entry_rules() {
        let mut state = WorldGenState {
            library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
            ..WorldGenState::default()
        };
        state.panel.biomes = [true, false, false, false, false];
        state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
        state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
            id: "wg-biome-0-custom".to_string(),
            model_id: "boxwood".to_string(),
            rules: ScatterRules {
                max_instances: 77,
                density: 25,
                min_distance: 9.5,
                altitude_min: 12.0,
                altitude_max: 88.0,
                max_slope_deg: 21.0,
                scale_min: 50,
                scale_max: 175,
                random_rotation: false,
                cluster_enabled: true,
                cluster_size: 4,
            },
        }];
        let models = vec![AssetEntry {
            name: "Boxwood".to_string(),
            path: resolve_worldgen_env_model_path("/plugins/world-gen/rai_worldgen.dll", "boxwood")
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            model_id: Some("boxwood".to_string()),
            asset: None,
            category: Some("environment".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        }];
        state.start_distribution(&models);
        assert_eq!(state.commands.len(), 2);
        let rules: Value =
            serde_json::from_str(state.commands[1]["rules_json"].as_str().unwrap()).unwrap();
        assert_eq!(
            rules["blueprintId"],
            json!("worldgen:biome:grassland:boxwood:wg-biome-0-custom")
        );
        assert_eq!(rules["biomes"], json!(["grassland"]));
        assert_eq!(rules["maxInstances"], json!(77));
        assert_eq!(rules["density"], json!(0.25));
        assert_eq!(rules["minDistance"], json!(9.5));
        assert_eq!(rules["altitudeMin"], json!(12.0));
        assert_eq!(rules["altitudeMax"], json!(88.0));
        assert_eq!(rules["maxSlopeDeg"], json!(21.0));
        assert_eq!(rules["scaleMin"], json!(0.5));
        assert_eq!(rules["scaleMax"], json!(1.75));
        assert_eq!(rules["randomRotation"], json!(false));
        assert_eq!(
            rules["cluster"],
            json!({"enabled": true, "size": 4, "radius": 0})
        );
    }

    #[test]
    fn empty_distribution_toasts_world_ready() {
        let mut state = WorldGenState {
            library_path: Some("/plugins/world-gen/rai_worldgen.dll".to_string()),
            ..WorldGenState::default()
        };
        state.panel.biomes = [false; 5];
        state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
        state.start_distribution(&[]);
        assert!(!state.distributing);
        let toast = state.toast.expect("toast");
        assert_eq!(toast.kind, WorldGenToastKind::Success);
        assert_eq!(toast.message, "World ready");
    }

    #[test]
    fn scatter_distribution_imports_missing_plugin_models_before_scatter() {
        let library_path = "/plugins/world-gen/rai_worldgen.dll".to_string();
        let mut state = WorldGenState {
            library_path: Some(library_path.clone()),
            ..WorldGenState::default()
        };
        state.panel.biomes = [true, false, false, false, false];
        state.panel.biome_scatter_entries = std::array::from_fn(|_| Vec::new());
        state.panel.biome_scatter_entries[0] = vec![BiomeScatterEntry {
            id: "wg-biome-0-0".to_string(),
            model_id: "grass_clumps".to_string(),
            rules: biome_scatter_rules(0),
        }];

        state.start_distribution(&[]);
        assert!(state.distributing);
        assert_eq!(state.pending_scatter, 0);
        assert_eq!(state.pending_scatters.len(), 1);
        assert_eq!(state.commands.len(), 1);
        assert_eq!(state.commands[0]["cmd"], json!("load_model_asset"));
        assert!(
            state.commands[0]["path"]
                .as_str()
                .unwrap()
                .contains("Grass_Clumps")
        );

        let source_path = resolve_worldgen_env_model_path(&library_path, "grass_clumps")
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let models = vec![AssetEntry {
            name: "Grass Clumps".to_string(),
            path: source_path,
            model_id: Some("grass_clumps".to_string()),
            asset: None,
            category: Some("environment".to_string()),
            state: Some("ready".to_string()),
            scene_id: None,
        }];
        state.sync_pending_models(&models);
        assert_eq!(state.pending_scatters.len(), 0);
        assert_eq!(state.pending_scatter, 1);
        assert_eq!(state.commands.len(), 3);
        assert_eq!(state.commands[1]["cmd"], json!("register_blueprint"));
        assert_eq!(state.commands[2]["cmd"], json!("world_gen_scatter"));
    }
}
