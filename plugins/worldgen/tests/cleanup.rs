//! Acabado de la versión 2 con la configuración que envía el editor: nada
//! flota (terreno, modelos ni agua) y el agua no hace escalones.

use std::collections::HashMap;

use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::scatter::{ScatterRules, blueprint_hash, scatter};
use rai_worldgen::water::generate_water;

const SEEDS: [u32; 8] = [1, 2, 3, 4, 5, 6, 7, 3_989_053_361];
/// Primer metro y lado del mundo visible.
const FIRST: f32 = 256.0;
const SIDE: usize = 257;
const HEIGHT: usize = 71;

fn config(seed: u32) -> WorldGenConfig {
    let mut config: WorldGenConfig = serde_json::from_str(
        r#"{
            "bounds":{"width":768,"length":768,"height":70,"visibleWidth":256,
                "visibleLength":256,"visibleOffsetX":256,"visibleOffsetZ":256},
            "biomes":{"grassland":true,"forest":true,"snow":true,"desert":false,"volcanic":false},
            "caves":{"enabled":true,"maxCount":3,"radius":3,"roomChance":0.2,"segments":18,
                "depthMin":10,"depthMax":50},
            "cliffs":{"enabled":true,"maxCount":2,"dropHeight":18,"minSize":10,"maxSize":28},
            "mountains":{"enabled":true,"maxCount":3,"maxHeight":28,"minSize":13,"maxSize":28},
            "rivers":{"enabled":true,"maxCount":2,"width":8,"depth":1.8,"lengthMin":26,
                "lengthMax":192},
            "valleys":{"enabled":true,"maxCount":3,"maxDepth":18,"minSize":15,"maxSize":38}
        }"#,
    )
    .expect("configuración");
    config.seed = seed;
    config.terrain.version = 2;
    config.terrain.relief = 1.0;
    config.terrain.erosion = 1.0;
    config
}

/// Voxeles sólidos del mundo visible sin camino hasta el fondo.
fn floating_voxels(field: &DensityField) -> usize {
    let n = SIDE;
    let mut left = vec![false; n * n * HEIGHT];
    for z in 0..n {
        for x in 0..n {
            for y in 0..HEIGHT {
                let p = (FIRST + x as f32, y as f32, FIRST + z as f32);
                left[(z * n + x) * HEIGHT + y] = field.density_at(p.0, p.1, p.2) > 0.0;
            }
        }
    }
    let mut stack: Vec<usize> = (0..n * n)
        .map(|c| c * HEIGHT)
        .filter(|&i| std::mem::take(&mut left[i]))
        .collect();
    while let Some(i) = stack.pop() {
        let (y, c) = (i % HEIGHT, i / HEIGHT);
        let (x, z) = (c % n, c / n);
        for (next, inside) in [
            (i.wrapping_sub(1), y > 0),
            (i + 1, y + 1 < HEIGHT),
            (i.wrapping_sub(HEIGHT), x > 0),
            (i + HEIGHT, x + 1 < n),
            (i.wrapping_sub(n * HEIGHT), z > 0),
            (i + n * HEIGHT, z + 1 < n),
        ] {
            if inside && std::mem::take(&mut left[next]) {
                stack.push(next);
            }
        }
    }
    left.into_iter().filter(|&solid| solid).count()
}

#[test]
fn no_terrain_is_left_floating() {
    for seed in SEEDS {
        let floating = floating_voxels(&DensityField::new(&config(seed)));
        assert_eq!(floating, 0, "semilla {seed}: {floating} voxeles sueltos");
    }
}

#[test]
fn water_has_no_steps_and_rests_on_something() {
    for seed in SEEDS {
        let config = config(seed);
        let field = DensityField::new(&config);
        let water = generate_water(&field, &config);
        let wet: HashMap<(i32, i32), f32> = water
            .columns
            .iter()
            .map(|c| ((c.x, c.z), c.level))
            .collect();
        assert!(!wet.is_empty(), "semilla {seed}: sin agua");
        let visible = |v: i32| (256..512).contains(&v);
        let (mut step, mut hanging) = (0.0f32, Vec::new());
        for (&(x, z), &level) in &wet {
            if !visible(x) || !visible(z) {
                continue;
            }
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                if let Some(&other) = wet.get(&next) {
                    step = step.max((level - other).abs());
                } else {
                    let (nx, nz) = (next.0 as f32 + 0.5, next.1 as f32 + 0.5);
                    if field.density_at(nx, level - 0.25, nz) <= 0.0 {
                        hanging.push((x, z, level));
                    }
                }
            }
        }
        assert!(
            hanging.is_empty(),
            "semilla {seed}: {} bordes en el aire, p. ej. {:?}",
            hanging.len(),
            hanging.first()
        );
        assert!(step <= 0.3, "semilla {seed}: escalón de {step} m");
    }
}

#[test]
fn scattered_models_stand_on_ground() {
    let rules = ScatterRules {
        max_instances: 600,
        density: 1.0,
        min_distance: 2.0,
        max_slope_deg: 45.0,
        ..ScatterRules::default()
    };
    for seed in SEEDS {
        let config = config(seed);
        let field = DensityField::new(&config);
        let water = generate_water(&field, &config);
        let placed = scatter(
            &field,
            &config,
            &rules,
            blueprint_hash("rock"),
            Some(&water),
        );
        assert!(!placed.is_empty());
        for placement in placed {
            let [x, y, z] = placement.position;
            assert!(
                field.density_at(x, y - 0.6, z) > 0.0,
                "semilla {seed}: modelo en el aire en {x} {y} {z}"
            );
        }
    }
}

#[test]
fn cleanup_is_deterministic() {
    let sample = || {
        let field = DensityField::new(&config(3_989_053_361));
        (0..40_000)
            .map(|i| {
                let (x, y, z) = (i % 200, i / 200 % 40, i / 8000 * 37);
                field.density_at(256.0 + x as f32, y as f32, 256.0 + z as f32) > 0.0
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sample(), sample());
}
