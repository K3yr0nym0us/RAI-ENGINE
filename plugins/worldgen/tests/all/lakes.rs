//! Los lagos pedidos aparecen dentro del mundo visible y los ríos acaban en
//! ellos.

use glam::Vec2;

use rai_plugin_api::worldgen_limits::{WorldFeature, feature_cap};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::{FeatureKind, Site};

/// La primera es la del mundo de 464 m en el que se perdían los lagos.
const SEEDS: [u32; 6] = [1_195_533_555, 1, 2, 3, 4, 5];
const SIDES: [f32; 4] = [128.0, 256.0, 464.0, 1000.0];

/// Mundo como lo pide el engine: el visible en el centro del triple.
fn config(seed: u32, side: f32, lakes: u32, rivers: u32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = side * 3.0;
    config.bounds.length = side * 3.0;
    config.bounds.height = (side * 0.275).clamp(48.0, 640.0);
    config.bounds.visible_width = side;
    config.bounds.visible_length = side;
    config.bounds.visible_offset_x = side;
    config.bounds.visible_offset_z = side;
    config.mountains.base.max_count = 2;
    config.lakes.base.max_count = lakes;
    config.rivers.max_count = rivers;
    config.caves.enabled = false;
    config
}

fn lakes(field: &DensityField) -> Vec<Site> {
    field
        .plan()
        .sites
        .iter()
        .filter(|site| site.kind == FeatureKind::Lake)
        .copied()
        .collect()
}

/// Lago en el que acaba cada río.
fn mouths(field: &DensityField, lakes: &[Site]) -> Vec<Option<Vec2>> {
    field
        .plan()
        .rivers
        .iter()
        .map(|river| {
            let end = river.points.last().unwrap().0;
            lakes
                .iter()
                .find(|lake| lake.norm_dist(end.x, end.y) < 1.0)
                .map(|lake| lake.pos)
        })
        .collect()
}

#[test]
fn every_requested_lake_is_inside_the_visible_world() {
    for side in SIDES {
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side, 2, 2));
            let lakes = lakes(&field);
            assert_eq!(lakes.len(), 2, "lado {side}, semilla {seed}");
            assert_eq!(field.plan().lakes.len(), 2);
            for lake in lakes {
                let inside = (lake.pos - Vec2::splat(side))
                    .min(Vec2::splat(side * 2.0) - lake.pos)
                    .min_element();
                assert!(
                    inside >= lake.radius,
                    "lado {side}, semilla {seed}: lago fuera en {}",
                    lake.pos
                );
            }
        }
    }
}

#[test]
fn each_river_ends_in_its_own_lake() {
    for side in SIDES {
        let rivers = 2u32.min(feature_cap(WorldFeature::Rivers, side)) as usize;
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side, 2, 2));
            let mouths = mouths(&field, &lakes(&field));
            assert_eq!(mouths.len(), rivers, "lado {side}, semilla {seed}");
            assert!(
                mouths.iter().all(Option::is_some),
                "lado {side}, semilla {seed}: río fuera de lago {mouths:?}"
            );
            for (i, mouth) in mouths.iter().enumerate() {
                assert!(
                    mouths[i + 1..].iter().all(|other| other != mouth),
                    "lado {side}, semilla {seed}: dos ríos en el mismo lago {mouths:?}"
                );
            }
        }
    }
}

#[test]
fn only_the_river_without_a_free_lake_reaches_the_low_edge() {
    for side in SIDES {
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side, 1, 2));
            let grade = field.base_heightfield().land_grade();
            let lakes = lakes(&field);
            let mouths = mouths(&field, &lakes);
            assert_eq!(lakes.len(), 1, "lado {side}, semilla {seed}");
            assert_eq!(mouths.iter().flatten().count(), 1, "{side} {seed}");
            for (river, mouth) in field.plan().rivers.iter().zip(mouths) {
                let end = river.points.last().unwrap().0;
                assert!(
                    mouth.is_some() || grade.along(end) < 0.05,
                    "lado {side}, semilla {seed}: muere en {end}"
                );
            }
        }
    }
}

#[test]
fn no_river_runs_through_a_lake() {
    for side in SIDES {
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side, 3, 3));
            let lakes = lakes(&field);
            for river in &field.plan().rivers {
                for (p, _) in &river.points[..river.points.len() - 1] {
                    assert!(
                        lakes.iter().all(|lake| lake.norm_dist(p.x, p.y) >= 0.8),
                        "lado {side}, semilla {seed}: cruza un lago en {p}"
                    );
                }
            }
        }
    }
}
