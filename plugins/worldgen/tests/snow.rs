//! La nieve corona todas las montañas y, en los mundos gigantes, las rodea.

use glam::Vec2;

use rai_worldgen::biomes::{Biome, BiomeMap, GIANT_WORLD_M, snow_apron_m};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::{FeatureKind, Site};
use rai_worldgen::splat::SplatContext;
use rai_worldgen::water::generate_water;

const SEEDS: std::ops::Range<u32> = 1..5;

/// Mundo de `side` metros; la nieve va apagada como en proyectos antiguos.
fn config(seed: u32, side: f32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = side;
    config.bounds.length = side;
    config.bounds.height = 128.0;
    config.biomes.snow = false;
    config.caves.enabled = false;
    config
}

fn mountains(field: &DensityField) -> Vec<Site> {
    field
        .plan()
        .sites
        .iter()
        .filter(|site| site.kind == FeatureKind::Mountain)
        .copied()
        .collect()
}

/// Metros del centro al pie de la montaña en la dirección `out`.
fn foot(site: &Site, out: Vec2) -> f32 {
    let (mut low, mut high) = (0.0, site.radius);
    for _ in 0..24 {
        let mid = (low + high) * 0.5;
        let p = site.pos + out * mid;
        if site.norm_dist(p.x, p.y) < 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

fn ray(k: u32) -> Vec2 {
    Vec2::from_angle(k as f32 / 32.0 * std::f32::consts::TAU)
}

#[test]
fn every_summit_is_snowy_even_with_snow_turned_off() {
    for side in [64.0, 256.0, 500.0, 1000.0, 2000.0] {
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let map = BiomeMap::for_field(&config, &field);
            let peaks = mountains(&field);
            assert!(!peaks.is_empty(), "lado {side}, semilla {seed}");
            for site in peaks {
                assert_eq!(
                    map.biome_at(site.pos.x, site.pos.y, 0.0),
                    Biome::Snow,
                    "lado {side}, semilla {seed}: cima sin nieve en {}",
                    site.pos
                );
            }
        }
    }
}

#[test]
fn smaller_worlds_have_no_snow_at_the_foot() {
    for side in [256.0, 500.0, 999.0] {
        assert_eq!(snow_apron_m(side), 0.0);
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let map = BiomeMap::for_field(&config, &field);
            let peaks = mountains(&field);
            for site in &peaks {
                let others: Vec<_> = peaks.iter().filter(|other| other.pos != site.pos).collect();
                for k in 0..32 {
                    for out in [foot(site, ray(k)) * 0.97, site.radius * 1.2] {
                        let p = site.pos + ray(k) * out;
                        // Otra montaña con base ancha puede llegar hasta aquí.
                        if others
                            .iter()
                            .any(|other| other.pos.distance(p) < other.radius * 1.01)
                        {
                            continue;
                        }
                        assert_ne!(map.biome_at(p.x, p.y, 0.0), Biome::Snow, "lado {side}: {p}");
                    }
                }
            }
        }
    }
}

#[test]
fn giant_worlds_surround_mountains_with_irregular_snow() {
    assert_eq!(snow_apron_m(GIANT_WORLD_M), 15.0);
    assert_eq!(snow_apron_m(1500.0), 37.5);
    assert_eq!(snow_apron_m(2000.0), 60.0);
    for side in [1000.0, 2000.0] {
        let apron = snow_apron_m(side);
        for seed in SEEDS {
            let mut config = config(seed, side);
            // One mountain: with six wide overlapping bases the snow of a
            // neighbour covers the whole ray and hides this mountain's edge.
            config.mountains.base.max_count = 1;
            let field = DensityField::new(&config);
            let map = BiomeMap::for_field(&config, &field);
            let grade = field.base_heightfield().land_grade();
            let snowy = |p: Vec2| map.biome_at(p.x, p.y, 0.0) == Biome::Snow;
            for site in mountains(&field) {
                let (mut least, mut most, mut checked) = (f32::MAX, 0.0f32, 0u32);
                for k in 0..32 {
                    let at = foot(&site, ray(k));
                    let p = site.pos + ray(k) * (at + 2.0);
                    // La nieve nunca entra en la zona del desierto: solo se mide
                    // el faldón desde la mitad alta.
                    if grade.along(p) < 0.60 {
                        continue;
                    }
                    assert!(
                        snowy(p),
                        "lado {side}, semilla {seed}: pie sin nieve en {p}"
                    );
                    let mut past = 2.0;
                    while past < apron * 2.0
                        && grade.along(site.pos + ray(k) * (at + past)) >= 0.60
                        && snowy(site.pos + ray(k) * (at + past))
                    {
                        past += 0.5;
                    }
                    least = least.min(past);
                    most = most.max(past);
                    checked += 1;
                }
                assert!(checked >= 8, "lado {side}, semilla {seed}: {checked} rayos");
                assert!(
                    most - least > apron * 0.15,
                    "lado {side}, semilla {seed}: borde regular ({least}..{most})"
                );
            }
        }
    }
}

#[test]
fn snow_never_covers_water_nor_reaches_the_desert() {
    for seed in 1..3 {
        let config = config(seed, 1000.0);
        let field = DensityField::new(&config);
        let water = generate_water(&field, &config);
        let map = BiomeMap::for_field(&config, &field);
        let ctx = SplatContext::new(&field, &map, config.bounds.height, 1.0).with_water(&water);
        for column in water.columns.iter().step_by(11) {
            let p = Vec2::new(column.x as f32 + 0.5, column.z as f32 + 0.5) * water.cell_size;
            let weights = ctx.weights_at(p.x, p.y, field.height_at(p.x, p.y));
            assert_eq!(
                weights.snow, 0,
                "semilla {seed}: nieve sobre el agua en {p}"
            );
        }
        let grade = field.base_heightfield().land_grade();
        for i in 0..200 * 200 {
            let p = Vec2::new((i % 200) as f32 + 0.5, (i / 200) as f32 + 0.5) * 5.0;
            if map.biome_at(p.x, p.y, 0.0) == Biome::Snow {
                assert!(grade.along(p) > 0.50, "semilla {seed}: nieve abajo en {p}");
            }
        }
    }
}

#[test]
fn summits_are_painted_white_however_steep() {
    for side in [64.0, 256.0, 464.0, 1000.0] {
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let map = BiomeMap::for_field(&config, &field);
            let ctx = SplatContext::new(&field, &map, config.bounds.height, 1.0);
            for site in mountains(&field) {
                for k in 0..8 {
                    let p = site.pos + ray(k * 4) * site.radius * 0.2;
                    let w = ctx.weights_at(p.x, p.y, field.height_at(p.x, p.y));
                    assert!(
                        w.snow > 200 && w.rock < 40,
                        "lado {side}, semilla {seed}: cima gris en {p} ({w:?})"
                    );
                }
            }
        }
    }
}
