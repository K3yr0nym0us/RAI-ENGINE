//! Reglas de diseño del mundo (`AGENTS.md`), en varias semillas y tamaños.

use glam::Vec2;

use rai_worldgen::biomes::{Biome, BiomeMap};
use rai_worldgen::config::{BiomeShares, WorldGenConfig, plains_height};
use rai_worldgen::field::{DensityField, HeightField};
use rai_worldgen::planner::{FeatureKind, FeaturePlan, RiverPath, Site};
use rai_worldgen::scale::{desert_limited, fit_config_to_world, world_radius};
use rai_worldgen::splat::SplatContext;
use rai_worldgen::water::generate_water;

const SEEDS: std::ops::Range<u32> = 1..6;
const SIZES: [f32; 6] = [30.0, 64.0, 256.0, 500.0, 1000.0, 2000.0];

fn config(seed: u32, side: f32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = side;
    config.bounds.length = side;
    config.bounds.height = 128.0;
    config
}

/// Solo montañas sobre el suelo base, pidiendo muchas y enormes.
fn only_mountains(seed: u32, side: f32) -> WorldGenConfig {
    let mut config = config(seed, side);
    config.mountains.base.max_count = 50;
    config.mountains.base.min_size = 200.0;
    config.mountains.base.max_size = 400.0;
    config.mountains.base.min_separation = 0.0;
    config.hills.base.enabled = false;
    config.plains.base.enabled = false;
    config.lakes.base.enabled = false;
    config.rivers.enabled = false;
    config.caves.enabled = false;
    config.terrain.relief = 0.0;
    config.terrain.erosion = 0.0;
    config
}

fn plan(config: &WorldGenConfig) -> FeaturePlan {
    FeaturePlan::generate(config, &HeightField::new(config))
}

fn of_kind(plan: &FeaturePlan, kind: FeatureKind) -> Vec<Site> {
    plan.sites
        .iter()
        .filter(|site| site.kind == kind)
        .copied()
        .collect()
}

/// Ancho del agua de un río en anchos de río: `RIVER_WATER_BAND` in `biomes.rs`.
const RIVER_WATER_BAND: f32 = 1.3;

fn river_distance(river: &RiverPath, point: Vec2) -> f32 {
    let mut best = f32::MAX;
    for pair in river.points.windows(2) {
        let a = pair[0].0;
        let ab = pair[1].0 - a;
        let len2 = ab.length_squared();
        let t = if len2 <= f32::EPSILON {
            0.0
        } else {
            ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
        };
        best = best.min((a + ab * t - point).length());
    }
    best
}

/// `is_usable_ground` in `biomes.rs`: visible disk minus mountain footprints
/// and water (lakes, rivers and cave pools), as rule 11 defines it.
fn usable_ground(config: &WorldGenConfig, field: &DensityField, x: f32, z: f32) -> bool {
    let radius = world_radius(&config.bounds);
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    if (x - cx).hypot(z - cz) > radius {
        return false;
    }
    let plan = field.plan();
    if plan
        .sites
        .iter()
        .any(|site| site.kind == FeatureKind::Mountain && site.norm_dist(x, z) < 1.0)
    {
        return false;
    }
    if plan
        .sites
        .iter()
        .any(|site| site.kind == FeatureKind::Lake && site.norm_dist(x, z) < 1.0)
    {
        return false;
    }
    let point = Vec2::new(x, z);
    if plan
        .rivers
        .iter()
        .any(|river| river_distance(river, point) < river.width * RIVER_WATER_BAND)
    {
        return false;
    }
    !plan
        .caves
        .iter()
        .flat_map(|cave| &cave.walk.pools)
        .any(|pool| point.distance(Vec2::new(pool.center.x, pool.center.z)) < pool.radius)
}

/// Desert share of usable ground, on the same 96x96 grid as
/// `BiomeMap::measure_desert`.
fn usable_desert_share(config: &WorldGenConfig, field: &DensityField, map: &BiomeMap) -> f32 {
    const SAMPLES: u32 = 96;
    let radius = world_radius(&config.bounds);
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    let step = radius * 2.0 / SAMPLES as f32;
    let (mut total, mut desert) = (0u32, 0u32);
    for iz in 0..SAMPLES {
        for ix in 0..SAMPLES {
            let x = cx - radius + (ix as f32 + 0.5) * step;
            let z = cz - radius + (iz as f32 + 0.5) * step;
            if !usable_ground(config, field, x, z) {
                continue;
            }
            total += 1;
            if map.biome_at(x, z, plains_height()) == Biome::Desert {
                desert += 1;
            }
        }
    }
    desert as f32 / total.max(1) as f32
}

#[test]
fn mountain_count_follows_the_visible_side() {
    for (side, most) in [(64.0, 1), (256.0, 2), (500.0, 3), (1000.0, 6), (2000.0, 6)] {
        for seed in SEEDS {
            // Con y sin margen de crecimiento alrededor del mundo visible.
            for total in [side, (side * 3.0_f32).min(2000.0)] {
                let mut config = only_mountains(seed, total);
                config.bounds.visible_width = side;
                config.bounds.visible_length = side;
                config.bounds.visible_offset_x = (total - side) * 0.5;
                config.bounds.visible_offset_z = (total - side) * 0.5;
                let peaks = of_kind(&plan(&config), FeatureKind::Mountain);
                assert_eq!(peaks.len(), most, "lado {side}/{total}, semilla {seed}");
            }
        }
    }
}

#[test]
fn mountains_sit_farther_apart_in_larger_worlds() {
    for side in SIZES {
        for seed in 1..25 {
            let peaks = of_kind(&plan(&only_mountains(seed, side)), FeatureKind::Mountain);
            for (i, a) in peaks.iter().enumerate() {
                for b in &peaks[i + 1..] {
                    let apart = a.pos.distance(b.pos);
                    assert!(
                        apart >= side * 0.29,
                        "lado {side}, semilla {seed}: cimas a {apart} m"
                    );
                }
            }
        }
    }
}

#[test]
fn mountain_bases_are_close_to_sixty_percent_of_the_world() {
    for side in SIZES {
        for seed in SEEDS {
            let field = DensityField::new(&only_mountains(seed, side));
            let ground = field.base_heightfield();
            let peaks = of_kind(field.plan(), FeatureKind::Mountain);
            assert!(!peaks.is_empty(), "lado {side}, semilla {seed}");
            for site in &peaks {
                assert!(site.radius <= side * 0.30 + 1.0e-3);
                assert!(
                    site.radius >= side * 0.255,
                    "lado {side}: cerro de {}",
                    site.radius
                );
                // Entre el tope de ancho y la siguiente montaña no hay relieve.
                for ray in 0..64 {
                    let out = Vec2::from_angle(ray as f32 / 64.0 * std::f32::consts::TAU);
                    for share in [0.3005, 0.33, 0.38] {
                        let p = site.pos + out * side * share;
                        let other_foot = peaks
                            .iter()
                            .any(|o| o.pos != site.pos && o.pos.distance(p) < o.radius);
                        if other_foot || p.min_element() < 0.0 || p.max_element() > side {
                            continue;
                        }
                        let lift = field.height_at(p.x, p.y) - ground.height_at(p.x, p.y);
                        assert!(
                            lift.abs() < 0.05,
                            "lado {side}, semilla {seed}: {lift} m a {share} del ancho"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_mountain_has_its_own_shape() {
    for side in [500.0, 1000.0, 2000.0] {
        for seed in SEEDS {
            let field = DensityField::new(&only_mountains(seed, side));
            let ground = field.base_heightfield();
            let signatures: Vec<Vec<f32>> = of_kind(field.plan(), FeatureKind::Mountain)
                .iter()
                .map(|site| {
                    (0..96)
                        .map(|i| {
                            let out =
                                Vec2::from_angle((i % 32) as f32 / 32.0 * std::f32::consts::TAU);
                            let p = site.pos + out * site.radius * (0.25 + 0.2 * (i / 32) as f32);
                            (field.height_at(p.x, p.y) - ground.height_at(p.x, p.y)) / site.value
                        })
                        .collect()
                })
                .collect();
            for (i, a) in signatures.iter().enumerate() {
                for b in &signatures[i + 1..] {
                    let most = a
                        .iter()
                        .zip(b)
                        .fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
                    assert!(most > 0.1, "lado {side}, semilla {seed}: gemelas ({most})");
                }
            }
        }
    }
}

#[test]
fn hills_keep_their_distance_from_water_and_mountains() {
    let mut total = 0;
    for side in [256.0, 500.0, 1000.0, 2000.0] {
        let clearance = (side * 0.04_f32).clamp(6.0, 60.0);
        for seed in SEEDS {
            let mut config = config(seed, side);
            config.hills.base.max_count = 20;
            let plan = plan(&config);
            for hill in of_kind(&plan, FeatureKind::Hill) {
                total += 1;
                let reach = hill.footprint_reach() + clearance - 0.01;
                for other in &plan.sites {
                    if matches!(other.kind, FeatureKind::Mountain | FeatureKind::Lake) {
                        assert!(
                            hill.pos.distance(other.pos) >= other.footprint_reach() + reach,
                            "lado {side}, semilla {seed}: {hill:?} cerca de {other:?}"
                        );
                    }
                }
                for river in &plan.rivers {
                    for pair in river.points.windows(2) {
                        let (a, ab) = (pair[0].0, pair[1].0 - pair[0].0);
                        let t = ((hill.pos - a).dot(ab) / ab.length_squared().max(f32::EPSILON))
                            .clamp(0.0, 1.0);
                        let away = hill.pos.distance(a + ab * t);
                        assert!(
                            away >= river.width * 1.3 + reach,
                            "lado {side}, semilla {seed}: {hill:?} a {away} m del río"
                        );
                    }
                }
            }
        }
    }
    assert!(total > 0, "sin colinas que comprobar");
}

#[test]
fn rivers_start_high_end_low_and_never_run_level() {
    for side in [128.0, 256.0, 512.0, 1000.0] {
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side));
            let plan = field.plan();
            let grade = field.base_heightfield().land_grade();
            let edge = |p: Vec2| p.min_element().min(side - p.max_element()) <= 0.5;
            assert!(!plan.rivers.is_empty(), "lado {side}, semilla {seed}");
            for river in &plan.rivers {
                let source = river.points[0].0;
                let mouth = river.points[river.points.len() - 1].0;
                assert!(
                    edge(source) && grade.along(source) >= 0.5,
                    "lado {side}, semilla {seed}: nace en {source}"
                );
                let in_lake = plan.sites.iter().any(|site| {
                    site.kind == FeatureKind::Lake && site.norm_dist(mouth.x, mouth.y) < 1.0
                });
                assert!(
                    in_lake || (edge(mouth) && grade.along(mouth) <= 0.5),
                    "lado {side}, semilla {seed}: muere en {mouth}"
                );
                for pair in river.points.windows(2) {
                    assert!(
                        pair[1].1 < pair[0].1,
                        "lado {side}, semilla {seed}: {} → {}",
                        pair[0].1,
                        pair[1].1
                    );
                }
            }
        }
    }
}

#[test]
fn water_limits_the_desert_share() {
    for (rivers, lakes, most) in [(0, 0, 50), (1, 2, 37), (2, 4, 23), (3, 6, 10)] {
        let mut config = config(1, 500.0);
        config.rivers.max_count = rivers;
        config.lakes.base.max_count = lakes;
        config.biomes.shares = Some(BiomeShares {
            grassland: 10,
            forest: 10,
            desert: 80,
            snow: 0,
        });
        fit_config_to_world(&mut config);
        let shares = config.biomes.shares.expect("porcentajes");
        assert_eq!(u32::from(shares.desert), most);
        assert_eq!(
            u32::from(shares.grassland) + u32::from(shares.forest),
            100 - most
        );
    }
}

#[test]
fn rivers_and_lakes_grow_with_the_map_and_meander_more() {
    let measure = |side: f32| {
        let (mut width, mut lake, mut turns) = (0.0f32, 0.0f32, 0);
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            if seed == 1 {
                let water = generate_water(&field, &config);
                assert!(water.columns.len() < rai_plugin_api::WORLDGEN_WATER_MAX_COLUMNS);
            }
            // Cambios de sentido del giro a lo largo de cada río.
            for river in &field.plan().rivers {
                width = width.max(river.width);
                turns += river
                    .points
                    .windows(3)
                    .map(|w| (w[1].0 - w[0].0).perp_dot(w[2].0 - w[1].0))
                    .filter(|turn| turn.abs() > 0.5)
                    .collect::<Vec<_>>()
                    .windows(2)
                    .filter(|pair| pair[0].signum() != pair[1].signum())
                    .count();
            }
            lake = field
                .plan()
                .lakes
                .iter()
                .map(|l| l.radius)
                .fold(lake, f32::max);
        }
        (width, lake, turns)
    };
    let sides = [128.0, 256.0, 500.0, 1000.0, 2000.0];
    let measured = sides.map(measure);
    println!("(semiancho, lago mayor, giros): {measured:?}");
    for pair in measured.windows(2) {
        assert!(pair[1].0 > pair[0].0, "{measured:?}");
        assert!(pair[1].1 > pair[0].1, "{measured:?}");
    }
    assert!(measured[4].2 > measured[0].2, "{measured:?}");
}

#[test]
fn the_whole_water_basin_and_a_cell_around_it_are_mud() {
    for side in [128.0, 256.0, 500.0] {
        for seed in 1..4 {
            let mut config = config(seed, side);
            config.caves.enabled = false;
            fit_config_to_world(&mut config);
            let field = DensityField::new(&config);
            let water = generate_water(&field, &config);
            let biomes = BiomeMap::for_field(&config, &field);
            let ctx = SplatContext::new(
                &field,
                &biomes,
                config.bounds.height,
                config.resolution.voxel_size,
            )
            .with_water(&water);
            let mud = |p: Vec2| ctx.weights_at(p.x, p.y, field.height_at(p.x, p.y)).mud();
            let cell = water.cell_size;
            // Fondo, borde y un metro más allá de cada columna mojada.
            for column in water.columns.iter().step_by(7) {
                let p = Vec2::new(column.x as f32 + 0.5, column.z as f32 + 0.5) * cell;
                for out in [Vec2::ZERO, Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                    let q = p + out * (cell * 0.5 + 0.9);
                    let q = if out == Vec2::ZERO { p } else { q };
                    assert!(
                        mud(q) > 240,
                        "lado {side}, semilla {seed}: {q} ({})",
                        mud(q)
                    );
                }
            }
            // Muros del cauce a lo largo de todo el recorrido.
            for river in &field.plan().rivers {
                for pair in river.points.windows(2) {
                    let along = (pair[1].0 - pair[0].0).normalize_or_zero();
                    let across = Vec2::new(-along.y, along.x);
                    for reach in [-1.25, -0.8, 0.0, 0.8, 1.25] {
                        let p = pair[0].0 + across * river.width * reach;
                        if p.min_element() >= 0.0 && p.max_element() <= side {
                            assert!(mud(p) > 240, "lado {side}, semilla {seed}: muro en {p}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_dry_map_holds_the_full_half_of_desert() {
    for side in [128.0, 256.0, 500.0, 1000.0, 2000.0] {
        for seed in SEEDS {
            let mut config = config(seed, side);
            config.lakes.base.enabled = false;
            config.rivers.enabled = false;
            config.caves.enabled = false;
            config.biomes.forest = false;
            config.biomes.snow = false;
            config.biomes.shares = Some(BiomeShares {
                grassland: 50,
                forest: 0,
                desert: 50,
                snow: 0,
            });
            let field = DensityField::new(&config);
            let map = BiomeMap::for_field(&config, &field);
            let (mut desert, mut total) = (0u32, 0u32);
            for i in 0..96 * 96 {
                let p = Vec2::new((i % 96) as f32 + 0.5, (i / 96) as f32 + 0.5) * side / 96.0;
                if !usable_ground(&config, &field, p.x, p.y) {
                    continue;
                }
                total += 1;
                desert += u32::from(map.biome_at(p.x, p.y, plains_height()) == Biome::Desert);
            }
            assert!(total > 0, "lado {side}, semilla {seed}: sin suelo útil");
            let share = desert as f32 / total as f32;
            assert!(
                share >= 0.46,
                "lado {side}, semilla {seed}: desierto {:.1} % del suelo útil",
                share * 100.0
            );
        }
    }
}

#[test]
fn deserts_stay_low_and_report_the_cut() {
    for side in [30.0, 256.0, 512.0, 2000.0] {
        for seed in 1..4 {
            let mut config = config(seed, side);
            config.caves.enabled = side < 1000.0;
            config.biomes.shares = Some(BiomeShares {
                grassland: 30,
                forest: 10,
                desert: 60,
                snow: 0,
            });
            let field = DensityField::new(&config);
            // Sin agua en la configuración no hay tope de agua, pero el campo
            // conserva sus lagos y ríos: se descuentan del suelo útil (regla 11).
            config.rivers.enabled = false;
            config.lakes.base.enabled = false;
            let map = BiomeMap::for_field(&config, &field);
            let share = usable_desert_share(&config, &field, &map);
            let shares = desert_limited(&config).shares.expect("porcentajes");
            let ground =
                u32::from(shares.grassland) + u32::from(shares.forest) + u32::from(shares.desert);
            let requested = f32::from(shares.desert) / ground.max(1) as f32;
            // `DESERT_SHORTFALL_TOLERANCE` in `biomes.rs`.
            let tolerance = 0.03;
            let expected = share + tolerance < requested;
            assert_eq!(
                map.desert_shortfall().is_some(),
                expected,
                "lado {side}, semilla {seed}: desierto {:.1} % del suelo útil, pedido {:.1} %",
                share * 100.0,
                requested * 100.0
            );
            if let Some(shortfall) = map.desert_shortfall() {
                assert!(
                    (shortfall.requested - requested).abs() < 1.0e-3,
                    "lado {side}, semilla {seed}: pedido informado {} vs {requested}",
                    shortfall.requested
                );
                assert!(
                    (shortfall.actual - share).abs() < 1.0e-4,
                    "lado {side}, semilla {seed}: real informado {} vs {share}",
                    shortfall.actual
                );
            }
            let grade = field.base_heightfield().land_grade();
            for i in 0..80 * 80 {
                let p = Vec2::new((i % 80) as f32 + 0.5, (i / 80) as f32 + 0.5) * side / 80.0;
                if map.biome_at(p.x, p.y, field.height_at(p.x, p.y)) != Biome::Desert {
                    continue;
                }
                assert!(
                    grade.along(p) <= 0.57,
                    "lado {side}, semilla {seed}: desierto en {}",
                    grade.along(p)
                );
                for cave in &field.plan().caves {
                    for pool in &cave.walk.pools {
                        let center = Vec2::new(pool.center.x, pool.center.z);
                        assert!(
                            p.distance(center) > pool.radius,
                            "lado {side}, semilla {seed}: desierto sobre una poza"
                        );
                    }
                }
            }
        }
    }
}
