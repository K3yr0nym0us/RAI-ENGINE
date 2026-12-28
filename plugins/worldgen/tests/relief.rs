//! Relieve medio y pequeño por bioma: opcional, determinista y sin costuras.

use rai_worldgen::biomes::BiomeMap;
use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
use rai_worldgen::config::{BiomeShares, BiomesConfig, TerrainConfig, WorldGenConfig};
use rai_worldgen::field::DensityField;
use rai_worldgen::splat::SplatContext;

/// Mundo de un solo bioma, sin agua ni cuevas que alteren la altura.
fn config(biome: usize, version: u32) -> WorldGenConfig {
    let mut shares = BiomeShares::default();
    match biome {
        0 => shares.grassland = 100,
        1 => shares.forest = 100,
        2 => shares.desert = 100,
        _ => shares.volcanic = 100,
    }
    let mut config = WorldGenConfig {
        seed: 77,
        biomes: BiomesConfig {
            grassland: biome == 0,
            forest: biome == 1,
            desert: biome == 2,
            snow: false,
            volcanic: biome == 3,
            shares: Some(shares),
        },
        terrain: TerrainConfig {
            version,
            relief: 1.0,
            erosion: 0.0,
        },
        ..WorldGenConfig::default()
    };
    config.lakes.base.enabled = false;
    config.rivers.enabled = false;
    config.caves.enabled = false;
    // El volcánico rodea montañas: sin ellas no hay bioma que comprobar.
    config.mountains.base.enabled = biome == 3;
    config
}

/// Altura sobre una rejilla de 1 m en el centro del mundo.
fn heights(field: &DensityField, side: usize) -> Vec<f32> {
    (0..side * side)
        .map(|i| field.height_at(60.0 + (i % side) as f32, 60.0 + (i / side) as f32))
        .collect()
}

#[test]
fn version_one_worlds_keep_their_shape() {
    let mut saved = config(0, 1);
    saved.terrain = TerrainConfig::default();
    let json = serde_json::to_value(&saved).unwrap();
    let mut without = json.as_object().unwrap().clone();
    without.remove("terrain");
    let reopened: WorldGenConfig = serde_json::from_value(without.into()).unwrap();
    assert_eq!(reopened.terrain.relief_strength(), 0.0);
    assert_eq!(
        heights(&DensityField::new(&reopened), 48),
        heights(&DensityField::new(&config(0, 1)), 48)
    );
}

#[test]
fn every_biome_gets_relief_that_stays_walkable() {
    for biome in 0..4 {
        // Las dos en versión 2: así solo cambia el relieve.
        let mut bare = config(biome, 2);
        bare.terrain.relief = 0.0;
        let flat = heights(&DensityField::new(&bare), 96);
        let shaped = heights(&DensityField::new(&config(biome, 2)), 96);
        let added: Vec<f32> = shaped.iter().zip(&flat).map(|(a, b)| a - b).collect();
        let low = added.iter().copied().fold(f32::MAX, f32::min);
        let high = added.iter().copied().fold(f32::MIN, f32::max);
        assert!(high - low > 0.5, "bioma {biome}: relieve {low}..{high}");
        assert!(high - low < 3.5, "bioma {biome}: relieve {low}..{high}");

        // Pendiente del relieve añadido entre puntos a 1 m.
        let mut slopes: Vec<f32> = added
            .chunks(96)
            .flat_map(|row| row.windows(2).map(|pair| (pair[1] - pair[0]).abs()))
            .collect();
        slopes.sort_by(f32::total_cmp);
        let p99 = slopes[slopes.len() * 99 / 100];
        assert!(p99 < 0.8, "bioma {biome}: pendiente p99 {p99}");
    }
}

#[test]
fn relief_is_deterministic_by_seed() {
    let first = heights(&DensityField::new(&config(2, 2)), 48);
    assert_eq!(first, heights(&DensityField::new(&config(2, 2)), 48));
    let mut other = config(2, 2);
    other.seed += 1;
    assert_ne!(first, heights(&DensityField::new(&other), 48));
}

#[test]
fn chunks_with_relief_share_their_border_densities() {
    let config = config(1, 2);
    let field = DensityField::new(&config);
    let left = sample_chunk_grid(&field, &config, ChunkKey { x: 2, y: 0, z: 2 });
    let right = sample_chunk_grid(&field, &config, ChunkKey { x: 3, y: 0, z: 2 });
    for z in 1..=CHUNK_SIZE + 1 {
        for y in 1..=CHUNK_SIZE + 1 {
            assert_eq!(left.value(CHUNK_SIZE + 1, y, z), right.value(1, y, z));
        }
    }
}

#[test]
fn hollows_hold_soil_only_in_worlds_with_relief() {
    let soaked = |version| {
        let config = config(0, version);
        let field = DensityField::new(&config);
        let biomes = BiomeMap::new(&config);
        let ctx = SplatContext::new(
            &field,
            &biomes,
            config.bounds.height,
            config.resolution.voxel_size,
        );
        (0..4096)
            .filter(|i| {
                let (x, z) = (60.0 + (i % 64) as f32, 60.0 + (i / 64) as f32);
                ctx.weights_at(x, z, field.height_at(x, z)).mud() > 12
            })
            .count()
    };
    assert_eq!(soaked(1), 0);
    let relief = soaked(2);
    assert!((40..2048).contains(&relief), "{relief} puntos con tierra");
}

fn eroded(seed: u32) -> (WorldGenConfig, DensityField) {
    let mut config = config(0, 2);
    config.seed = seed;
    config.terrain.relief = 0.0;
    config.terrain.erosion = 1.0;
    let field = DensityField::new(&config);
    (config, field)
}

#[test]
fn erosion_reshapes_the_land_deterministically() {
    let flat = heights(&DensityField::new(&config(0, 1)), 128);
    let (_, field) = eroded(77);
    let shaped = heights(&field, 128);
    assert_eq!(shaped, heights(&eroded(77).1, 128));
    assert_ne!(shaped, heights(&eroded(78).1, 128));
    let changed = shaped
        .iter()
        .zip(&flat)
        .filter(|(a, b)| (*a - *b).abs() > 0.5)
        .count();
    assert!(changed > shaped.len() / 5, "{changed} puntos cambiados");
}

#[test]
fn eroded_chunks_share_their_border_densities() {
    let (config, field) = eroded(77);
    let near = sample_chunk_grid(&field, &config, ChunkKey { x: 2, y: 0, z: 2 });
    let far = sample_chunk_grid(&field, &config, ChunkKey { x: 2, y: 0, z: 3 });
    for x in 1..=CHUNK_SIZE + 1 {
        for y in 1..=CHUNK_SIZE + 1 {
            assert_eq!(near.value(x, y, CHUNK_SIZE + 1), far.value(x, y, 1));
        }
    }
}
