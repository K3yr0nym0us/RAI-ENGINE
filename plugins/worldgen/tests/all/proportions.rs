//! Ríos y lagos de la versión 2 guardan proporción entre sí y con el mapa.

use std::collections::HashMap;

use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::FeatureKind;
use rai_worldgen::water::generate_water;

const SEEDS: std::ops::Range<u32> = 1..7;
/// Lados del mundo visible; el generado mide el triple.
const SIZES: [u32; 3] = [128, 256, 512];

fn config(seed: u32, side: u32) -> WorldGenConfig {
    let mut config: WorldGenConfig = serde_json::from_str(&format!(
        r#"{{
            "bounds":{{"width":{total},"length":{total},"height":70,"visibleWidth":{side},
                "visibleLength":{side},"visibleOffsetX":{side},"visibleOffsetZ":{side}}},
            "mountains":{{"enabled":true,"maxCount":3,"maxHeight":28,"minSize":13,"maxSize":28}},
            "lakes":{{"enabled":true,"maxCount":2,"maxDepth":10,"minSize":9,"maxSize":26}},
            "rivers":{{"enabled":true,"maxCount":2,"width":8,"depth":1.8}}
        }}"#,
        total = side * 3,
    ))
    .expect("configuración");
    config.seed = seed;
    config.terrain.relief = 1.0;
    config.terrain.erosion = 1.0;
    config
}

#[test]
fn rivers_and_lakes_grow_with_the_map() {
    let mean = |side: u32| {
        let (mut widths, mut radii) = (Vec::new(), Vec::new());
        for seed in SEEDS {
            let field = DensityField::new(&config(seed, side));
            widths.extend(field.plan().rivers.iter().map(|r| r.width));
            radii.extend(field.plan().lakes.iter().map(|l| l.radius));
        }
        let average = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        (average(&widths), average(&radii))
    };
    let [small, medium, large] = SIZES.map(mean);
    println!("(semiancho, radio de lago): {small:?} {medium:?} {large:?}");
    assert!(small.0 < medium.0 && medium.0 < large.0);
    assert!(small.1 < medium.1 && medium.1 < large.1);
}

#[test]
fn a_fed_lake_is_much_wider_than_its_river() {
    for side in SIZES {
        let (mut fed, mut least) = (0, f32::MAX);
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let water = generate_water(&field, &config);
            for river in &field.plan().rivers {
                let mouth = river.points.last().unwrap().0;
                let Some(lake) = field.plan().sites.iter().find(|site| {
                    site.kind == FeatureKind::Lake && site.norm_dist(mouth.x, mouth.y) < 1.0
                }) else {
                    continue;
                };
                let cell = water.cell_size;
                let wet = water
                    .columns
                    .iter()
                    .filter(|c| {
                        let (x, z) = ((c.x as f32 + 0.5) * cell, (c.z as f32 + 0.5) * cell);
                        lake.norm_dist(x, z) < 1.0
                    })
                    .count();
                // Diámetro del círculo con la misma superficie de agua.
                let across = (4.0 * wet as f32 * cell * cell / std::f32::consts::PI).sqrt();
                // Ancho visible del río: algo más que el doble de su semiancho.
                let visible = river.width * 2.0 * 1.04;
                let ratio = across / visible;
                assert!(
                    ratio >= 4.0,
                    "lado {side}, semilla {seed}: lago de {across:.0} m para un río de {visible:.0} m"
                );
                fed += 1;
                least = least.min(ratio);
            }
        }
        println!("lado {side}: {fed} desembocaduras, proporción mínima {least:.2}");
        assert!(fed > 0, "lado {side}: ningún río acaba en un lago");
    }
}

#[test]
fn water_stays_clean_at_every_size() {
    for side in SIZES {
        for seed in SEEDS {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let water = generate_water(&field, &config);
            let wet: HashMap<(i32, i32), f32> = water
                .columns
                .iter()
                .map(|c| ((c.x, c.z), c.level))
                .collect();
            // Large worlds use 2 m columns.
            let cell = water.cell_size;
            let visible = |v: i32| (side as f32..2.0 * side as f32).contains(&(v as f32 * cell));
            for (&(x, z), &level) in &wet {
                if !visible(x) || !visible(z) {
                    continue;
                }
                for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                    if let Some(&other) = wet.get(&next) {
                        assert!(
                            (level - other).abs() <= 0.35 * cell,
                            "lado {side}, semilla {seed}: escalón de {level} a {other}"
                        );
                    } else {
                        let (nx, nz) = ((next.0 as f32 + 0.5) * cell, (next.1 as f32 + 0.5) * cell);
                        assert!(
                            field.density_at(nx, level - 0.3, nz) > 0.0,
                            "lado {side}, semilla {seed}: borde en el aire en {nx} {nz}"
                        );
                    }
                }
            }
        }
    }
}
