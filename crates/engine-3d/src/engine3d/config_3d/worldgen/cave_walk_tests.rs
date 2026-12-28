//! The default character walks the generator's caves, chamber to mouth and
//! back, on the collision mesh of its chunks.

use glam::{Vec2, Vec3};
use rai_worldgen::chunks::{CHUNK_SIZE, ChunkKey, sample_chunk_grid};
use rai_worldgen::config::WorldGenConfig;
use rai_worldgen::field::DensityField;
use rai_worldgen::mesher::mesh_chunk;
use rai_worldgen::planner::CaveWalk;
use rapier3d::prelude::Vector;

use crate::engine3d::config_3d::character_anchor::{
    PLAY_CHARACTER_BODY_HEIGHT, PLAY_CHARACTER_COLLIDER_RADIUS,
    PLAY_CHARACTER_COLLISION_RADIUS_MAX, PLAY_CHARACTER_GROUND_PROBE,
};
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ecs::World;

fn config(seed: u64, side: f32) -> WorldGenConfig {
    let mut config = WorldGenConfig {
        seed: seed.try_into().expect("seed"),
        ..WorldGenConfig::default()
    };
    config.terrain.version = 2;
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

/// Static colliders for the chunks around one cave, as `tick.rs` builds them.
fn collide(field: &DensityField, config: &WorldGenConfig, walk: &CaveWalk) -> PhysicsWorld {
    let reach = Vec3::splat(walk.chamber_radius + 4.0);
    let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
    for &p in &walk.path {
        min = min.min(p - reach);
        max = max.max(p + reach + Vec3::Y * walk.chamber_height);
    }
    let size = CHUNK_SIZE as f32 * config.resolution.voxel_size;
    let cell = |v: f32| (v / size).floor() as i32;
    let mut physics = PhysicsWorld::new();
    let mut ecs = World::new();
    for x in cell(min.x)..=cell(max.x) {
        for y in cell(min.y)..=cell(max.y) {
            for z in cell(min.z)..=cell(max.z) {
                let key = ChunkKey { x, y, z };
                let mesh = mesh_chunk(sample_chunk_grid(field, config, key));
                let points = mesh
                    .positions
                    .iter()
                    .map(|p| Vector::new(p[0], p[1], p[2]))
                    .collect();
                let tris = mesh
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[a, b, c]| {
                        let at = |i: u32| Vec3::from_array(mesh.positions[i as usize]);
                        let out = |i: u32| Vec3::from_array(mesh.normals[i as usize]);
                        let face = (at(b) - at(a)).cross(at(c) - at(a));
                        if face.dot(out(a) + out(b) + out(c)) < 0.0 {
                            [a, c, b]
                        } else {
                            [a, b, c]
                        }
                    })
                    .collect();
                let entity = ecs.spawn(Some("chunk"));
                physics.set_entity_static_trimesh(entity, [0.0; 3], points, tris);
            }
        }
    }
    physics.step(1.0 / 60.0, &mut ecs, &[]);
    physics
}

/// Walks through `points` like the play controller does, without jumping.
/// Returns where it got stuck.
fn follow(
    physics: &mut PhysicsWorld,
    points: &[Vec3],
    speed: f32,
    radius: f32,
) -> Result<Vec3, (usize, Vec3)> {
    let half = PhysicsWorld::capsule_half_height_from_scale(PLAY_CHARACTER_BODY_HEIGHT, radius);
    let gravity = physics.gravity_magnitude();
    let dt = 1.0 / 60.0;
    let mut feet = points[0] + Vec3::Y * 0.3;
    let (mut fall, mut on_floor) = (0.0f32, false);
    for (index, target) in points.iter().enumerate().skip(1) {
        let mut frames = 0;
        loop {
            let flat = Vec2::new(target.x - feet.x, target.z - feet.z);
            if flat.length() < 0.6 {
                break;
            }
            if frames > 240 {
                return Err((index, feet));
            }
            frames += 1;
            fall = if on_floor { 0.0 } else { fall - gravity * dt };
            let heading = flat.normalize() * speed;
            let velocity = Vec3::new(heading.x, fall, heading.y);
            (feet, on_floor) = physics.move_character_capsule_at_feet(
                feet,
                Vec3::Y,
                velocity,
                dt,
                radius,
                half,
                PLAY_CHARACTER_GROUND_PROBE,
                &[],
            );
        }
    }
    Ok(feet)
}

#[test]
fn every_cave_can_be_walked_in_and_out() {
    let (mut walked, mut stuck) = (0, Vec::new());
    for side in [128.0, 256.0, 512.0] {
        for seed in 1..=8 {
            let config = config(seed, side);
            let field = DensityField::new(&config);
            let visible = side..side * 2.0;
            let caves = field
                .plan()
                .caves
                .iter()
                .filter_map(|c| c.walk.as_ref())
                .filter(|w| visible.contains(&w.path[0].x) && visible.contains(&w.path[0].z))
                .take(2);
            for walk in caves {
                let mut physics = collide(&field, &config, walk);
                let inward = walk.path.clone();
                let mut outward = inward.clone();
                outward.reverse();
                // And on from the mouth into the open, some way or other.
                let mouth = inward[0];
                let leaves = (0..16).any(|k| {
                    let turn = k as f32 / 16.0 * std::f32::consts::TAU;
                    let (x, z) = (mouth.x + turn.cos() * 6.0, mouth.z + turn.sin() * 6.0);
                    let away = Vec3::new(x, field.height_at(x, z), z);
                    follow(
                        &mut physics,
                        &[mouth, away],
                        4.0,
                        PLAY_CHARACTER_COLLIDER_RADIUS,
                    )
                    .is_ok_and(|feet| (feet.y - away.y).abs() < 1.5)
                });
                if !leaves {
                    stuck.push(format!("{side} {seed}: no way out of the mouth at {mouth}"));
                }
                // Walking pace and sprint, with the thinnest and widest capsule.
                for (speed, radius) in [
                    (4.0, PLAY_CHARACTER_COLLIDER_RADIUS),
                    (8.0, PLAY_CHARACTER_COLLISION_RADIUS_MAX),
                ] {
                    for (name, route) in [("out", &outward), ("in", &inward)] {
                        walked += 1;
                        match follow(&mut physics, route, speed, radius) {
                            Ok(feet) => {
                                let end = route[route.len() - 1];
                                if (feet.y - end.y).abs() > 1.0 {
                                    stuck.push(format!("{side} {seed} {name}: {feet} vs {end}"));
                                }
                            }
                            Err((i, feet)) => stuck.push(format!(
                                "{side} {seed} {name} speed {speed}: point {i}/{} at {feet}, floor {}",
                                route.len(),
                                route[i]
                            )),
                        }
                    }
                }
            }
        }
    }
    println!("cave walks: {walked}, stuck: {}", stuck.len());
    assert!(walked >= 80, "too few caves walked: {walked}");
    assert!(stuck.is_empty(), "{:#?}", &stuck[..stuck.len().min(8)]);
}
