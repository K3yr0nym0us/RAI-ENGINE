use glam::Vec3;

use super::super::*;
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ecs::World;
use crate::engine3d::ipc::SaveParticleEmitterSnapshot;

const CS: f32 = 0.5;
const CAMERA: Vec3 = Vec3::new(0.0, 3.0, 0.0);

struct Scene {
    water: WaterSystem,
    physics: PhysicsWorld,
    ecs: World,
}

impl Scene {
    fn new() -> Self {
        Self {
            water: WaterSystem::default(),
            physics: PhysicsWorld::new(),
            ecs: World::new(),
        }
    }

    /// Static box; returns its entity so it can be moved or removed.
    fn boxed(&mut self, center: [f32; 3], half: [f32; 3]) -> u32 {
        let entity = self.ecs.spawn(Some("Box"));
        self.physics
            .set_entity_physics(entity, true, "static", center, half);
        entity
    }

    /// Basin with a floor at `floor_y` and an inner area of `size`×`size` cells
    /// starting at the origin. Returns the +X wall.
    fn basin(&mut self, floor_y: f32, size: i32) -> u32 {
        let side = size as f32 * CS;
        let mid = side * 0.5;
        let y = floor_y + 1.0;
        self.boxed([mid, floor_y - 0.25, mid], [mid + CS, 0.25, mid + CS]);
        self.boxed([-0.25, y, mid], [0.25, 1.0, mid + CS]);
        self.boxed([mid, y, -0.25], [mid + CS, 1.0, 0.25]);
        self.boxed([mid, y, side + 0.25], [mid + CS, 1.0, 0.25]);
        self.boxed([side + 0.25, y, mid], [0.25, 1.0, mid + CS])
    }

    fn add(&mut self, id: u64, position: [f32; 3]) {
        self.water.add_source(id, position, CS);
        self.water.run_step(&self.physics);
    }

    /// One 5 Hz tick as the engine runs it; `true` = the mesh is rebuilt.
    fn tick(&mut self) -> bool {
        self.water.tick_accum = TICK_INTERVAL - 0.01;
        self.water.advance(&self.physics, 0.02, CAMERA).is_some()
    }

    fn settle(&mut self) -> usize {
        for tick in 1..=300 {
            self.tick();
            if self.water.is_asleep() {
                return tick;
            }
        }
        panic!("water never fell asleep");
    }

    fn volume(&self) -> u32 {
        let poured: u32 = self.water.cells.values().map(|&l| l as u32 + 1).sum();
        poured + self.water.reservoir.values().sum::<u32>()
    }

    fn lowest_cell(&self) -> i32 {
        self.water.cells.keys().map(|c| c.1).min().unwrap()
    }
}

#[test]
fn resting_water_sleeps_and_does_no_work() {
    let mut scene = Scene::new();
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();
    let steps = scene.water.stats().steps;
    for _ in 0..50 {
        assert!(!scene.tick(), "resting water must not be re-meshed");
        // Frames between ticks do not touch the mesh either.
        assert_eq!(scene.water.advance(&scene.physics, 0.016, CAMERA), None);
    }
    assert_eq!(
        scene.water.stats().steps,
        steps,
        "no simulation while asleep"
    );
}

#[test]
fn sources_and_geometry_wake_the_water() {
    let mut scene = Scene::new();
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();

    scene.water.add_source(2, [6.25, 0.25, 0.25], CS);
    assert!(scene.water.run_step(&scene.physics), "adding a source");
    scene.settle();
    scene.water.remove_source(2);
    assert!(scene.water.run_step(&scene.physics), "removing a source");
    scene.settle();

    let wall = scene.boxed([0.75, 0.5, 0.25], [0.25, 0.5, 0.25]);
    assert!(scene.tick(), "a new object wakes the water");
    scene.settle();
    scene
        .physics
        .set_entity_physics(wall, true, "static", [-0.75, 0.5, 0.25], [0.25, 0.5, 0.25]);
    assert!(scene.tick(), "moving it wakes the water");
    scene.settle();
    scene.physics.remove_entity_body(wall);
    assert!(scene.tick(), "deleting it wakes the water");
    scene.settle();

    scene.boxed([50.0, 0.5, 50.0], [0.5, 0.5, 0.5]);
    assert!(!scene.tick(), "a far object is not relevant");
    assert!(scene.water.is_asleep());
}

#[test]
fn object_placed_in_water_displaces_it_and_keeps_the_volume() {
    let mut scene = Scene::new();
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();
    let volume = scene.volume();
    scene.boxed([0.25, 0.5, 0.25], [0.25, 0.5, 0.25]);
    scene.settle();
    assert!(!scene.water.cells.contains_key(&(0, 0, 0)));
    assert_eq!(scene.volume(), volume);
}

#[test]
fn moved_wall_is_noticed() {
    let mut scene = Scene::new();
    let wall = scene.basin(0.0, 4);
    for (id, x) in [(1, 0.25), (2, 1.25)] {
        scene.add(id, [x, 0.25, 0.25]);
    }
    scene.settle();
    assert!(scene.water.cells.keys().all(|c| c.0 < 4));
    scene.physics.remove_entity_body(wall);
    scene.settle();
    assert!(
        scene.water.cells.keys().any(|c| c.0 >= 4),
        "water flows out"
    );
}

#[test]
fn water_stays_below_height_zero() {
    let mut scene = Scene::new();
    scene.basin(-3.0, 4);
    scene.add(1, [0.75, -2.75, 0.75]);
    scene.settle();
    assert_eq!(scene.lowest_cell(), -6);
    assert_eq!(scene.volume(), SOURCE_VOLUME);
}

#[test]
fn water_over_nothing_below_zero_does_not_fall_forever() {
    let mut scene = Scene::new();
    scene.add(1, [0.25, -4.75, 0.25]);
    scene.settle();
    assert_eq!(scene.lowest_cell(), -10);
}

#[test]
fn ceiling_above_the_water_is_not_its_floor() {
    let mut scene = Scene::new();
    scene.boxed([0.0, 4.0, 0.0], [5.0, 0.25, 5.0]);
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();
    assert!(!scene.water.cells.is_empty());
    assert!(scene.water.cells.keys().all(|c| c.1 == 0));
}

#[test]
fn terrain_raised_over_the_water_lifts_it() {
    use rapier3d::prelude::Vector;
    let mut scene = Scene::new();
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();
    let entity = scene.ecs.spawn(Some("Chunk"));
    let vertices = vec![
        Vector::new(-20.0, 0.0, -20.0),
        Vector::new(-20.0, 0.0, 20.0),
        Vector::new(20.0, 0.0, 20.0),
        Vector::new(20.0, 0.0, -20.0),
    ];
    scene.physics.set_entity_static_trimesh(
        entity,
        [0.0, 2.0, 0.0],
        vertices,
        vec![[0, 1, 2], [0, 2, 3]],
    );
    scene.settle();
    assert!(scene.lowest_cell() >= 4, "water ends up on the new ground");
    assert_eq!(scene.volume(), SOURCE_VOLUME);
}

#[test]
fn full_contained_pool_is_drawn_whole() {
    const SIZE: i32 = 8;
    let mut scene = Scene::new();
    scene.basin(0.0, SIZE);
    scene.add(1, [0.25, 0.25, 0.25]);
    scene.settle();
    // Every cell full: the radius derived from levels used to collapse to one.
    for x in 0..SIZE {
        for z in 0..SIZE {
            scene.water.cells.insert((x, 0, z), 7);
            scene.water.prev_units.insert((x, 0, z), 8);
        }
    }
    scene.water.refresh_query_cache();
    scene.water.dirty = true;
    scene.water.run_step(&scene.physics);
    let (vertices, indices, _, _) = scene.water.build_mesh(&scene.water.floor_cache, 1.0, 1);
    let area: f32 = indices
        .chunks(3)
        .map(|t| {
            let p = |i: u32| Vec3::from(vertices[i as usize].position);
            (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).y.abs() * 0.5
        })
        .sum();
    let side = SIZE as f32 * CS;
    assert!(area >= side * side - 0.01, "area {area}");
    assert!(
        vertices.iter().all(|v| v.position[1] <= CS + 0.03),
        "the surface must not climb the walls"
    );
}

#[test]
fn liquid_properties_survive_save_and_load() {
    let mut water = WaterSystem::default();
    water.add_liquid_source(7, [1.0, 2.0, 3.0], 1.0, [0.9, 0.2, 0.4], 0.7, 0.0);
    let mut saved = Vec::new();
    water.export_into(&mut saved);
    let json = serde_json::to_string(&saved).unwrap();
    let loaded: Vec<SaveParticleEmitterSnapshot> = serde_json::from_str(&json).unwrap();

    let mut restored = WaterSystem::default();
    restored.add_source(99, [0.0; 3], CS);
    restored.restore(&loaded);
    assert_eq!(restored.sources().len(), 1);
    assert_eq!(restored.color, [0.9, 0.2, 0.4]);
    assert_eq!(restored.viscosity, 0.7);
    assert_eq!(restored.cohesion, 0.0);
    assert_eq!(restored.cell_size(), 1.0);
}

/// Cost of one tick of a resting puddle: the previous code simulated and
/// rebuilt the mesh every tick, now it only compares static geometry.
#[test]
#[ignore = "manual measurement"]
fn resting_water_perf_measure() {
    let mut scene = Scene::new();
    for i in 0..200 {
        scene.boxed([20.0 + i as f32 * 2.0, 0.5, 20.0], [0.5, 0.5, 0.5]);
    }
    for i in 0..16u64 {
        scene.add(
            i + 1,
            [
                (i % 4) as f32 * 4.0 + 0.25,
                0.25,
                (i / 4) as f32 * 4.0 + 0.25,
            ],
        );
    }
    let ticks = scene.settle();
    const N: u32 = 200;
    let floors = scene.water.floor_cache.clone();
    let start = std::time::Instant::now();
    for _ in 0..N {
        scene.water.step(&floors);
        std::hint::black_box(scene.water.build_mesh(&floors, 0.0, 1));
    }
    let before = start.elapsed() / N;
    scene.water.dirty = false;
    let start = std::time::Instant::now();
    for _ in 0..N {
        assert!(!scene.tick());
    }
    let after = start.elapsed() / N;
    let (vertices, _, _, _) = scene.water.build_mesh(&floors, 0.0, 1);
    eprintln!(
        "cells={} vertices={} settle_ticks={ticks} before={before:?} after={after:?}",
        scene.water.cell_count(),
        vertices.len()
    );
}
