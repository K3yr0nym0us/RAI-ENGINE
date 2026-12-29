//! F5: biomas y splat mapping (pesos de material + albedo de preview).

use rai_worldgen::biomes::{Biome, BiomeMap};
use rai_worldgen::config::*;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::FeaturePlan;
use rai_worldgen::splat::{SPLAT_DIM, SplatContext, chunk_splat};

fn config_for_biomes() -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed: 555,
        ..WorldGenConfig::default()
    };
    config.bounds.width = 512.0;
    config.bounds.length = 512.0;
    config.bounds.height = 128.0;
    config.biomes = BiomesConfig {
        grassland: true,
        forest: true,
        desert: true,
        snow: true,
        shares: None,
    };
    config
}

#[test]
fn biome_names_match_plugin_api_indices() {
    assert_eq!(Biome::ALL.len(), rai_plugin_api::worldgen::BIOME_NAMES.len());
    for biome in Biome::ALL {
        assert_eq!(
            rai_plugin_api::worldgen::BIOME_NAMES[biome.index()],
            rai_worldgen::scatter::biome_name(biome)
        );
    }
}

#[test]
fn biome_map_is_deterministic_and_valid() {
    let config = config_for_biomes();
    let map = BiomeMap::new(&config);
    for i in 0..2_000i32 {
        let x = (i * 37 % 511) as f32 + 0.5;
        let z = (i * 91 % 511) as f32 + 0.5;
        let y = (i as f32 * 0.05) % config.bounds.height;
        let a = map.biome_at(x, z, y);
        let b = map.biome_at(x, z, y);
        assert_eq!(a, b, "bioma no determinista en ({x}, {z}, {y})");
    }
}

#[test]
fn snow_override_applies_at_high_altitude() {
    let config = config_for_biomes();
    let map = BiomeMap::new(&config);
    // Muy por encima de la línea de nieve: siempre nieve (override).
    let y = map.snow_line() + 10.0;
    for i in 0..500i32 {
        let x = (i * 17 % 509) as f32 + 0.5;
        let z = (i * 53 % 509) as f32 + 0.5;
        assert_eq!(
            map.biome_at(x, z, y),
            Biome::Snow,
            "sin override de nieve en ({x}, {z})"
        );
    }
}

#[test]
fn disabled_biomes_never_appear() {
    let mut config = config_for_biomes();
    config.biomes = BiomesConfig {
        grassland: true,
        forest: false,
        desert: false,
        snow: false,
        shares: None,
    };
    let map = BiomeMap::new(&config);
    for i in 0..1_000i32 {
        let x = (i * 23 % 499) as f32;
        let z = (i * 71 % 499) as f32;
        let y = (i as f32 * 0.13) % config.bounds.height;
        assert_eq!(
            map.biome_at(x, z, y),
            Biome::Grassland,
            "único bioma activo es pradera"
        );
    }
}

#[test]
fn splat_weights_sum_to_255_everywhere() {
    let mut config = config_for_biomes();
    // Sin relieve: sus hondonadas dejan tierra, que no es ninguno de estos pesos.
    config.terrain.relief = 0.0;
    let field = DensityField::new(&config);
    let biomes = BiomeMap::new(&config);
    let ctx = SplatContext::new(
        &field,
        &biomes,
        config.bounds.height,
        config.resolution.voxel_size,
    );
    for i in 0..3_000i32 {
        let x = (i * 29 % 503) as f32 + 0.25;
        let z = (i * 61 % 503) as f32 + 0.75;
        let y = field.height_at(x, z);
        let w = ctx.weights_at(x, z, y);
        let sum = w.grass as u32 + w.rock as u32 + w.sand as u32 + w.snow as u32 + w.forest as u32;
        let in_lake = field.plan().sites.iter().any(|site| {
            site.kind == rai_worldgen::planner::FeatureKind::Lake && site.norm_dist(x, z) < 1.14
        });
        let point = glam::Vec2::new(x, z);
        let in_river = field.plan().rivers.iter().any(|river| {
            river.points.windows(2).any(|pair| {
                let a = pair[0].0;
                let b = pair[1].0;
                let ab = b - a;
                let len2 = ab.length_squared();
                let t = if len2 <= f32::EPSILON {
                    0.0
                } else {
                    ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
                };
                (a + ab * t - point).length() < river.width * 1.85
            })
        });
        if in_lake || in_river {
            assert!(
                sum <= 258,
                "en el vaso los pesos no deben pasar de 255 (suman {sum} en ({x}, {z}))"
            );
        } else {
            assert!(
                (252..=258).contains(&sum),
                "los pesos deben sumar ~255 (suman {sum} en ({x}, {z}))"
            );
        }
    }
}

#[test]
fn splat_is_snow_at_high_altitude_and_rock_on_steep_slopes() {
    let config = config_for_biomes();
    let field = DensityField::new(&config);
    let base = field.base_heightfield();
    let plan = FeaturePlan::generate(&config, base);
    let biomes = BiomeMap::for_field(&config, &field);
    let mut fitted = config.clone();
    rai_worldgen::scale::fit_config_to_world(&mut fitted);
    let ctx = SplatContext::new(
        &field,
        &biomes,
        fitted.bounds.height,
        fitted.resolution.voxel_size,
    );

    // Encuentra una montaña real (sitio) y verifica: nieve cerca de la cima.
    let mountain = plan
        .sites
        .iter()
        .find(|s| s.kind == rai_worldgen::planner::FeatureKind::Mountain)
        .expect("el mundo de prueba debe tener montañas");
    let top = field.height_at(mountain.pos.x, mountain.pos.y);
    if top > ctx_world_snow_line(&config) {
        let mut snowy = false;
        for k in 0..12u32 {
            let r = mountain.radius * 0.06 * k as f32;
            let angle = k as f32 * 0.7;
            let x = mountain.pos.x + angle.cos() * r;
            let z = mountain.pos.y + angle.sin() * r;
            let y = field.height_at(x, z);
            let w = ctx.weights_at(x, z, y);
            if w.snow > 128 {
                snowy = true;
                break;
            }
        }
        assert!(snowy, "la cima de una montaña alta debe ser nieve");
    }

    // Pendiente alta ⇒ roca: muestrea el flanco de la montaña.
    for k in 1..40u32 {
        let r = mountain.radius * 0.35;
        let angle = k as f32 * 0.4;
        let x = mountain.pos.x + angle.cos() * r;
        let z = mountain.pos.y + angle.sin() * r;
        let y = field.height_at(x, z);
        let w = ctx.weights_at(x, z, y);
        // En flancos empinados la roca domina sobre la hierba.
        if w.rock > 0 {
            break;
        }
        if k == 39 {
            panic!("ningún punto del flanco montañoso con roca: pendiente no detectada");
        }
    }
}

fn ctx_world_snow_line(config: &WorldGenConfig) -> f32 {
    rai_worldgen::scale::snow_line_meters(config)
}

#[test]
fn snow_stays_off_the_plains() {
    let config = config_for_biomes();
    let map = BiomeMap::new(&config);
    let plains = TERRAIN_FLOOR + TERRAIN_PLAINS_CLEARANCE;
    let mut snow = 0u32;
    for i in 0..800i32 {
        let x = (i * 19 % 509) as f32 + 0.5;
        let z = (i * 47 % 509) as f32 + 0.5;
        if map.biome_at(x, z, plains) == Biome::Snow {
            snow += 1;
        }
    }
    assert_eq!(snow, 0, "la nieve no debe pintar las llanuras");
}

#[test]
fn plains_are_mostly_grass_not_desert() {
    let config = config_for_biomes();
    let map = BiomeMap::new(&config);
    let plains = TERRAIN_FLOOR + TERRAIN_PLAINS_CLEARANCE;
    let mut grass = 0u32;
    let mut desert = 0u32;
    for i in 0..1_200i32 {
        let x = (i * 13 % 511) as f32 + 0.25;
        let z = (i * 29 % 511) as f32 + 0.75;
        match map.biome_at(x, z, plains) {
            Biome::Grassland | Biome::Forest => grass += 1,
            Biome::Desert => desert += 1,
            _ => {}
        }
    }
    assert!(
        grass > desert * 2,
        "la pradera/bosque debe dominar el suelo (hierba {grass}, desierto {desert})"
    );
}

#[test]
fn kilometre_plains_stay_mostly_grass() {
    let mut config = config_for_biomes();
    config.bounds.width = 1000.0;
    config.bounds.length = 1000.0;
    config.bounds.height = 256.0;
    let map = BiomeMap::new(&config);
    let plains = plains_height();
    let mut grass = 0u32;
    let mut desert = 0u32;
    let samples = 2_000i32;
    for i in 0..samples {
        let x = (i * 17 % 997) as f32 + 0.5;
        let z = (i * 41 % 997) as f32 + 0.5;
        match map.biome_at(x, z, plains) {
            Biome::Grassland | Biome::Forest => grass += 1,
            Biome::Desert => desert += 1,
            _ => {}
        }
    }
    assert!(
        grass > desert * 4,
        "a 1 km el suelo debe ser hierba, no desierto (hierba {grass}, desierto {desert})"
    );
    assert!(
        grass * 100 / samples as u32 > 65,
        "al menos 65 % de pradera/bosque (hierba {grass} de {samples})"
    );
}

#[test]
fn lake_shore_blends_mud_with_surroundings() {
    let mut lakes_checked = 0;
    for seed in [7, 555, 91234, 752306577, 2776343831] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.biomes.desert = false;
        config.lakes.base.enabled = true;
        config.lakes.base.max_count = 4;
        let field = DensityField::new(&config);
        let plan = FeaturePlan::generate(&config, field.base_heightfield());
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        let lakes = plan
            .sites
            .iter()
            .filter(|s| s.kind == rai_worldgen::planner::FeatureKind::Lake);
        for lake in lakes {
            lakes_checked += 1;
            let mut blended = 0u32;
            for k in 0..64 {
                let angle = k as f32 * std::f32::consts::TAU / 64.0;
                let (dx, dz) = (angle.cos(), angle.sin());
                let mut lo = lake.radius * 0.4;
                let mut hi = lake.radius * 1.7;
                for _ in 0..12 {
                    let mid = (lo + hi) * 0.5;
                    let (x, z) = (lake.pos.x + dx * mid, lake.pos.y + dz * mid);
                    if lake.norm_dist(x, z) > 1.0 {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                let (x, z) = (lake.pos.x + dx * lo, lake.pos.y + dz * lo);
                let w = ctx.weights_with_slope(x, z, field.height_at(x, z), 0.0);
                let around = w.grass as u32 + w.forest as u32 + w.rock as u32 + w.snow as u32;
                if w.mud() > 28 && around > 28 && w.sand < 48 {
                    blended += 1;
                }
            }
            assert!(
                blended >= 40,
                "seed {seed}: la orilla debe mezclar lodo con el suelo ({blended}/64)"
            );
        }
    }
    assert!(lakes_checked > 0, "los mundos de prueba deben tener lagos");
}

#[test]
fn lake_basin_is_mud() {
    let mut lakes_checked = 0;
    for seed in [7, 555, 91234, 752306577, 2776343831] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.biomes.desert = false;
        config.lakes.base.enabled = true;
        config.lakes.base.max_count = 4;
        let field = DensityField::new(&config);
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        for lake in field
            .plan()
            .sites
            .iter()
            .filter(|site| site.kind == rai_worldgen::planner::FeatureKind::Lake)
        {
            lakes_checked += 1;
            let (x, z) = (lake.pos.x, lake.pos.y);
            let w = ctx.weights_with_slope(x, z, field.height_at(x, z), 0.0);
            assert!(
                w.mud() > 160,
                "seed {seed}: el vaso del lago debe ser lodo (mud {} en {:?})",
                w.mud(),
                lake.pos
            );
            assert!(
                w.grass < 40,
                "seed {seed}: el vaso no debe verse como pradera (hierba {})",
                w.grass
            );
        }
    }
    assert!(lakes_checked > 0, "los mundos de prueba deben tener lagos");
}

#[test]
fn river_channel_is_mud() {
    let mut rivers_checked = 0;
    for seed in [7, 42, 555, 91234, 752306577] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.rivers.enabled = true;
        config.rivers.max_count = 5;
        let field = DensityField::new(&config);
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        for river in &field.plan().rivers {
            if river.points.len() < 8 {
                continue;
            }
            rivers_checked += 1;
            let mut best_mud = 0u8;
            let mut best_grass = 255u8;
            let mut sample = river.points[river.points.len() / 2].0;
            for frac in [0.35, 0.5, 0.65, 0.8] {
                let idx = ((river.points.len() - 1) as f32 * frac) as usize;
                let pos = river.points[idx].0;
                let w = ctx.weights_with_slope(pos.x, pos.y, field.height_at(pos.x, pos.y), 0.0);
                if w.mud() >= best_mud {
                    best_mud = w.mud();
                    best_grass = w.grass;
                    sample = pos;
                }
            }
            assert!(
                best_mud > 160,
                "seed {seed}: el cauce debe ser lodo (mud {best_mud} en {sample:?})"
            );
            assert!(
                best_grass < 40,
                "seed {seed}: el cauce no debe verse como pradera (hierba {best_grass})"
            );
        }
    }
    assert!(rivers_checked > 0, "los mundos de prueba deben tener ríos");
}

#[test]
fn river_bank_blends_mud_with_surroundings() {
    let mut banks = 0u32;
    for seed in [7, 42, 555, 91234, 752306577] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.biomes.desert = false;
        config.rivers.enabled = true;
        config.rivers.max_count = 5;
        let field = DensityField::new(&config);
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        for river in &field.plan().rivers {
            if river.points.len() < 8 {
                continue;
            }
            let mid_i = river.points.len() / 2;
            let a = river.points[mid_i - 1].0;
            let b = river.points[mid_i].0;
            let along = b - a;
            if along.length_squared() <= f32::EPSILON {
                continue;
            }
            let normal = glam::Vec2::new(-along.y, along.x).normalize() * river.width;
            let shore = b + normal;
            let w =
                ctx.weights_with_slope(shore.x, shore.y, field.height_at(shore.x, shore.y), 0.0);
            let around = w.grass as u32 + w.forest as u32 + w.rock as u32 + w.snow as u32;
            if w.mud() > 20 && around > 20 && w.sand < 48 {
                banks += 1;
            }
        }
    }
    assert!(
        banks >= 3,
        "las orillas de los ríos deben mezclar lodo con el suelo ({banks})"
    );
}

#[test]
fn cave_mouth_keeps_surface_biome() {
    let mut caves_checked = 0;
    for seed in [7, 42, 555, 1234, 91234] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.caves.enabled = true;
        config.caves.max_count = 6;
        config.mountains.base.enabled = true;
        config.mountains.base.max_count = 8;
        let field = DensityField::new(&config);
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        for cave in &field.plan().caves {
            if cave.segments.len() < 4 {
                continue;
            }
            caves_checked += 1;
            let first = cave.segments[0].a.lerp(cave.segments[0].b, 0.4);
            let y = field.height_at(first.x, first.z);
            let w = ctx.weights_with_slope(first.x, first.z, y, 0.0);
            let rock_alt = {
                let t = ((y - config.bounds.height * 0.60)
                    / (config.bounds.height * 0.12).max(1.0e-3))
                .clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            assert!(
                w.rock as f32 <= rock_alt * 255.0 + 40.0,
                "seed {seed}: la boca no debe pintar piedra de cueva en superficie (rock {} alt {rock_alt} en {first:?})",
                w.rock
            );
        }
    }
    assert!(caves_checked > 0, "los mundos de prueba deben tener cuevas");
}

#[test]
fn chunk_splat_outputs_consistent_buffers() {
    let config = config_for_biomes();
    let field = DensityField::new(&config);
    let biomes = BiomeMap::new(&config);
    let ctx = SplatContext::new(
        &field,
        &biomes,
        config.bounds.height,
        config.resolution.voxel_size,
    );

    let (splat, albedo, dim, biome) = chunk_splat(&field, &ctx, 2, 1, 0);
    assert_eq!(dim, SPLAT_DIM);
    assert_eq!(splat.len(), (dim * dim * 4) as usize);
    assert_eq!(albedo.len(), splat.len());
    assert!((biome as usize) < rai_worldgen::biomes::Biome::ALL.len());
    // El alpha del albedo lleva el peso de bosque (0..255).
    for i in 0..(dim * dim) as usize {
        let forest = albedo[i * 4 + 3] as u32;
        let primary = splat[i * 4] as u32
            + splat[i * 4 + 1] as u32
            + splat[i * 4 + 2] as u32
            + splat[i * 4 + 3] as u32;
        assert!(primary + forest <= 260, "suma de pesos fuera de rango");
    }
    // Determinismo.
    let (splat_b, albedo_b, _, biome_b) = chunk_splat(&field, &ctx, 2, 1, 0);
    assert_eq!(splat, splat_b);
    assert_eq!(albedo, albedo_b);
    assert_eq!(biome, biome_b);
}

fn config_with_shares(shares: BiomeShares) -> WorldGenConfig {
    let mut config = config_for_biomes();
    config.biomes.shares = Some(shares);
    config
}

/// Fracción del disco que ocupa cada bioma (índice canónico) sobre el relieve
/// `height_at`, con la nieve ajustada a ese relieve.
fn disk_fractions_on(config: &WorldGenConfig, height_at: impl Fn(f32, f32) -> f32) -> [f32; 4] {
    let mut map = BiomeMap::new(config);
    map.fit_snow_to_terrain(&height_at);
    let radius = config.bounds.width.min(config.bounds.length) * 0.5;
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    let mut counts = [0u32; 4];
    let mut total = 0u32;
    for iz in 0..150 {
        for ix in 0..150 {
            let x = cx - radius + (ix as f32 + 0.37) * radius * 2.0 / 150.0;
            let z = cz - radius + (iz as f32 + 0.61) * radius * 2.0 / 150.0;
            if (x - cx).hypot(z - cz) > radius {
                continue;
            }
            counts[map.biome_at(x, z, height_at(x, z)).index()] += 1;
            total += 1;
        }
    }
    counts.map(|count| count as f32 / total as f32)
}

fn disk_fractions(config: &WorldGenConfig) -> [f32; 4] {
    disk_fractions_on(config, |_, _| 0.0)
}

/// Relieve sintético: llanura en el borde y cumbre de 48 m en el centro.
fn central_peak(config: &WorldGenConfig) -> impl Fn(f32, f32) -> f32 {
    let radius = config.bounds.width.min(config.bounds.length) * 0.5;
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    move |x, z| 8.0 + 40.0 * (1.0 - (x - cx).hypot(z - cz) / radius).max(0.0)
}

#[test]
fn biome_shares_put_snow_on_the_highest_ground() {
    let config = config_with_shares(BiomeShares {
        grassland: 85,
        forest: 0,
        desert: 0,
        snow: 15,
    });
    let peak = central_peak(&config);
    let fractions = disk_fractions_on(&config, &peak);
    let snow = fractions[Biome::Snow.index()];
    assert!(
        snow < 0.08,
        "nieve no debe bajar de las cumbres ({:.1} % del disco)",
        snow * 100.0
    );

    let mut map = BiomeMap::new(&config);
    map.fit_snow_to_terrain(&peak);
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    let mid = peak(cx + 40.0, cz);
    assert_eq!(map.biome_at(cx, cz, peak(cx, cz)), Biome::Snow);
    assert_eq!(map.biome_at(cx + 40.0, cz, mid), Biome::Grassland);
    assert!(
        mid > 8.0 && mid < peak(cx, cz) - 4.0,
        "el control de ladera debe ser más bajo que la cumbre"
    );
}

#[test]
fn snow_share_grows_monotonically_on_mountain_relief() {
    let peak = central_peak(&config_for_biomes());
    let mut previous = 0.0f32;
    for snow in [10u8, 25, 45, 65, 85] {
        let config = config_with_shares(BiomeShares {
            grassland: 100 - snow,
            forest: 0,
            desert: 0,
            snow,
        });
        let fractions = disk_fractions_on(&config, &peak);
        let got = fractions[Biome::Snow.index()];
        assert!(
            got > previous + 1.0e-4,
            "más nieve debe cubrir más monte: {snow} % -> {:.3} % (antes {:.3} %)",
            got * 100.0,
            previous * 100.0
        );
        previous = got;
    }
    assert!(
        previous > 0.015,
        "85 % de nieve debe cubrir una franja visible de la montaña ({:.1} %)",
        previous * 100.0
    );
}

#[test]
fn snow_share_grows_monotonically_in_generated_world() {
    let base_config = config_for_biomes();
    let field = DensityField::new(&base_config);
    let radius = base_config.bounds.width.min(base_config.bounds.length) * 0.5;
    let (cx, cz) = (
        base_config.bounds.width * 0.5,
        base_config.bounds.length * 0.5,
    );
    let mut previous = 0u32;
    for snow in [10u8, 30, 50, 70, 90] {
        let mut config = base_config.clone();
        config.biomes.shares = Some(BiomeShares {
            grassland: 100 - snow,
            forest: 0,
            desert: 0,
            snow,
        });
        let map = BiomeMap::for_field(&config, &field);
        let mut covered = 0u32;
        for iz in 0..48 {
            for ix in 0..48 {
                let x = cx - radius + (ix as f32 + 0.5) * radius * 2.0 / 48.0;
                let z = cz - radius + (iz as f32 + 0.5) * radius * 2.0 / 48.0;
                if (x - cx).hypot(z - cz) > radius {
                    continue;
                }
                let y = field.height_at(x, z);
                if map.biome_at(x, z, y) == Biome::Snow {
                    covered += 1;
                }
            }
        }
        assert!(
            covered > previous,
            "más porcentaje de nieve debe ampliar la cobertura: {snow} % -> {covered} muestras (antes {previous})"
        );
        previous = covered;
    }
    assert!(previous > 0, "el mundo debe tener nieve en las cumbres");
}

#[test]
fn snow_share_100_covers_high_ground_but_not_plains() {
    let config = config_with_shares(BiomeShares {
        grassland: 1,
        forest: 0,
        desert: 0,
        snow: 100,
    });
    let peak = central_peak(&config);
    let fractions = disk_fractions_on(&config, &peak);
    assert!(
        fractions[Biome::Snow.index()] > 0.02,
        "100 % de nieve debe cubrir la parte alta del monte ({:.1} %)",
        fractions[Biome::Snow.index()] * 100.0
    );
    assert_eq!(
        disk_fractions_on(&config, |_, _| 8.0)[Biome::Snow.index()],
        0.0,
        "la nieve no debe bajar a la llanura"
    );
}

#[test]
fn biome_shares_keep_snow_off_flat_ground() {
    let config = config_with_shares(BiomeShares {
        grassland: 50,
        forest: 0,
        desert: 0,
        snow: 50,
    });
    let fractions = disk_fractions_on(&config, |_, _| 8.0);
    assert_eq!(fractions[Biome::Snow.index()], 0.0);
}

#[test]
fn biome_shares_set_the_area_of_each_biome() {
    let config = config_with_shares(BiomeShares {
        grassland: 45,
        forest: 30,
        desert: 25,
        snow: 0,
    });
    let fractions = disk_fractions(&config);
    let expected = [0.45, 0.30, 0.25, 0.0];
    for biome in Biome::ALL {
        let got = fractions[biome.index()];
        let want = expected[biome.index()];
        assert!(
            (got - want).abs() < 0.08,
            "{biome:?}: {:.1} % del disco, pedido {:.0} %",
            got * 100.0,
            want * 100.0
        );
    }
}

#[test]
fn biome_shares_ignore_disabled_biomes_and_renormalize() {
    let mut config = config_with_shares(BiomeShares {
        grassland: 30,
        forest: 0,
        desert: 30,
        snow: 40,
    });
    config.biomes.snow = false;
    let fractions = disk_fractions(&config);
    assert_eq!(fractions[Biome::Snow.index()], 0.0);
    assert!((fractions[Biome::Grassland.index()] - 0.5).abs() < 0.05);
    assert!((fractions[Biome::Desert.index()] - 0.5).abs() < 0.05);
}

#[test]
fn biome_share_weights_blend_and_sum_to_one() {
    let config = config_with_shares(BiomeShares {
        grassland: 50,
        forest: 0,
        desert: 50,
        snow: 0,
    });
    let map = BiomeMap::new(&config);
    let mut blended = 0;
    for i in 0..4_000i32 {
        let x = (i * 37 % 509) as f32 + 0.5;
        let z = (i * 91 % 509) as f32 + 0.5;
        let weights = map.biome_weights(x, z, 0.0);
        let sum: f32 = weights.iter().sum();
        assert!((sum - 1.0).abs() < 1.0e-4, "los pesos suman {sum}");
        let grass = weights[Biome::Grassland.index()];
        if grass > 0.05 && grass < 0.95 {
            blended += 1;
        }
    }
    assert!(blended > 0, "la frontera entre biomas debe fundirse");
}

#[test]
fn desert_stays_away_from_lakes_and_rivers() {
    let mut config = config_with_shares(BiomeShares {
        grassland: 40,
        forest: 20,
        desert: 40,
        snow: 0,
    });
    config.lakes.base.enabled = true;
    config.lakes.base.max_count = 6;
    config.rivers.enabled = true;
    config.rivers.max_count = 5;
    let field = DensityField::new(&config);
    let map = BiomeMap::for_field(&config, &field);
    let plan = field.plan();
    let lakes: Vec<_> = plan
        .sites
        .iter()
        .filter(|site| site.kind == rai_worldgen::planner::FeatureKind::Lake)
        .copied()
        .collect();
    let rivers: Vec<Vec<_>> = plan
        .rivers
        .iter()
        .map(|river| river.points.iter().map(|(pos, _)| *pos).collect())
        .collect();
    assert!(
        !lakes.is_empty() || !rivers.is_empty(),
        "el mundo de prueba debe tener agua"
    );
    let radius = config.bounds.width.min(config.bounds.length) * 0.5;
    let (cx, cz) = (config.bounds.width * 0.5, config.bounds.length * 0.5);
    let mut desert = 0u32;
    for iz in 0..80 {
        for ix in 0..80 {
            let x = cx - radius + (ix as f32 + 0.5) * radius * 2.0 / 80.0;
            let z = cz - radius + (iz as f32 + 0.5) * radius * 2.0 / 80.0;
            if (x - cx).hypot(z - cz) > radius {
                continue;
            }
            if map.biome_at(x, z, field.height_at(x, z)) != Biome::Desert {
                continue;
            }
            desert += 1;
            let near_lake = lakes.iter().any(|lake| lake.norm_dist(x, z) < 1.22);
            let point = glam::Vec2::new(x, z);
            let near_river = rivers.iter().any(|path| {
                path.windows(2).any(|pair| {
                    let a = pair[0];
                    let b = pair[1];
                    let ab = b - a;
                    let len2 = ab.length_squared();
                    let t = if len2 <= f32::EPSILON {
                        0.0
                    } else {
                        ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
                    };
                    (a + ab * t - point).length() < 18.0
                })
            });
            assert!(
                !near_lake && !near_river,
                "desierto junto al agua en ({x}, {z})"
            );
        }
    }
    assert!(desert > 8, "debe quedar desierto lejos del agua ({desert})");
}

fn polyline_distance_to(path: &[glam::Vec2], point: glam::Vec2) -> f32 {
    if path.is_empty() {
        return f32::INFINITY;
    }
    if path.len() == 1 {
        return (path[0] - point).length();
    }
    path.windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let ab = b - a;
            let len2 = ab.length_squared();
            let t = if len2 <= f32::EPSILON {
                0.0
            } else {
                ((point - a).dot(ab) / len2).clamp(0.0, 1.0)
            };
            (a + ab * t - point).length()
        })
        .fold(f32::MAX, f32::min)
}

fn desert_water_buffer(radius: f32) -> f32 {
    (radius * 0.10).clamp(18.0, 96.0).min(radius * 0.3)
}

#[test]
fn desert_never_wins_near_water_in_any_mode() {
    let mut desert_seen = 0u32;
    let mut water_seen = 0u32;
    for (size, seed) in [(256.0f32, 7u32), (512.0, 7), (512.0, 555), (1000.0, 7)] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.bounds.width = size;
        config.bounds.length = size;
        config.bounds.height = 128.0;
        config.lakes.base.enabled = true;
        config.lakes.base.max_count = 6;
        config.rivers.enabled = true;
        config.rivers.max_count = 5;
        // Ancho grande para cubrir también el margen escalado del cauce.
        config.rivers.width = 40.0;
        let field = DensityField::new(&config);
        let plan = field.plan();
        let lakes: Vec<_> = plan
            .sites
            .iter()
            .filter(|site| site.kind == rai_worldgen::planner::FeatureKind::Lake)
            .copied()
            .collect();
        let rivers: Vec<_> = plan
            .rivers
            .iter()
            .map(|river| {
                (
                    river.width,
                    river
                        .points
                        .iter()
                        .map(|(point, _)| *point)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        water_seen += (lakes.len() + rivers.len()) as u32;
        let radius = size * 0.5;
        let buffer = desert_water_buffer(radius);
        let (cx, cz) = (size * 0.5, size * 0.5);
        for shares in [
            Some(BiomeShares {
                grassland: 40,
                forest: 20,
                desert: 40,
                snow: 0,
            }),
            None,
        ] {
            let mut map_config = config.clone();
            map_config.biomes.shares = shares;
            let map = BiomeMap::for_field(&map_config, &field);
            for iz in 0..48 {
                for ix in 0..48 {
                    let x = cx - radius + (ix as f32 + 0.5) * radius * 2.0 / 48.0;
                    let z = cz - radius + (iz as f32 + 0.5) * radius * 2.0 / 48.0;
                    if (x - cx).hypot(z - cz) > radius {
                        continue;
                    }
                    if map.biome_at(x, z, field.height_at(x, z)) != Biome::Desert {
                        continue;
                    }
                    desert_seen += 1;
                    for lake in &lakes {
                        let reach =
                            1.0 + buffer / (lake.radius.max(1.0) * 0.75);
                        assert!(
                            lake.norm_dist(x, z) + 1.0e-3 >= reach,
                            "desierto a {:.1} m del lago en ({x}, {z}) (size {size}, seed {seed}, shares {})",
                            (lake.norm_dist(x, z) - 1.0).max(0.0) * lake.radius,
                            shares.is_some()
                        );
                    }
                    let point = glam::Vec2::new(x, z);
                    for (width, path) in &rivers {
                        let distance = polyline_distance_to(path, point);
                        let reach = width * 1.3 + buffer;
                        assert!(
                            distance + 1.0e-3 >= reach,
                            "desierto a {distance} m del cauce (margen {reach} m) en ({x}, {z}) (size {size}, seed {seed}, shares {})",
                            shares.is_some()
                        );
                    }
                }
            }
        }
        // Sonda explícita en la banda que el ancho del cauce añade al margen:
        // con el 100 % de desierto, cualquier columna junto al agua debe caer.
        let mut probe_config = config.clone();
        probe_config.biomes.shares = Some(BiomeShares {
            grassland: 0,
            forest: 0,
            desert: 100,
            snow: 0,
        });
        let probe_map = BiomeMap::for_field(&probe_config, &field);
        for (width, path) in &rivers {
            let water_edge = width * 1.3;
            let target = water_edge + buffer * 0.5;
            for pair in path.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let along = b - a;
                if along.length_squared() <= f32::EPSILON {
                    continue;
                }
                let normal = glam::Vec2::new(-along.y, along.x).normalize();
                for side in [-1.0, 1.0] {
                    let p = (a + b) * 0.5 + normal * side * target;
                    if p.x < 0.0 || p.y < 0.0 || p.x > size || p.y > size {
                        continue;
                    }
                    let distance = polyline_distance_to(path, p);
                    if !(water_edge + 1.0..water_edge + buffer - 1.0).contains(&distance)
                        || lakes.iter().any(|lake| {
                            lake.norm_dist(p.x, p.y)
                                < 1.0 + buffer / (lake.radius.max(1.0) * 0.75)
                        })
                    {
                        continue;
                    }
                    assert_ne!(
                        probe_map.biome_at(p.x, p.y, field.height_at(p.x, p.y)),
                        Biome::Desert,
                        "desierto a {distance} m del cauce (size {size}, seed {seed}, ancho {width})"
                    );
                    break;
                }
            }
        }
    }
    assert!(desert_seen > 0, "las muestras deben incluir desierto");
    assert!(water_seen > 0, "las muestras deben incluir lagos o ríos");
}

#[test]
fn desert_share_is_kept_when_water_excludes_its_patches() {
    for (size, seed) in [(512.0f32, 7u32), (512.0, 555), (1000.0, 7)] {
        let mut config = config_for_biomes();
        config.seed = seed;
        config.bounds.width = size;
        config.bounds.length = size;
        config.bounds.height = 128.0;
        config.lakes.base.enabled = true;
        config.lakes.base.max_count = 4;
        config.rivers.enabled = true;
        config.rivers.max_count = 3;
        config.biomes.shares = Some(BiomeShares {
            grassland: 40,
            forest: 20,
            desert: 40,
            snow: 0,
        });
        let field = DensityField::new(&config);
        let map = BiomeMap::for_field(&config, &field);
        let radius = size * 0.5;
        let (cx, cz) = (size * 0.5, size * 0.5);
        let mut desert = 0u32;
        let mut total = 0u32;
        for iz in 0..72 {
            for ix in 0..72 {
                let x = cx - radius + (ix as f32 + 0.5) * radius * 2.0 / 72.0;
                let z = cz - radius + (iz as f32 + 0.5) * radius * 2.0 / 72.0;
                if (x - cx).hypot(z - cz) > radius {
                    continue;
                }
                total += 1;
                if map.biome_at(x, z, field.height_at(x, z)) == Biome::Desert {
                    desert += 1;
                }
            }
        }
        let share = desert as f32 / total as f32;
        assert!(
            (share - 0.40).abs() < 0.12 && share > 0.25,
            "el desierto debe conservar su cuota recolocándose lejos del agua: {:.1} % (size {size}, seed {seed})",
            share * 100.0
        );
    }
}
