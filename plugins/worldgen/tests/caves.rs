//! F4: cuevas en el plan del mundo: bocas y malla interior.

use rai_worldgen::config::*;
use rai_worldgen::field::DensityField;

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
fn y_pruning_reaches_the_lowest_cave() {
    use rai_worldgen::chunks::{CHUNK_SIZE, active_y_chunks};

    let config = cave_config();
    let field = DensityField::new(&config);
    assert!(!field.plan().caves.is_empty());
    let cell = CHUNK_SIZE as f32 * config.resolution.voxel_size;
    let lowest = field.plan().lowest_carve_y();
    let first = active_y_chunks(&field, &config, 1, 1)
        .first()
        .copied()
        .expect("columna con capas");
    assert!(
        first as f32 * cell <= lowest.max(0.0),
        "la capa {first} no llega al tallado más bajo ({lowest})"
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

#[test]
fn cave_mouth_rock_fades_in_with_depth() {
    use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid_lod};
    use rai_worldgen::mesher::{ROCK_FULL_DEPTH, mesh_chunk, split_uv};

    let config = cave_config();
    let field = DensityField::new(&config);
    let cell = CHUNK_SIZE as f32 * config.resolution.voxel_size;
    for lod in 0..3 {
        let (mut ground, mut blend, mut rock) = (0usize, 0usize, 0usize);
        for system in &field.plan().caves {
            let mouth = system.walk.path[0];
            let key = (mouth / cell).floor().as_ivec3();
            for x in key.x - 1..=key.x + 1 {
                for y in (key.y - 1).max(0)..=key.y + 1 {
                    for z in key.z - 1..=key.z + 1 {
                        let chunk = ChunkKey { x, y, z };
                        let grid = sample_chunk_grid_lod(&field, &config, chunk, lod);
                        let mesh = mesh_chunk(grid);
                        for (p, uv) in mesh.positions.iter().zip(&mesh.uvs) {
                            let (u, weight) = split_uv(uv[0]);
                            assert!((0.0..=1.0).contains(&u));
                            let Some(weight) = weight else { continue };
                            let depth = field.height_at(p[0], p[2]) - p[1];
                            if depth <= 0.05 {
                                // Holgura: la profundidad se interpola en la arista.
                                assert!(weight < 0.5, "roca plena en el borde: {depth} m");
                                ground += 1;
                            } else if weight > 0.05 && weight < 0.95 {
                                blend += 1;
                            } else if depth >= ROCK_FULL_DEPTH {
                                rock += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(ground > 0 && blend > 0 && rock > 0, "LOD {lod}");
    }
}

#[test]
fn a_cave_is_stone_all_over_and_no_triangle_mixes_surfaces() {
    use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
    use rai_worldgen::mesher::{CAVE_INTERIOR_UV_OFFSET, mesh_chunk};

    let config = cave_config();
    let field = DensityField::new(&config);
    let cell = CHUNK_SIZE as f32 * config.resolution.voxel_size;
    let rock = |uv: [f32; 2]| uv[0] >= CAVE_INTERIOR_UV_OFFSET;
    let mut inside = 0usize;
    for system in &field.plan().caves {
        let walk = &system.walk;
        let center = *walk.path.last().unwrap();
        let flat = glam::Vec2::new(center.x, center.z);
        let low = ((center - walk.chamber_radius) / cell).floor().as_ivec3();
        let high = ((center + walk.chamber_radius) / cell).floor().as_ivec3();
        for x in low.x..=high.x {
            for y in low.y.max(0)..=high.y {
                for z in low.z..=high.z {
                    let mesh = mesh_chunk(sample_chunk_grid(&field, &config, ChunkKey { x, y, z }));
                    for tri in mesh.indices.as_chunks::<3>().0 {
                        let marked = tri.iter().filter(|&&i| rock(mesh.uvs[i as usize])).count();
                        assert!(marked == 0 || marked == 3, "triángulo mezclado");
                    }
                    for (p, uv) in mesh.positions.iter().zip(&mesh.uvs) {
                        let p = glam::Vec3::from_array(*p);
                        if glam::Vec2::new(p.x, p.z).distance(flat) < walk.chamber_radius * 0.8
                            && p.y > center.y - 1.0
                            && p.y < field.height_at(p.x, p.z) - 1.0
                        {
                            inside += 1;
                            assert!(rock(*uv), "textura de superficie en la cueva: {p}");
                        }
                    }
                }
            }
        }
    }
    assert!(inside > 0);
}
