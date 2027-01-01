use rai_plugin_api::worldgen_limits::{self, WorldFeature};
use serde_json::{Value, json};

/// Diámetro del disco en metros (la UI usa diámetro, el motor radio).
/// Espejo de `MIN_WORLD_FACE_3D * 2` / `MAX_WORLD_FACE_3D * 2` del motor y de
/// `MIN/MAX_WORLDGEN_RADIUS` del plugin (`worldgen/src/scale.rs`).
pub const SIZE_MIN: u32 = 64;
pub const SIZE_MAX: u32 = 2000;
pub const SIZE_DEFAULT: u32 = 256;
pub const MIN_BIOME_SHARE: u32 = 10;

/// Orden de prioridad de la UI (distinto del índice canónico del crate worldgen).
pub use rai_engine_core::ground_blend::BIOME_IDS;

/// Index of snow in [`BIOME_IDS`]. It is a surface that always covers the
/// summits: it stays "on" for its models, takes no slot and has no share.
pub const SNOW_BIOME: usize = 2;
/// The biomes that share the ground.
pub const GROUND_BIOMES: [usize; 3] = [0, 1, 3];

use super::catalog::worldgen_env_model;

pub fn resolve_worldgen_env_model_path(
    library_path: &str,
    model_id: &str,
) -> Option<std::path::PathBuf> {
    let model = worldgen_env_model(model_id)?;
    let relative = std::path::Path::new(model.relative_path);
    if let Some(models_dir) = rai_engine_3d::assets::bundled::resolve_engine_models_dir() {
        return Some(models_dir.join(relative));
    }
    // Fallback for tests/custom layouts without a resolvable engine models dir.
    let base = std::path::Path::new(library_path).parent()?;
    Some(base.join("models").join(relative))
}

pub fn size_to_radius(size: u32) -> f64 {
    f64::from(size) * 0.5
}

pub fn height_for_radius(radius: f64) -> u32 {
    (radius * 0.55).clamp(48.0, 640.0).round() as u32
}

/// Ground biomes a world of `radius` can host.
pub fn max_biome_slots(radius: f64) -> usize {
    if radius < 80.0 { 2 } else { 3 }
}

/// Most landforms of a kind for a world of `size` metres, as the plugin
/// enforces them.
pub fn feature_cap(feature: WorldFeature, size: u32) -> u32 {
    worldgen_limits::feature_cap(feature, size as f32)
}

/// Most instances of one model for a world of `size` metres.
pub fn model_instance_cap(size: u32, min_distance: f32) -> u32 {
    worldgen_limits::model_instance_cap(size as f32, min_distance)
}

pub(super) fn feature_sizes(radius: f64) -> serde_json::Map<String, Value> {
    let round = |value: f64| serde_json::Value::from(value.round() as i64);
    let mut map = serde_json::Map::new();
    map.insert(
        "mountains".into(),
        json!({
            "minSize": round(radius * 0.50), "maxSize": round(radius * 0.60),
            "minSeparation": round(radius * 0.62),
            "maxHeight": round(radius * 0.405),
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
        "plains".into(),
        json!({
            "minSize": round(radius * 0.16), "maxSize": round(radius * 0.4),
            "minSeparation": round(radius * 0.32), "maxRoughness": 1.5,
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
            "width": 5.5, "depth": 1.6,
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

fn enabled_indices(enabled: &[bool; 4]) -> Vec<usize> {
    GROUND_BIOMES
        .into_iter()
        .filter(|index| enabled[*index])
        .collect()
}

fn shares_from(indices: &[usize], values: Vec<u32>) -> [u32; 4] {
    let mut shares = [0u32; 4];
    for (index, value) in indices.iter().zip(values) {
        shares[*index] = value;
    }
    shares
}

pub fn normalize_biome_shares(shares: &[u32; 4], enabled: &[bool; 4]) -> [u32; 4] {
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

/// Desert share with no water at all.
pub const DESERT_SHARE_MAX: u32 = 50;

/// Cuts the desert down to `cap` percent and hands the excess to the other
/// enabled biomes. A desert on its own brings the grassland in.
pub fn limit_desert_share(shares: &mut [u32; 4], biomes: &mut [bool; 4], cap: u32) {
    if !biomes[3] || shares[3] <= cap {
        return;
    }
    if !(0..SNOW_BIOME).any(|index| biomes[index]) {
        biomes[0] = true;
    }
    let others: Vec<usize> = (0..SNOW_BIOME).filter(|index| biomes[*index]).collect();
    let rest = distribute_with_minimum(
        i64::from(100 - cap),
        &others
            .iter()
            .map(|index| shares[*index])
            .collect::<Vec<_>>(),
    );
    let mut next = shares_from(&others, rest);
    next[3] = cap;
    *shares = next;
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
    shares: &[u32; 4],
    enabled: &[bool; 4],
    changed: usize,
    value: u32,
) -> [u32; 4] {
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

pub fn toggle_biome_share(shares: &[u32; 4], enabled: &[bool; 4], toggled: usize) -> [u32; 4] {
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

pub fn clamp_biomes(biomes: &[bool; 4], radius: f64) -> [bool; 4] {
    let slots = max_biome_slots(radius);
    let mut next = *biomes;
    let mut kept = 0;
    for (index, enabled) in next.iter_mut().enumerate() {
        if index != SNOW_BIOME && *enabled {
            if kept >= slots {
                *enabled = false;
            } else {
                kept += 1;
            }
        }
    }
    if enabled_indices(&next).is_empty() {
        next[0] = true;
    }
    next[SNOW_BIOME] = true;
    next
}
