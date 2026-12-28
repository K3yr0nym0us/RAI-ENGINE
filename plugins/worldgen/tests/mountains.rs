//! Forma de las montañas: anchas y de cima redondeada desde la versión 2.

use std::f32::consts::PI;

use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::{FeatureKind, Site};

/// Mundo de 512 m con montañas y sin nada que las recorte.
fn config(seed: u32, version: u32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = 512.0;
    config.bounds.length = 512.0;
    config.bounds.height = 70.0;
    config.hills.base.enabled = false;
    config.valleys.base.enabled = false;
    config.plains.base.enabled = false;
    config.cliffs.base.enabled = false;
    config.lakes.base.enabled = false;
    config.rivers.enabled = false;
    config.caves.enabled = false;
    config.terrain.version = version;
    if version >= 2 {
        config.terrain.relief = 1.0;
        config.terrain.erosion = 1.0;
    }
    config
}

/// Radio (m) del área que supera el 90 % y el 50 % de lo que sube la montaña,
/// dividido por esa subida. `None` si la montaña toca el borde o apenas sube.
fn summit_widths(field: &DensityField, site: &Site) -> Option<(f32, f32)> {
    let reach = site.radius * 1.6;
    let side = (reach * 2.0) as usize;
    let heights: Vec<f32> = (0..side * side)
        .map(|i| {
            field.height_at(
                site.pos.x - reach + (i % side) as f32,
                site.pos.y - reach + (i / side) as f32,
            )
        })
        .collect();
    // Pie: altura media de la corona exterior.
    let foot: Vec<f32> = (0..64)
        .map(|i| {
            let angle = i as f32 / 64.0 * 2.0 * PI;
            field.height_at(
                site.pos.x + angle.cos() * reach,
                site.pos.y + angle.sin() * reach,
            )
        })
        .collect();
    let foot = foot.iter().sum::<f32>() / foot.len() as f32;
    let rise = heights.iter().copied().fold(f32::MIN, f32::max) - foot;
    let radius = |share: f32| {
        let above = heights.iter().filter(|&&h| h > foot + rise * share).count();
        (above as f32 / PI).sqrt() / rise
    };
    (rise > 15.0).then(|| (radius(0.9), radius(0.5)))
}

/// Medias de `summit_widths` sobre varias semillas.
fn mean_widths(version: u32) -> (f32, f32) {
    let widths: Vec<(f32, f32)> = (1..9)
        .flat_map(|seed| {
            // Una sola: en una cordillera las faldas vecinas falsean la medida.
            let mut config = config(seed, version);
            config.mountains.base.max_count = 1;
            let field = DensityField::new(&config);
            field
                .plan()
                .sites
                .iter()
                .filter(|site| site.kind == FeatureKind::Mountain)
                .filter_map(|site| summit_widths(&field, site))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(widths.len() >= 4, "solo {} montañas medidas", widths.len());
    let count = widths.len() as f32;
    let sum = widths
        .iter()
        .fold((0.0, 0.0), |sum, w| (sum.0 + w.0, sum.1 + w.1));
    (sum.0 / count, sum.1 / count)
}

#[test]
fn summits_are_wide_and_bases_massive() {
    // El cono de la versión 1 ronda 0,06 y 0,26.
    let (summit, middle) = mean_widths(2);
    assert!(summit > 0.18, "cima estrecha: {summit}");
    assert!(middle > 0.55, "montaña delgada: {middle}");
    let (old_summit, old_middle) = mean_widths(1);
    assert!(summit > old_summit * 2.0, "{summit} frente a {old_summit}");
    assert!(middle > old_middle * 1.5, "{middle} frente a {old_middle}");
}

#[test]
fn massifs_are_deterministic_and_seamless() {
    let config = config(2, 2);
    let field = DensityField::new(&config);
    let again = DensityField::new(&config);
    let site = field
        .plan()
        .sites
        .iter()
        .find(|site| site.kind == FeatureKind::Mountain)
        .expect("montaña");
    assert_eq!(
        field.height_at(site.pos.x, site.pos.y),
        again.height_at(site.pos.x, site.pos.y)
    );
    // El corte entre dos chunks que pasa por la montaña.
    let key = ChunkKey {
        x: (site.pos.x / CHUNK_SIZE as f32) as i32,
        y: (field.height_at(site.pos.x, site.pos.y) / CHUNK_SIZE as f32) as i32,
        z: (site.pos.y / CHUNK_SIZE as f32) as i32,
    };
    let left = sample_chunk_grid(&field, &config, key);
    let right = sample_chunk_grid(
        &field,
        &config,
        ChunkKey {
            x: key.x + 1,
            ..key
        },
    );
    for z in 1..=CHUNK_SIZE + 1 {
        for y in 1..=CHUNK_SIZE + 1 {
            assert_eq!(left.value(CHUNK_SIZE + 1, y, z), right.value(1, y, z));
        }
    }
}

/// Mundo como lo pide el engine: 256 m visibles en el centro de 768 m.
fn framed(seed: u32) -> WorldGenConfig {
    let mut config = config(seed, 2);
    config.bounds.width = 768.0;
    config.bounds.length = 768.0;
    config.bounds.visible_width = 256.0;
    config.bounds.visible_length = 256.0;
    config.bounds.visible_offset_x = 256.0;
    config.bounds.visible_offset_z = 256.0;
    config.mountains.base.max_count = 4;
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

#[test]
fn mountains_form_one_range_on_the_high_side() {
    for seed in 1..13 {
        let field = DensityField::new(&framed(seed));
        let range = mountains(&field);
        assert!(range.len() >= 3, "semilla {seed}: {} montañas", range.len());
        let grade = field.base_heightfield().land_grade();
        for site in &range {
            assert!(grade.along(site.pos) >= 0.5, "semilla {seed}: zona baja");
            assert!(
                site.pos.min_element() >= 256.0 && site.pos.max_element() <= 512.0,
                "semilla {seed}: fuera del mundo visible {}",
                site.pos
            );
        }
        // Todas enlazadas entre sí por faldas que se solapan.
        let mut joined = vec![0usize];
        let mut next = 0;
        while next < joined.len() {
            let from = range[joined[next]];
            next += 1;
            for (i, site) in range.iter().enumerate() {
                if !joined.contains(&i) && from.pos.distance(site.pos) < from.radius + site.radius {
                    joined.push(i);
                }
            }
        }
        assert_eq!(joined.len(), range.len(), "semilla {seed}: separadas");
    }
}

#[test]
fn mountain_feet_blend_into_sloping_ground() {
    let mut worst = 0.0f32;
    for seed in 1..9 {
        let mut config = framed(seed);
        config.terrain.relief = 0.0;
        config.terrain.erosion = 0.0;
        let field = DensityField::new(&config);
        for site in mountains(&field) {
            for ray in 0..48 {
                let angle = ray as f32 / 48.0 * 2.0 * PI;
                let out = glam::Vec2::new(angle.cos(), angle.sin());
                let height = |d: f32| {
                    let p = site.pos + out * d;
                    field.height_at(p.x, p.y)
                };
                // Una pared serían varios metros de golpe; una ladera, menos.
                let mut d = site.radius * 0.7;
                while d < site.radius * 1.7 {
                    let step = (height(d + 0.5) - height(d)).abs();
                    worst = worst.max(step);
                    assert!(step < 1.2, "semilla {seed}: escalón de {step} m a {d} m");
                    d += 0.5;
                }
            }
        }
    }
    println!("mayor paso de 0,5 m en las faldas: {worst} m");
}
