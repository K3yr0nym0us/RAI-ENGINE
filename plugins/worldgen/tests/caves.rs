//! F4: cuevas en el plan del mundo: bocas, roca añadida y malla interior.

use rai_worldgen::config::*;
use rai_worldgen::field::DensityField;
use rai_worldgen::planner::FeaturePlan;

fn cave_config() -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed: 1234,
        ..WorldGenConfig::default()
    };
    config.bounds.width = 512.0;
    config.bounds.length = 512.0;
    config.bounds.height = 128.0;
    config.mountains.base.enabled = true;
    config.mountains.base.max_count = 4;
    config.hills.base.enabled = false;
    config.cliffs.base.enabled = true;
    config.cliffs.base.max_count = 6;
    config.lakes.base.enabled = false;
    config.rivers.enabled = false;
    config.caves.enabled = true;
    config.caves.max_count = 6;
    config.caves.radius = 3.0;
    config
}

#[test]
fn caves_start_on_high_ground() {
    let config = cave_config();
    let field = DensityField::new(&config);
    let plan = field.plan();
    assert!(
        !plan.caves.is_empty(),
        "el mundo de prueba debe generar cuevas"
    );
    let floor = rai_worldgen::config::plains_height() + 6.0;
    let high: Vec<_> = plan
        .sites
        .iter()
        .filter(|site| {
            matches!(
                site.kind,
                rai_worldgen::planner::FeatureKind::Mountain
                    | rai_worldgen::planner::FeatureKind::Hill
                    | rai_worldgen::planner::FeatureKind::Cliff
            )
        })
        .collect();
    for system in &plan.caves {
        let mouth = system.segments[0].a;
        let surface = field.height_at(mouth.x, mouth.z);
        let on_high_site = high.iter().any(|site| {
            (glam::Vec2::new(mouth.x, mouth.z) - site.pos).length() <= site.radius * 1.15
        });
        assert!(
            surface >= floor || on_high_site,
            "la boca debe nacer en zona alta ({surface} m, piso {floor})"
        );
    }
}

#[test]
fn cliff_overhangs_add_solid_above_terrain() {
    let config = cave_config();
    let field = DensityField::new(&config);
    let base = field.base_heightfield();
    let plan = FeaturePlan::generate(&config, base);
    let cliffs: Vec<_> = plan
        .sites
        .iter()
        .filter(|s| s.kind == rai_worldgen::planner::FeatureKind::Cliff)
        .collect();
    assert!(
        !cliffs.is_empty(),
        "el mundo de prueba debe generar acantilados"
    );

    // En la zona del acantilado, la roca aditiva debe crear sólido por encima
    // de la superficie natural (overhang) cerca de algún punto.
    let mut solid_above = 0;
    for site in &cliffs {
        for k in 0..32u32 {
            let angle = k as f32 * 0.196;
            let r = site.radius * 0.5 * (1.0 + (k % 3) as f32 * 0.25);
            let x = site.pos.x + angle.cos() * r;
            let z = site.pos.y + angle.sin() * r;
            let surface = field.height_at(x, z);
            let d = field.density_at(x, surface + 0.7, z);
            if d > 0.0 {
                solid_above += 1;
                break;
            }
        }
    }
    assert!(
        solid_above > 0,
        "los acantilados deben generar roca aditiva sobre la superficie (overhangs)"
    );
    let _ = base;
}

#[test]
fn carving_preserves_determinism_of_meshes() {
    use rai_worldgen::chunks::{ChunkKey, sample_chunk_grid};
    use rai_worldgen::mesher::mesh_chunk;

    let config = cave_config();
    let field = DensityField::new(&config);
    let chunk = ChunkKey { x: 4, y: 0, z: 3 };
    let a = mesh_chunk(sample_chunk_grid(&field, &config, chunk));
    let field_b = DensityField::new(&config);
    let b = mesh_chunk(sample_chunk_grid(&field_b, &config, chunk));
    assert_eq!(
        a.geometry_hash(),
        b.geometry_hash(),
        "el carving debe ser determinista entre instancias del campo"
    );
}

#[test]
fn y_pruning_reaches_below_the_surface_when_caves_are_deep() {
    use rai_worldgen::chunks::active_y_chunks;

    let mut config = WorldGenConfig::default();
    config.bounds.width = 256.0;
    config.bounds.length = 256.0;
    config.bounds.height = 256.0;
    config.resolution.voxel_size = 1.0;
    config.mountains.base.enabled = false;
    config.hills.base.enabled = false;
    config.caves.enabled = false;
    let field = DensityField::new(&config);
    let shallow = active_y_chunks(&field, &config, 1, 1);
    config.caves.enabled = true;
    config.caves.depth_max = 50.0;
    let deep = active_y_chunks(&field, &config, 1, 1);
    assert_eq!(
        shallow.first().copied(),
        Some(0),
        "el suelo a unos metros ya ocupa la primera capa ({shallow:?})"
    );
    let deep_first = deep.first().copied().expect("columna con cuevas");
    assert!(
        deep_first < 0,
        "una cueva profunda debe abrir capas bajo el piso ({deep:?})"
    );
}

fn river_clearance(pos: glam::Vec2, river: &rai_worldgen::planner::RiverPath) -> f32 {
    let mut best = f32::MAX;
    for pair in river.points.windows(2) {
        let a = pair[0].0;
        let b = pair[1].0;
        let ab = b - a;
        let len2 = ab.length_squared();
        let t = if len2 <= f32::EPSILON {
            0.0
        } else {
            ((pos - a).dot(ab) / len2).clamp(0.0, 1.0)
        };
        best = best.min((pos - (a + ab * t)).length());
    }
    best
}

#[test]
fn caves_do_not_overlap_rivers() {
    let mut config = cave_config();
    config.rivers.enabled = true;
    config.rivers.max_count = 4;
    let field = DensityField::new(&config);
    let plan = field.plan();
    if plan.rivers.is_empty() || plan.caves.is_empty() {
        return;
    }
    let gap = config.caves.radius + 4.0;
    for system in &plan.caves {
        for segment in &system.segments {
            let pos = glam::Vec2::new(segment.a.x, segment.a.z);
            for river in &plan.rivers {
                let d = river_clearance(pos, river);
                assert!(
                    d > river.width + gap,
                    "cueva a {d} m de un río (ancho {} + hueco {gap})",
                    river.width
                );
            }
        }
    }
}

#[test]
fn cave_interior_mesh_marks_rock_uv() {
    use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
    use rai_worldgen::mesher::{CAVE_INTERIOR_UV_OFFSET, mesh_chunk};

    let config = cave_config();
    let field = DensityField::new(&config);
    let plan = field.plan();
    let voxel = config.resolution.voxel_size;
    let cell = CHUNK_SIZE as f32 * voxel;
    let mut meshed = 0usize;
    let mut marked = 0usize;
    'caves: for system in &plan.caves {
        for &point in system.walk.path.iter().rev() {
            let key = ChunkKey {
                x: (point.x / cell).floor() as i32,
                y: (point.y / cell).floor() as i32,
                z: (point.z / cell).floor() as i32,
            };
            let mesh = mesh_chunk(sample_chunk_grid(&field, &config, key));
            if mesh.uvs.is_empty() {
                continue;
            }
            meshed += 1;
            marked = mesh
                .uvs
                .iter()
                .filter(|uv| uv[0] >= CAVE_INTERIOR_UV_OFFSET - 0.01)
                .count();
            if marked > 0 {
                break 'caves;
            }
        }
    }
    assert!(meshed > 0, "debe haber malla en un tramo interior");
    assert!(marked > 0, "el interior de la cueva debe marcar UV de roca");
}

#[test]
fn open_hillsides_are_not_painted_as_cave_rock() {
    use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
    use rai_worldgen::mesher::{CAVE_INTERIOR_UV_OFFSET, mesh_chunk};

    let mut config = WorldGenConfig {
        seed: 1,
        ..WorldGenConfig::default()
    };
    config.caves.enabled = false;
    let field = DensityField::new(&config);
    let across = (config.bounds.width / (CHUNK_SIZE as f32 * config.resolution.voxel_size)) as i32;
    let mut marked = 0usize;
    for x in 0..across {
        for z in 0..across {
            for y in -2..3 {
                let mesh = mesh_chunk(sample_chunk_grid(&field, &config, ChunkKey { x, y, z }));
                // Gentle ground only: steep walls may be rock on purpose.
                marked += mesh
                    .uvs
                    .iter()
                    .zip(&mesh.normals)
                    .filter(|(uv, normal)| {
                        uv[0] >= CAVE_INTERIOR_UV_OFFSET - 0.01
                            && glam::Vec3::from_array(**normal).normalize_or_zero().y > 0.7
                    })
                    .count();
            }
        }
    }
    assert_eq!(marked, 0);
}
