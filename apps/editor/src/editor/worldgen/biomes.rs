use serde_json::{Value, json};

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

pub(super) fn feature_sizes(radius: f64) -> serde_json::Map<String, Value> {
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
