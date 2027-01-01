//! Generated lakes and rivers: filled, contained and deterministic.

use std::collections::HashMap;

use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::water::generate_water;

fn world(seed: u32, size: f32) -> (WorldGenConfig, DensityField) {
    let mut config = WorldGenConfig {
        seed,
        ..Default::default()
    };
    config.bounds.width = size;
    config.bounds.length = size;
    config.lakes.base.enabled = true;
    config.lakes.base.max_count = 4;
    config.rivers.enabled = true;
    config.rivers.max_count = 2;
    config.rivers.width = 8.0;
    config.rivers.depth = 1.8;
    rai_worldgen::scale::fit_config_to_world(&mut config);
    let field = DensityField::new(&config);
    (config, field)
}

#[test]
fn lake_water_is_contained_and_above_the_terrain() {
    let mut total = 0;
    for seed in [1, 7, 42, 1234] {
        let (mut config, _) = world(seed, 256.0);
        // Los ríos bajan en pendiente continua: se comprueban en rivers.rs.
        config.rivers.enabled = false;
        config.caves.enabled = false;
        let field = DensityField::new(&config);
        let water = generate_water(&field, &config);
        assert!(!water.truncated);
        let cs = water.cell_size;
        let wet: HashMap<_, _> = water
            .columns
            .iter()
            .map(|c| ((c.x, c.z), (c.floor, c.level)))
            .collect();
        total += wet.len();
        for c in &water.columns {
            assert!(c.level > c.floor);
            let (x, z) = ((c.x as f32 + 0.5) * cs, (c.z as f32 + 0.5) * cs);
            assert!(field.density_at(x, c.level + 0.05, z) <= 0.0, "buried");
            for (nx, nz) in [
                (c.x + 1, c.z),
                (c.x - 1, c.z),
                (c.x, c.z + 1),
                (c.x, c.z - 1),
            ] {
                let (px, pz) = ((nx as f32 + 0.5) * cs, (nz as f32 + 0.5) * cs);
                let inside =
                    px >= 0.0 && pz >= 0.0 && px < config.bounds.width && pz < config.bounds.length;
                if inside && !wet.contains_key(&(nx, nz)) {
                    // A dry neighbour is ground at least as high as the water.
                    assert!(
                        field.density_at(px, c.level - 0.05, pz) > 0.0,
                        "seed {seed}: spill at {nx},{nz} below {}",
                        c.level
                    );
                }
            }
        }
    }
    assert!(total > 500, "lakes hold water: {total} columns");
}

#[test]
fn water_is_deterministic() {
    let (config, field) = world(42, 256.0);
    let first = generate_water(&field, &config);
    let again = generate_water(&world(42, 256.0).1, &config);
    assert_eq!(first.columns, again.columns);
}

#[test]
fn no_lakes_nor_rivers_no_water() {
    let (mut config, _) = world(42, 128.0);
    config.lakes.base.enabled = false;
    config.rivers.enabled = false;
    config.caves.enabled = false;
    let field = DensityField::new(&config);
    assert!(generate_water(&field, &config).columns.is_empty());
}

/// Time and size report: `cargo test --release -p rai-worldgen --test water
/// -- --ignored --nocapture`.
#[test]
#[ignore = "measurement"]
fn measure_water() {
    for size in [256.0, 512.0, 1024.0, 2000.0] {
        let (config, field) = world(42, size);
        let started = std::time::Instant::now();
        let water = generate_water(&field, &config);
        println!(
            "{size} m: {} columns of {} m, {:.1} ms, {} lakes, {} rivers",
            water.columns.len(),
            water.cell_size,
            started.elapsed().as_secs_f64() * 1000.0,
            field.plan().lakes.len(),
            field.plan().rivers.len(),
        );
    }
}
