//! A character must not notice where one terrain chunk ends and the next one
//! starts.

use glam::Vec3;
use rapier3d::prelude::Vector;

use super::PhysicsWorld;
use crate::engine3d::ecs::World;

const RADIUS: f32 = 0.35;
const HEIGHT: f32 = 1.7;

type Ground = fn(f32, f32) -> f32;

/// Adds a heightfield-like mesh covering `x0..x0 + cells` by `-8..8`, with 1 m
/// cells, as one static trimesh entity.
fn chunk(
    physics: &mut PhysicsWorld,
    ecs: &mut World,
    x0: i32,
    cells: i32,
    height: impl Fn(f32, f32) -> f32,
) {
    let (nx, nz) = (cells + 1, 17);
    let mut points = Vec::new();
    for z in 0..nz {
        for x in 0..nx {
            let (wx, wz) = ((x0 + x) as f32, (z - 8) as f32);
            points.push(Vector::new(x as f32, height(wx, wz), wz));
        }
    }
    let mut triangles = Vec::new();
    for z in 0..nz - 1 {
        for x in 0..nx - 1 {
            let i = (z * nx + x) as u32;
            let j = i + nx as u32;
            triangles.push([i, j, i + 1]);
            triangles.push([i + 1, j, j + 1]);
        }
    }
    let entity = ecs.spawn(Some("TerrainChunk"));
    physics.set_entity_static_trimesh(entity, [x0 as f32, 0.0, 0.0], points, triangles);
}

/// Height of the triangulated mesh, which is what the character walks on.
fn surface(height: Ground, x: f32, z: f32) -> f32 {
    let (ix, iz) = (x.floor(), z.floor());
    let (u, v) = (x - ix, z - iz);
    let at = |dx: f32, dz: f32| height(ix + dx, iz + dz);
    if u + v <= 1.0 {
        at(0.0, 0.0) * (1.0 - u - v) + at(1.0, 0.0) * u + at(0.0, 1.0) * v
    } else {
        at(1.0, 1.0) * (u + v - 1.0) + at(0.0, 1.0) * (1.0 - u) + at(1.0, 0.0) * (1.0 - v)
    }
}

/// Feet position after every frame of walking from `x = -4` towards `dir`,
/// with the same gravity rule as the play controller.
fn walk(
    split: bool,
    height: impl Fn(f32, f32) -> f32 + Copy,
    dir: Vec3,
    speed: f32,
    dt: f32,
) -> Vec<Vec3> {
    let mut physics = PhysicsWorld::new();
    let mut ecs = World::new();
    if split {
        chunk(&mut physics, &mut ecs, -8, 8, height);
        chunk(&mut physics, &mut ecs, 0, 8, height);
    } else {
        chunk(&mut physics, &mut ecs, -8, 16, height);
    }
    let half_height = PhysicsWorld::capsule_half_height_from_scale(HEIGHT, RADIUS);
    let start = Vec3::new(-4.0 * dir.x.signum(), 0.0, 0.3);
    let mut feet = Vec3::new(start.x, height(start.x, start.z) + 0.05, start.z);
    let mut fall = 0.0f32;
    let mut on_floor = false;
    let mut path = Vec::new();
    for _ in 0..(8.0 / (speed * dt * dir.x.abs())) as usize {
        physics.step(dt, &mut ecs, &[]);
        if on_floor {
            fall = 0.0;
        } else {
            fall -= 9.81 * dt;
        }
        (feet, on_floor) = physics.move_character_capsule_at_feet(
            feet,
            Vec3::Y,
            dir * speed + Vec3::Y * fall,
            dt,
            RADIUS,
            half_height,
            0.1,
            &[],
        );
        path.push(feet);
    }
    path
}

fn flat(_: f32, _: f32) -> f32 {
    0.0
}
fn uphill(x: f32, _: f32) -> f32 {
    x * 0.3
}
fn downhill(x: f32, _: f32) -> f32 {
    -x * 0.3
}
fn rough(x: f32, z: f32) -> f32 {
    (x * 1.3).sin() * 0.25 + (z * 0.9).cos() * 0.2 + (x * z * 0.37).sin() * 0.1
}

#[test]
fn two_chunks_walk_like_one() {
    let grounds: [(&str, Ground); 4] = [
        ("flat", flat),
        ("uphill", uphill),
        ("downhill", downhill),
        ("rough", rough),
    ];
    let mut failures = Vec::new();
    for (name, height) in grounds {
        for dir in [Vec3::X, -Vec3::X, Vec3::new(1.0, 0.0, 0.4).normalize()] {
            for speed in [1.5, 4.0, 12.0] {
                for dt in [1.0 / 144.0, 1.0 / 60.0, 0.05] {
                    let whole = walk(false, height, dir, speed, dt);
                    let split = walk(true, height, dir, speed, dt);
                    let worst = whole
                        .iter()
                        .zip(&split)
                        .map(|(a, b)| (a.distance(*b), *a, *b))
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .expect("frames");
                    if worst.0 > 0.01 {
                        failures.push(format!(
                            "{name} dir={dir:?} v={speed} dt={dt:.4}: {:.3} m, one={:?} two={:?}",
                            worst.0, worst.1, worst.2
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn walking_never_stalls_or_leaves_the_ground() {
    let grounds: [(&str, Ground); 4] = [
        ("flat", flat),
        ("uphill", uphill),
        ("downhill", downhill),
        ("rough", rough),
    ];
    let (speed, dt) = (4.0, 1.0 / 60.0);
    for (name, height) in grounds {
        for split in [false, true] {
            let path = walk(split, height, Vec3::X, speed, dt);
            for step in path.windows(2) {
                let (from, to) = (step[0], step[1]);
                assert!(
                    to.x - from.x > speed * dt * 0.6,
                    "{name} split={split}: stalled at {from:?}"
                );
                // The rounded bottom rests a few centimetres above a slope.
                let gap = to.y - surface(height, to.x, to.z);
                assert!(
                    (-0.02..0.1).contains(&gap),
                    "{name} split={split}: {gap} m off the ground at {to:?}"
                );
            }
        }
    }
}
