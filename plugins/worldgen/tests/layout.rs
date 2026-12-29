//! Las montañas y ríos pedidos aparecen todos, y el reparto cambia con la
//! semilla y el tamaño.

use glam::Vec2;

use rai_plugin_api::worldgen_limits::{WorldFeature, feature_cap};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::HeightField;
use rai_worldgen::planner::{FeatureKind, FeaturePlan, Site};

const SEEDS: std::ops::Range<u32> = 1..9;

/// Mundo visible de `side` metros con su margen, como lo pide el engine.
fn config(seed: u32, side: f32, mountains: u32, rivers: u32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    // El área generada no pasa de 2000 m.
    let total = (side * 3.0).min(2000.0);
    config.bounds.width = total;
    config.bounds.length = total;
    config.bounds.height = 128.0;
    config.bounds.visible_width = side;
    config.bounds.visible_length = side;
    config.bounds.visible_offset_x = (total - side) * 0.5;
    config.bounds.visible_offset_z = (total - side) * 0.5;
    config.mountains.base.max_count = mountains;
    config.rivers.max_count = rivers;
    config.caves.enabled = false;
    config
}

fn plan(config: &WorldGenConfig) -> FeaturePlan {
    FeaturePlan::generate(config, &HeightField::new(config))
}

fn mountains(plan: &FeaturePlan) -> Vec<Site> {
    plan.sites
        .iter()
        .filter(|site| site.kind == FeatureKind::Mountain)
        .copied()
        .collect()
}

/// Cimas en fracciones del mundo visible.
fn layout(seed: u32, side: f32, count: u32) -> Vec<Vec2> {
    let config = config(seed, side, count, 1);
    let offset = Vec2::splat(config.bounds.visible_offset_x);
    mountains(&plan(&config))
        .iter()
        .map(|site| (site.pos - offset) / side)
        .collect()
}

/// Lo más lejos que queda una cima de `a` de cualquiera de `b`.
fn difference(a: &[Vec2], b: &[Vec2]) -> f32 {
    a.iter()
        .map(|p| b.iter().fold(f32::MAX, |n, q| n.min(p.distance(*q))))
        .fold(0.0, f32::max)
}

#[test]
fn every_requested_mountain_and_river_is_planned() {
    for side in [128.0, 256.0, 512.0, 2000.0] {
        for (mountains_asked, rivers_asked) in [(1, 1), (2, 2), (4, 2), (12, 3)] {
            let peaks = mountains_asked.min(feature_cap(WorldFeature::Mountains, side));
            let streams = rivers_asked.min(feature_cap(WorldFeature::Rivers, side));
            for seed in SEEDS {
                let plan = plan(&config(seed, side, mountains_asked, rivers_asked));
                let case = format!("lado {side}, semilla {seed}");
                assert_eq!(mountains(&plan).len(), peaks as usize, "{case}: montañas");
                assert_eq!(plan.rivers.len(), streams as usize, "{case}: ríos");
            }
        }
    }
}

#[test]
fn heights_differ_between_mountains() {
    for side in [256.0, 512.0] {
        for seed in SEEDS {
            let peaks = mountains(&plan(&config(seed, side, 4, 1)));
            let low = peaks.iter().fold(f32::MAX, |n, s| n.min(s.value));
            let high = peaks.iter().fold(0.0f32, |n, s| n.max(s.value));
            assert!(
                high - low > 2.0,
                "lado {side}, semilla {seed}: {low}..{high} m"
            );
        }
    }
}

#[test]
fn orientation_river_entry_and_spread_vary_with_seed() {
    for side in [128.0, 256.0, 512.0] {
        let mut highs: Vec<Vec2> = Vec::new();
        let mut walls: Vec<i32> = Vec::new();
        let (mut narrowest, mut widest) = (f32::MAX, 0.0f32);
        for seed in 1..25 {
            let config = config(seed, side, 4, 1);
            let grade = HeightField::new(&config).land_grade();
            let high = grade.high_dir();
            let across = high.perp();
            let plan = plan(&config);
            if !highs.contains(&high) {
                highs.push(high);
            }
            // Pared de entrada respecto a la rampa: arriba, izquierda o derecha.
            let source = plan.rivers[0].points[0].0;
            let center = Vec2::splat(config.bounds.visible_offset_x + side * 0.5);
            let wall = if grade.along(source) > 0.95 {
                0
            } else if (source - center).dot(across) > 0.0 {
                1
            } else {
                -1
            };
            if !walls.contains(&wall) {
                walls.push(wall);
            }
            let peaks = mountains(&plan);
            if peaks.len() > 1 {
                let places: Vec<f32> = peaks.iter().map(|s| s.pos.dot(across) / side).collect();
                let low = places.iter().copied().fold(f32::MAX, f32::min);
                let top = places.iter().copied().fold(f32::MIN, f32::max);
                narrowest = narrowest.min(top - low);
                widest = widest.max(top - low);
            }
        }
        assert_eq!(highs.len(), 4, "lado {side}: rampas {highs:?}");
        assert_eq!(walls.len(), 3, "lado {side}: entradas {walls:?}");
        if widest > 0.0 {
            assert!(
                widest - narrowest > 0.3,
                "lado {side}: reparto siempre igual ({narrowest}..{widest})"
            );
        }
    }
}

#[test]
fn placement_changes_with_seed_and_size() {
    for count in [2, 4] {
        for seed in SEEDS {
            let here = layout(seed, 512.0, count);
            let next = layout(seed + 100, 512.0, count);
            assert!(
                difference(&here, &next) > 0.03,
                "semilla {seed}: mismo reparto"
            );
            let bigger = layout(seed, 1024.0, count);
            assert!(
                difference(&here, &bigger) > 0.03,
                "semilla {seed}: mismo reparto a otro tamaño"
            );
        }
    }
}
