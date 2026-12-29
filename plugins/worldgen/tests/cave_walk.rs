//! Caves: a floor that can be walked, and a chamber with
//! spikes and contained pools.

use glam::{Vec2, Vec3};
use rai_worldgen::chunks::{ChunkKey, sample_chunk_grid};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::mesher::mesh_chunk;
use rai_worldgen::planner::{CAVE_GRADE, CaveWalk, SPIKE_BASE};
use rai_worldgen::water::generate_water;

fn config(seed: u32, side: f32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed,
        ..WorldGenConfig::default()
    };
    config.bounds.width = side * 3.0;
    config.bounds.length = side * 3.0;
    config.bounds.visible_width = side;
    config.bounds.visible_length = side;
    config.bounds.visible_offset_x = side;
    config.bounds.visible_offset_z = side;
    config.caves.enabled = true;
    config.caves.max_count = 3;
    config.caves.radius = 3.0;
    config
}

/// Worlds over several sizes, each with the caves of its visible part.
fn worlds(seeds: u32, check: impl Fn(&WorldGenConfig, &DensityField, &CaveWalk)) {
    for side in [128.0, 256.0, 512.0] {
        let mut found = 0;
        for seed in 1..=seeds {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let visible = side..side * 2.0;
            for walk in field.plan().caves.iter().map(|c| &c.walk) {
                let mouth = walk.path[0];
                if visible.contains(&mouth.x) && visible.contains(&mouth.z) {
                    found += 1;
                    check(&config, &field, walk);
                }
            }
        }
        assert!(found > 0, "no caves in worlds of {side} m");
    }
}

/// Height of the floor the mesher sees under `p`.
fn floor_at(field: &DensityField, p: Vec3) -> f32 {
    let (mut low, mut high) = (p.y - 1.0, p.y + 1.0);
    assert!(field.density_at(p.x, low, p.z) > 0.0, "no ground at {p}");
    assert!(field.density_at(p.x, high, p.z) < 0.0, "blocked at {p}");
    for _ in 0..12 {
        let mid = (low + high) * 0.5;
        if field.density_at(p.x, mid, p.z) > 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

#[test]
fn the_way_down_is_gentle_and_clear() {
    const STEP: f32 = 0.5;
    assert!(CAVE_GRADE.atan().to_degrees() < 20.0);
    let steepest = 25.0f32.to_radians().tan() * STEP;
    worlds(8, |_, field, walk| {
        let mouth = walk.path[0];
        assert!((field.height_at(mouth.x, mouth.z) - mouth.y).abs() < 0.05);
        let mut last: Option<f32> = None;
        for pair in walk.path.windows(2) {
            let steps = (pair[0].distance(pair[1]) / STEP).ceil().max(1.0);
            let ahead = (pair[1] - pair[0]).with_y(0.0).normalize_or_zero();
            let side = Vec3::new(-ahead.z, 0.0, ahead.x);
            for i in 0..steps as u32 {
                let p = pair[0].lerp(pair[1], i as f32 / steps);
                let floor = floor_at(field, p);
                assert!((floor - p.y).abs() < 0.3, "floor {floor} at {p}");
                if let Some(last) = last {
                    assert!((floor - last).abs() <= steepest, "step at {p}");
                }
                last = Some(floor);
                // Head room for the widest capsule, a little to each side too.
                for offset in [-0.8, 0.0, 0.8] {
                    for up in [0.6, 1.4, 2.2] {
                        let q = p + side * offset + Vec3::Y * up;
                        assert!(field.density_at(q.x, q.y, q.z) < 0.0, "rock at {q}");
                    }
                }
            }
        }
    });
}

#[test]
fn spikes_and_pools_stay_in_the_chamber() {
    worlds(8, |_, field, walk| {
        let center = *walk.path.last().unwrap();
        let flat = |p: Vec3| Vec2::new(p.x, p.z).distance(Vec2::new(center.x, center.z));
        assert!(!walk.spikes.is_empty());
        for spike in &walk.spikes {
            assert!(flat(spike.base) + SPIKE_BASE < walk.chamber_radius + 1.0);
            // Rock along its axis, joined to the floor or the ceiling.
            let grow = if spike.hanging { -1.0 } else { 1.0 };
            for part in [0.1, 0.35, 0.7] {
                let q = spike.base + Vec3::Y * grow * spike.length * part;
                assert!(
                    field.density_at(q.x, q.y, q.z) > 0.0,
                    "spike broken at {q} {spike:?}"
                );
            }
        }
        for pool in &walk.pools {
            assert!(flat(pool.center) + pool.radius < walk.chamber_radius);
        }
    });
}

#[test]
fn spikes_end_in_a_point() {
    let checked = std::cell::Cell::new(0);
    worlds(8, |_, field, walk| {
        for spike in &walk.spikes {
            // A stalactite over a stalagmite may join into a column.
            let xz = |p: Vec3| Vec2::new(p.x, p.z);
            let close = |other: &&rai_worldgen::planner::CaveSpike| {
                xz(other.base).distance(xz(spike.base)) < SPIKE_BASE * 2.0
            };
            if walk.spikes.iter().filter(close).count() > 1 {
                continue;
            }
            let grow = if spike.hanging { -1.0 } else { 1.0 };
            let near_tip = spike.base + Vec3::Y * grow * spike.length * 0.9;
            let open = |p: Vec3| field.density_at(p.x, p.y, p.z) < 0.0;
            // Only tips with air around: short ones may sit in the rough wall.
            if !open(near_tip + Vec3::X * 1.5) || !open(near_tip - Vec3::X * 1.5) {
                continue;
            }
            checked.set(checked.get() + 1);
            assert!(open(near_tip + Vec3::X * 0.3), "blunt tip {spike:?}");
        }
    });
    assert!(checked.get() > 0);
}

#[test]
fn pools_hold_their_water() {
    let worlds_with_water = std::cell::Cell::new(0);
    worlds(8, |config, field, walk| {
        if walk.pools.is_empty() {
            return;
        }
        let water = generate_water(field, config);
        let cell = water.cell_size;
        let wet = |x: i32, z: i32| water.columns.iter().find(|c| (c.x, c.z) == (x, z));
        for pool in &walk.pools {
            let mut columns = 0;
            for column in &water.columns {
                let p = Vec2::new(column.x as f32 + 0.5, column.z as f32 + 0.5) * cell;
                if p.distance(Vec2::new(pool.center.x, pool.center.z)) >= pool.radius {
                    continue;
                }
                columns += 1;
                assert!(column.level < pool.center.y && column.floor < column.level);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (x, z) = (column.x + dx, column.z + dz);
                    if wet(x, z).is_none() {
                        let n = Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * cell;
                        assert!(
                            field.density_at(n.x, column.level - 0.06, n.y) > 0.0,
                            "water spills at {n}"
                        );
                    }
                }
            }
            assert!(columns > 0, "dry pool at {}", pool.center);
            worlds_with_water.set(worlds_with_water.get() + 1);
        }
    });
    assert!(worlds_with_water.get() > 0);
}

#[test]
fn caves_are_deterministic_and_seamless() {
    let config = config(5, 256.0);
    let (a, b) = (DensityField::new(&config), DensityField::new(&config));
    let walk = a.plan().caves.iter().map(|c| &c.walk).next().unwrap();
    let other = b.plan().caves.iter().map(|c| &c.walk).next().unwrap();
    assert_eq!(format!("{walk:?}"), format!("{other:?}"));
    let center = *walk.path.last().unwrap();
    let key = ChunkKey {
        x: (center.x / 32.0).floor() as i32,
        y: (center.y / 32.0).floor() as i32,
        z: (center.z / 32.0).floor() as i32,
    };
    let mesh = |field: &DensityField| mesh_chunk(sample_chunk_grid(field, &config, key));
    assert_eq!(mesh(&a).geometry_hash(), mesh(&b).geometry_hash());
    // Neighbouring chunks sample the same values on their shared face.
    let next = ChunkKey {
        x: key.x + 1,
        ..key
    };
    let (here, there) = (
        sample_chunk_grid(&a, &config, key),
        sample_chunk_grid(&a, &config, next),
    );
    let (dim, pad) = (here.dim as usize, here.pad as usize);
    for z in pad..dim - pad {
        for y in pad..dim - pad {
            let row = z * dim * dim + y * dim;
            assert_eq!(here.data[row + dim - 1 - pad], there.data[row + pad]);
        }
    }
}
