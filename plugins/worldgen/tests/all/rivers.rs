//! Ríos de la versión 2: bajan de una pared a un lago o a otra, por el paso de
//! la cordillera y sin subir nunca.

use glam::Vec2;

use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::{FeatureKind, RiverPath};
use rai_worldgen::water::generate_water;

/// Mundo como lo pide el engine: 256 m visibles en el centro de 768 m.
fn config(seed: u32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = 768.0;
    config.bounds.length = 768.0;
    config.bounds.height = 70.0;
    config.bounds.visible_width = 256.0;
    config.bounds.visible_length = 256.0;
    config.bounds.visible_offset_x = 256.0;
    config.bounds.visible_offset_z = 256.0;
    config.mountains.base.max_count = 4;
    config.terrain.relief = 1.0;
    config.terrain.erosion = 1.0;
    config
}

const SEEDS: std::ops::Range<u32> = 1..11;

/// Lo que asoma el punto por dentro del mundo visible (negativo: fuera).
fn inside(p: Vec2) -> f32 {
    (p - Vec2::splat(256.0))
        .min(Vec2::splat(512.0) - p)
        .min_element()
}

fn ends_in_lake(field: &DensityField, river: &RiverPath) -> bool {
    let end = river.points.last().unwrap().0;
    field
        .plan()
        .sites
        .iter()
        .any(|site| site.kind == FeatureKind::Lake && site.norm_dist(end.x, end.y) < 1.0)
}

#[test]
fn rivers_run_from_a_wall_to_a_lake_or_another_wall() {
    for seed in SEEDS {
        let field = DensityField::new(&config(seed));
        let grade = field.base_heightfield().land_grade();
        let rivers = &field.plan().rivers;
        assert!(!rivers.is_empty(), "semilla {seed}: sin ríos");
        for river in rivers {
            let source = river.points[0].0;
            let mouth = river.points.last().unwrap().0;
            assert!(inside(source) <= 0.5, "semilla {seed}: nace en {source}");
            assert!(
                inside(mouth) <= 0.5 || ends_in_lake(&field, river),
                "semilla {seed}: muere en {mouth}"
            );
            assert!(
                grade.along(source) > grade.along(mouth) + 0.15,
                "semilla {seed}: no baja"
            );
        }
    }
}

/// La pared de entrada del primer río depende de la semilla.
#[test]
fn rivers_enter_through_different_walls() {
    let (mut high, mut side) = (0, 0);
    for seed in SEEDS {
        let field = DensityField::new(&config(seed));
        let source = field.plan().rivers[0].points[0].0;
        if field.base_heightfield().land_grade().along(source) > 0.95 {
            high += 1;
        } else {
            side += 1;
        }
    }
    assert!(high > 0 && side > 0, "{high} por arriba, {side} de lado");
}

#[test]
fn rivers_only_go_downhill() {
    for seed in SEEDS {
        let field = DensityField::new(&config(seed));
        let grade = field.base_heightfield().land_grade();
        let down = grade.low_dir();
        for river in &field.plan().rivers {
            // El primer tramo de los que entran de lado cruza la pared.
            let skip = usize::from(grade.along(river.points[0].0) < 0.95);
            for pair in river.points.windows(2).skip(skip) {
                let ((a, bed_a), (b, bed_b)) = (pair[0], pair[1]);
                assert!(bed_b <= bed_a, "semilla {seed}: sube {bed_a} → {bed_b}");
                let step = b - a;
                let forward = step.dot(down);
                let sideways = step.perp_dot(down).abs();
                assert!(forward > 0.0, "semilla {seed}: retrocede en {a}");
                assert!(
                    sideways <= forward,
                    "semilla {seed}: cruza la ladera en {a}"
                );
            }
        }
    }
}

#[test]
fn rivers_keep_off_the_high_part_of_the_range() {
    for seed in SEEDS {
        let field = DensityField::new(&config(seed));
        let plan = field.plan();
        for site in plan
            .sites
            .iter()
            .filter(|s| s.kind == FeatureKind::Mountain)
        {
            for (p, _) in plan.rivers.iter().flat_map(|r| &r.points) {
                let away = p.distance(site.pos) / site.radius;
                assert!(away > 0.55, "semilla {seed}: {p} a {away} radios");
            }
        }
    }
}

#[test]
fn channels_are_open_and_hold_water() {
    for seed in SEEDS {
        let config = config(seed);
        let field = DensityField::new(&config);
        let water = generate_water(&field, &config);
        let (mut points, mut wet) = (0, 0);
        for river in &field.plan().rivers {
            // En el lago manda su agua y su fondo.
            let lake =
                |p: Vec2| {
                    field.plan().sites.iter().any(|site| {
                        site.kind == FeatureKind::Lake && site.norm_dist(p.x, p.y) < 1.0
                    })
                };
            for &(p, bed) in river
                .points
                .iter()
                .filter(|(p, _)| inside(*p) > 0.0 && !lake(*p))
            {
                assert!(
                    field.density_at(p.x, bed - river.depth * 0.5, p.y) < 0.0,
                    "semilla {seed}: cauce cerrado en {p}"
                );
                assert!(
                    field.height_at(p.x, p.y) <= bed + 0.6,
                    "semilla {seed}: suelo sobre el lecho en {p}"
                );
                points += 1;
                wet += usize::from(water.is_wet(p.x, p.y));
            }
        }
        assert!(
            wet * 10 >= points * 8,
            "semilla {seed}: agua en {wet} de {points} puntos"
        );
    }
}

#[test]
fn rivers_are_deterministic() {
    let path = || {
        DensityField::new(&config(3))
            .plan()
            .rivers
            .iter()
            .flat_map(|r| r.points.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(path(), path());
}

#[test]
fn river_valleys_have_no_walls() {
    let mut worst = (0.0f32, 0, Vec2::ZERO);
    for seed in SEEDS {
        let field = DensityField::new(&config(seed));
        for river in &field.plan().rivers {
            for pair in river.points.windows(2) {
                let (p, bed) = pair[0];
                if inside(p) <= 0.0 {
                    continue;
                }
                let side = (pair[1].0 - p).normalize().perp();
                for offset in [-16.0, 16.0] {
                    let q = p + side * offset;
                    let bank = field.height_at(q.x, q.y) - bed;
                    if bank > worst.0 {
                        worst = (bank, seed, p);
                    }
                }
            }
        }
    }
    println!("orilla más alta a 16 m: {worst:?}");
    assert!(worst.0 < 12.0, "{worst:?}");
}
