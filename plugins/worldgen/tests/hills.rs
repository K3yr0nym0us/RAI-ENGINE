//! Colinas: prefieren desierto/llanura y evitan ríos, lagos y montañas.

use glam::Vec2;

use rai_worldgen::biomes::{Biome, BiomeMap};
use rai_worldgen::config::{BiomeShares, FeatureConfig, WorldGenConfig};
use rai_worldgen::field::HeightField;
use rai_worldgen::planner::{FeatureKind, FeaturePlan, RiverPath, Site};
use rai_worldgen::scale::fit_config_to_world;

/// Alcance máximo conservador de la cima plana de una colina:
/// `FOOTPRINT_REACH * HILL_TOP`.
const CROWN_MAX: f32 = 1.55 * 0.38;
/// Corredor del río usado por el planificador (`relief` + margen).
const RIVER_BAND: f32 = 2.6;
const RIVER_PAD: f32 = 2.0;

fn full_config(seed: u32, side: f32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = side;
    config.bounds.length = side;
    config.bounds.height = 128.0;
    config.mountains.base = FeatureConfig {
        enabled: true,
        max_count: 8,
        min_size: 60.0,
        max_size: 140.0,
        min_separation: 120.0,
    };
    config.hills.base = FeatureConfig {
        enabled: true,
        max_count: 20,
        min_size: 16.0,
        max_size: 32.0,
        min_separation: 40.0,
    };
    config.plains.base = FeatureConfig {
        enabled: true,
        max_count: 6,
        min_size: 60.0,
        max_size: 120.0,
        min_separation: 80.0,
    };
    config.lakes.base = FeatureConfig {
        enabled: true,
        max_count: 3,
        min_size: 16.0,
        max_size: 40.0,
        min_separation: 120.0,
    };
    config.rivers.enabled = true;
    config.rivers.max_count = 3;
    config.caves.enabled = false;
    config
}

fn river_distance(river: &RiverPath, point: Vec2) -> f32 {
    if river.points.is_empty() {
        return f32::INFINITY;
    }
    if river.points.len() == 1 {
        return (river.points[0].0 - point).length();
    }
    river
        .points
        .windows(2)
        .fold(f32::MAX, |least, pair| {
            let (a, ab) = (pair[0].0, pair[1].0 - pair[0].0);
            let len2 = ab.length_squared();
            let t = if len2 <= f32::EPSILON {
                0.0
            } else {
                ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
            };
            least.min((point - (a + ab * t)).length())
        })
}

fn hills(plan: &FeaturePlan) -> impl Iterator<Item = &Site> {
    plan.sites
        .iter()
        .filter(|site| site.kind == FeatureKind::Hill)
}

#[test]
fn hills_avoid_rivers_lakes_and_mountains() {
    let mut total = 0usize;
    for side in [256.0f32, 512.0] {
        for seed in [3u32, 7, 42, 555, 91_234] {
            let mut config = full_config(seed, side);
            config.biomes.snow = false;
            config.biomes.shares = Some(BiomeShares {
                grassland: 30,
                forest: 30,
                desert: 40,
                snow: 0,
            });
            fit_config_to_world(&mut config);
            let base = HeightField::new(&config);
            let plan = FeaturePlan::generate(&config, &base);
            for hill in hills(&plan) {
                total += 1;
                let crown = hill.radius * CROWN_MAX;
                for mountain in plan
                    .sites
                    .iter()
                    .filter(|site| site.kind == FeatureKind::Mountain)
                {
                    let d = hill.pos.distance(mountain.pos);
                    assert!(
                        d + 0.01 >= mountain.footprint_reach() + crown,
                        "lado {side}, semilla {seed}: colina {hill:?} toca la falda de {mountain:?} ({d} m)"
                    );
                }
                for lake in plan
                    .sites
                    .iter()
                    .filter(|site| site.kind == FeatureKind::Lake)
                {
                    let d = hill.pos.distance(lake.pos);
                    assert!(
                        d + 0.01 >= lake.footprint_reach() + crown,
                        "lado {side}, semilla {seed}: colina {hill:?} toca el lago {lake:?} ({d} m)"
                    );
                }
                for river in &plan.rivers {
                    let corridor = river.width * RIVER_BAND + RIVER_PAD;
                    let d = river_distance(river, hill.pos);
                    assert!(
                        d + 0.02 >= corridor + crown,
                        "lado {side}, semilla {seed}: colina {hill:?} pisa el corredor del río ({d} m, corredor {corridor})"
                    );
                }
            }
        }
    }
    assert!(total > 0, "los mundos de prueba deben generar colinas");
}

#[test]
fn hills_prefer_desert_and_plains() {
    let mut hill_hits = 0usize;
    let mut hill_total = 0usize;
    let mut world_hits = 0usize;
    let mut world_total = 0usize;
    for (side, with_shares) in [
        (256.0f32, true),
        (512.0f32, true),
        (256.0f32, false),
        (512.0f32, false),
    ] {
        for seed in 1..=8u32 {
            let mut config = full_config(seed, side);
            config.mountains.base.enabled = false;
            config.lakes.base.enabled = false;
            config.rivers.enabled = false;
            config.biomes.snow = false;
            if with_shares {
                config.biomes.shares = Some(BiomeShares {
                    grassland: 25,
                    forest: 25,
                    desert: 50,
                    snow: 0,
                });
            } else {
                config.biomes.shares = None;
                config.biomes.desert = true;
                config.biomes.grassland = true;
                config.biomes.forest = true;
            }
            fit_config_to_world(&mut config);
            let base = HeightField::new(&config);
            let plan = FeaturePlan::generate(&config, &base);
            let biomes = BiomeMap::new(&config);
            let plains: Vec<Site> = plan
                .sites
                .iter()
                .copied()
                .filter(|site| site.kind == FeatureKind::Plain)
                .collect();
            let preferred = |x: f32, z: f32, y: f32| -> bool {
                biomes.biome_at(x, z, y) == Biome::Desert
                    || plains
                        .iter()
                        .any(|plain| plain.norm_dist(x, z) < 1.0)
            };
            let margin = 24.0f32.min(side * 0.25);
            let span = side - 2.0 * margin;
            let samples = 32;
            for iz in 0..samples {
                for ix in 0..samples {
                    let x = margin + (ix as f32 + 0.5) / samples as f32 * span;
                    let z = margin + (iz as f32 + 0.5) / samples as f32 * span;
                    let y = base.height_at(x, z);
                    world_total += 1;
                    if preferred(x, z, y) {
                        world_hits += 1;
                    }
                }
            }
            for hill in hills(&plan) {
                hill_total += 1;
                let x = hill.pos.x;
                let z = hill.pos.y;
                let y = base.height_at(x, z) + hill.value;
                if preferred(x, z, y) {
                    hill_hits += 1;
                }
            }
        }
    }
    assert!(hill_total >= 20, "muestras de colinas insuficientes: {hill_total}");
    let hill_rate = hill_hits as f32 / hill_total as f32;
    let world_rate = world_hits as f32 / world_total as f32;
    assert!(world_rate > 0.05, "el mundo de prueba debe tener terreno preferido");
    assert!(
        hill_rate > world_rate + 0.12,
        "las colinas prefieren desierto/llanura: colinas {hill_rate:.2}, mundo {world_rate:.2}"
    );
}
