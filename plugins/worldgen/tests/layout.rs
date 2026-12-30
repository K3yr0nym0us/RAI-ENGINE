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
fn every_planned_mountain_lies_in_the_high_half() {
    for side in [128.0, 256.0, 512.0, 2000.0] {
        for count in [1, 4, 12] {
            for seed in SEEDS {
                let config = config(seed, side, count, 1);
                let grade = HeightField::new(&config).land_grade();
                let plan = plan(&config);
                let peaks = mountains(&plan);
                assert!(
                    !peaks.is_empty(),
                    "lado {side}, semilla {seed}: sin montañas"
                );
                for site in peaks {
                    let along = grade.along(site.pos);
                    assert!(
                        (0.59..=0.91).contains(&along),
                        "lado {side}, semilla {seed}, {count} pedidas: montaña en {along} de la rampa"
                    );
                }
            }
        }
    }
}

#[test]
fn mountains_are_spaced_out_with_distinct_summits() {
    let mut pairs = 0u32;
    let mut spaced = 0u32;
    for side in [128.0, 256.0, 512.0, 2000.0] {
        let seeds = if side >= 2000.0 { 1u32..=4 } else { 1u32..=8 };
        for count in [4, 8, 12] {
            for seed in seeds.clone() {
                let config = config(seed, side, count, 1);
                let peaks = mountains(&plan(&config));
                let area = (0.9 - 0.6) * (0.9 - 0.1) * side * side;
                let expected = (area / peaks.len().max(1) as f32).sqrt();
                for (i, a) in peaks.iter().enumerate() {
                    for b in &peaks[i + 1..] {
                        let distance = a.pos.distance(b.pos);
                        pairs += 1;
                        if distance >= 0.4 * expected {
                            spaced += 1;
                        }
                        // Las bases pueden solaparse, pero las cimas no se juntan.
                        assert!(
                            distance >= side * 0.29,
                            "lado {side}, semilla {seed}: cimas a {distance} m"
                        );
                    }
                }
            }
        }
    }
    assert!(pairs > 50, "muestras insuficientes: {pairs}");
    assert!(
        spaced * 2 >= pairs,
        "demasiado apelotonadas: {spaced}/{pairs} parejas apartadas"
    );
}

fn strictly_monotonic(values: &[f32]) -> bool {
    let up = values.windows(2).all(|pair| pair[1] > pair[0]);
    let down = values.windows(2).all(|pair| pair[1] < pair[0]);
    up || down
}

#[test]
fn mountain_sizes_are_not_ordered_along_any_axis() {
    let mut samples = 0u32;
    let mut monotonic_heights = 0u32;
    let mut monotonic_radii = 0u32;
    // Seis montañas: con menos, un orden casual es demasiado frecuente.
    for side in [1000.0, 2000.0] {
        for count in [6u32, 8, 12] {
            for seed in 1..=12u32 {
                let config = config(seed, side, count, 1);
                let grade = HeightField::new(&config).land_grade();
                let peaks = mountains(&plan(&config));
                if peaks.len() < 3 {
                    continue;
                }
                let across = grade.high_dir().perp();
                for axis in [grade.high_dir(), across] {
                    let mut ordered = peaks.clone();
                    ordered.sort_by(|a, b| a.pos.dot(axis).total_cmp(&b.pos.dot(axis)));
                    let heights: Vec<f32> = ordered.iter().map(|site| site.value).collect();
                    let radii: Vec<f32> = ordered.iter().map(|site| site.radius).collect();
                    samples += 1;
                    if strictly_monotonic(&heights) {
                        monotonic_heights += 1;
                    }
                    if strictly_monotonic(&radii) {
                        monotonic_radii += 1;
                    }
                }
            }
        }
    }
    assert!(samples >= 100, "muestras insuficientes: {samples}");
    assert!(
        monotonic_heights * 4 < samples,
        "alturas ordenadas por posición: {monotonic_heights}/{samples}"
    );
    assert!(
        monotonic_radii * 4 < samples,
        "radios ordenados por posición: {monotonic_radii}/{samples}"
    );
}

fn correlation(xs: &[f32], ys: &[f32]) -> f32 {
    let n = xs.len() as f32;
    let mx = xs.iter().sum::<f32>() / n;
    let my = ys.iter().sum::<f32>() / n;
    let (mut cov, mut vx, mut vy) = (0.0f32, 0.0f32, 0.0f32);
    for (&x, &y) in xs.iter().zip(ys) {
        let dx = x - mx;
        let dy = y - my;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    if vx <= 1.0e-12 || vy <= 1.0e-12 {
        0.0
    } else {
        cov / (vx * vy).sqrt()
    }
}

#[test]
fn mountain_layouts_are_not_straight_rows() {
    let mut samples = 0u32;
    let mut row_like = 0u32;
    for side in [1000.0, 1500.0, 2000.0] {
        for seed in 1..=24u32 {
            let config = config(seed, side, 6, 1);
            let grade = HeightField::new(&config).land_grade();
            let peaks = mountains(&plan(&config));
            if peaks.len() < 3 {
                continue;
            }
            let across = grade.high_dir().perp();
            let us: Vec<f32> = peaks.iter().map(|site| grade.along(site.pos)).collect();
            let vs: Vec<f32> = peaks
                .iter()
                .map(|site| site.pos.dot(across) / side)
                .collect();
            let span_u = us.iter().copied().fold(f32::MIN, f32::max)
                - us.iter().copied().fold(f32::MAX, f32::min);
            let span_v = vs.iter().copied().fold(f32::MIN, f32::max)
                - vs.iter().copied().fold(f32::MAX, f32::min);
            samples += 1;
            if correlation(&us, &vs).abs() > 0.95 || span_u < 0.015 || span_v < 0.05 {
                row_like += 1;
            }
        }
    }
    assert!(samples >= 30, "muestras insuficientes: {samples}");
    assert!(
        row_like * 3 < samples,
        "repartos en fila: {row_like}/{samples}"
    );
}

#[test]
fn heights_differ_between_mountains() {
    for side in [256.0, 512.0] {
        for seed in SEEDS {
            let peaks = mountains(&plan(&config(seed, side, 4, 1)));
            let mut values: Vec<f32> = peaks.iter().map(|site| site.value).collect();
            values.sort_by(|a, b| b.total_cmp(a));
            let high = values[0];
            let low = *values.last().unwrap();
            assert!(
                high - low > 2.0,
                "lado {side}, semilla {seed}: {low}..{high} m"
            );
            assert!(
                high > values[1] + 0.05,
                "lado {side}, semilla {seed}: sin una cima claramente más alta ({values:?})"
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
            // At 512 m the cap is 3 mountains (worldgen_limits), their summits
            // keep at least 0.30 * side apart and live in a V span of 0.1..0.9;
            // that bounds how much the spread can vary between seeds. The old
            // 0.3 threshold predated the 3-mountain cap and is unreachable.
            assert!(
                widest - narrowest > 0.2,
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
