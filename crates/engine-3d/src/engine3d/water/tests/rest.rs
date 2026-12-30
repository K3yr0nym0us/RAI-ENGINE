use glam::Vec3;

use super::super::constants::{TICK_INTERVAL, liquid_depth_ramp_rgba};
use super::super::*;
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ecs::World;
use crate::engine3d::ipc::SaveParticleEmitterSnapshot;

const CS: f32 = 0.5;

pub(super) struct Scene {
    pub water: WaterSystem,
    pub physics: PhysicsWorld,
    ecs: World,
}

impl Scene {
    pub fn new() -> Self {
        Self {
            water: WaterSystem::default(),
            physics: PhysicsWorld::new(),
            ecs: World::new(),
        }
    }

    /// Static box; returns its entity so it can be moved or removed.
    pub fn boxed(&mut self, center: [f32; 3], half: [f32; 3]) -> u32 {
        let entity = self.ecs.spawn(Some("Box"));
        self.physics
            .set_entity_physics(entity, true, "static", center, glam::Quat::IDENTITY, half);
        entity
    }

    /// Basin with its floor at `floor_y`, 2 m walls and an inner area of
    /// `size`×`size` columns from the origin. Returns the +X wall.
    pub fn basin(&mut self, floor_y: f32, size: i32) -> u32 {
        let side = size as f32 * CS;
        let mid = side * 0.5;
        let y = floor_y + 1.0;
        self.boxed([mid, floor_y - 0.25, mid], [mid + CS, 0.25, mid + CS]);
        self.boxed([-0.25, y, mid], [0.25, 1.0, mid + CS]);
        self.boxed([mid, y, -0.25], [mid + CS, 1.0, 0.25]);
        self.boxed([mid, y, side + 0.25], [mid + CS, 1.0, 0.25]);
        self.boxed([side + 0.25, y, mid], [0.25, 1.0, mid + CS])
    }

    pub fn pour(&mut self, id: u64, position: [f32; 3], amount: f32) {
        self.water.add_liquid_source(
            WaterSource {
                id,
                position,
                amount,
                fill_level: None,
            },
            CS,
            DEFAULT_LIQUID_COLOR,
            DEFAULT_VISCOSITY,
        );
        self.settle();
    }

    /// One frame as the engine runs it; `true` = the mesh is rebuilt.
    pub fn frame(&mut self) -> bool {
        self.water.advance(&self.physics, 0.05)
    }

    /// One geometry check.
    pub fn tick(&mut self) -> bool {
        self.water.tick_accum = TICK_INTERVAL - 0.01;
        self.frame()
    }

    pub fn settle(&mut self) {
        for _ in 0..2_000 {
            self.tick();
            if self.water.is_asleep() {
                return;
            }
        }
        panic!("water never fell asleep");
    }

    fn radius(&self) -> f32 {
        self.water
            .surface
            .keys()
            .map(|&(x, z)| (x as f32).hypot(z as f32) * CS)
            .fold(0.0, f32::max)
    }

    fn assert_volume(&self, cubes: f32) {
        let expected = cubes * self.water.cube_volume();
        let actual = self.water.volume();
        assert!(
            (actual - expected).abs() < expected * 0.01,
            "volume {actual}, expected {expected}"
        );
    }
}

#[test]
fn every_cube_adds_its_reach_on_open_ground() {
    let mut scene = Scene::new();
    for cubes in 1..=3 {
        scene.pour(cubes, [0.25, 0.25, 0.25], 1.0);
        let reach = REACH_PER_CUBE * CS * cubes as f32;
        assert!(
            (scene.radius() - reach).abs() <= CS,
            "radius {} for {cubes} cubes",
            scene.radius()
        );
        assert_eq!(scene.water.body_count(), 1);
        scene.assert_volume(cubes as f32);
    }
}

#[test]
fn bodies_merge_when_their_water_touches() {
    let mut scene = Scene::new();
    scene.pour(1, [0.25, 0.25, 0.25], 1.0);
    scene.pour(2, [20.25, 0.25, 0.25], 1.0);
    assert_eq!(scene.water.body_count(), 2);
    scene.pour(3, [4.25, 0.25, 0.25], 1.0);
    assert_eq!(scene.water.body_count(), 2);
    scene.assert_volume(3.0);
    scene.water.remove_source(3);
    scene.settle();
    scene.assert_volume(2.0);
}

#[test]
fn contained_water_rises_with_every_cube() {
    let mut scene = Scene::new();
    scene.basin(0.0, 4);
    let mut previous = 0.0;
    for id in 1..=4 {
        scene.pour(id, [0.25, 0.25, 0.25], 1.0);
        assert_eq!(scene.water.cell_count(), 16);
        let (level, floor) = scene.water.surface_at(1.0, 1.0).unwrap();
        assert!(level > previous && floor.abs() < 0.01);
        previous = level;
        scene.assert_volume(id as f32);
    }
}

#[test]
fn overflowing_a_basin_keeps_it_full_and_spills() {
    let mut scene = Scene::new();
    scene.basin(0.0, 2);
    // Capacity is 2 m³; 4 cubes are 6 m³.
    scene.pour(1, [0.25, 0.25, 0.25], 4.0);
    let (level, floor) = scene.water.surface_at(0.25, 0.25).unwrap();
    assert!((level - floor - 2.0).abs() < 0.05, "inside {level}");
    assert!(scene.water.surface.keys().any(|c| c.0 > 4 || c.0 < -2));
}

#[test]
fn fill_up_to_a_height() {
    let mut scene = Scene::new();
    scene.basin(0.0, 8);
    scene.water.add_liquid_source(
        WaterSource {
            id: 1,
            position: [0.25, 0.25, 0.25],
            amount: 1.0,
            fill_level: Some(1.5),
        },
        CS,
        DEFAULT_LIQUID_COLOR,
        DEFAULT_VISCOSITY,
    );
    scene.settle();
    assert!((scene.water.volume() - 24.0).abs() < 0.1);
    assert!(scene.water.take_limits().is_empty());

    let mut open = Scene::new();
    open.water.add_liquid_source(
        WaterSource {
            id: 1,
            position: [0.25, 0.25, 0.25],
            amount: 1.0,
            fill_level: Some(1.5),
        },
        CS,
        DEFAULT_LIQUID_COLOR,
        DEFAULT_VISCOSITY,
    );
    open.settle();
    assert_eq!(open.water.take_limits(), [WaterLimit::BasinOpen]);
    open.assert_volume(1.0);
}

#[test]
fn resting_water_does_no_work() {
    let mut scene = Scene::new();
    scene.pour(1, [0.25, 0.25, 0.25], 2.0);
    let solves = scene.water.stats().solves;
    for _ in 0..100 {
        assert!(!scene.frame());
    }
    assert_eq!(scene.water.stats().solves, solves);
}

#[test]
fn broken_wall_releases_the_water() {
    let mut scene = Scene::new();
    let wall = scene.basin(0.0, 4);
    scene.pour(1, [0.25, 0.25, 0.25], 2.0);
    assert_eq!(scene.water.cell_count(), 16);
    scene.physics.remove_entity_body(wall);
    scene.tick();
    scene.settle();
    assert!(scene.water.cell_count() > 16);
    scene.assert_volume(2.0);
}

#[test]
fn objects_wake_and_displace_water_and_far_ones_do_not() {
    let mut scene = Scene::new();
    scene.pour(1, [0.25, 0.25, 0.25], 1.0);
    let solves = scene.water.stats().solves;
    scene.boxed([50.0, 0.5, 50.0], [0.5, 0.5, 0.5]);
    scene.tick();
    assert_eq!(scene.water.stats().solves, solves, "far object");

    let block = scene.boxed([1.25, 1.0, 0.25], [0.25, 1.0, 0.25]);
    scene.settle();
    assert!(!scene.water.surface.contains_key(&(2, 0)));
    scene.assert_volume(1.0);
    scene.physics.set_entity_physics(
        block,
        true,
        "static",
        [-1.25, 1.0, 0.25],
        glam::Quat::IDENTITY,
        [0.25, 1.0, 0.25],
    );
    scene.settle();
    assert!(scene.water.surface.contains_key(&(2, 0)));
    assert!(!scene.water.surface.contains_key(&(-3, 0)));
}

#[test]
fn only_a_few_bodies_wake_on_the_same_tick() {
    let mut scene = Scene::new();
    for id in 0..10u64 {
        scene
            .water
            .add_source(id, [id as f32 * 40.0 + 0.25, 0.25, 0.25], CS);
    }
    scene.tick();
    assert!(scene.water.stats().solves <= MAX_AWAKE_BODIES as u64);
    assert!(!scene.water.is_asleep());
    scene.settle();
    assert_eq!(scene.water.body_count(), 10);
}

#[test]
fn water_stays_below_height_zero() {
    let mut scene = Scene::new();
    scene.basin(-3.0, 4);
    scene.pour(1, [0.75, -2.75, 0.75], 1.0);
    assert_eq!(scene.water.surface_at(0.75, 0.75).unwrap().1, -3.0);
    scene.assert_volume(1.0);
}

#[test]
fn water_over_nothing_below_zero_holds() {
    let mut scene = Scene::new();
    scene.pour(1, [0.25, -4.75, 0.25], 1.0);
    let (level, floor) = scene.water.surface_at(0.25, 0.25).unwrap();
    assert!(floor == -5.0 && level < -4.0);
}

#[test]
fn ceiling_above_the_water_is_not_its_floor() {
    let mut scene = Scene::new();
    scene.boxed([0.0, 4.0, 0.0], [5.0, 0.25, 5.0]);
    scene.pour(1, [0.25, 0.25, 0.25], 1.0);
    assert!(scene.water.surface.values().all(|c| c.floor == 0.0));
}

#[test]
fn water_drops_off_a_ledge_to_the_ground() {
    let mut scene = Scene::new();
    scene.boxed([0.25, 1.0, 0.25], [1.0, 1.0, 1.0]);
    scene.pour(1, [0.25, 2.25, 0.25], 1.0);
    assert!(scene.water.surface.values().any(|c| c.floor == 0.0));
    scene.assert_volume(1.0);
}

#[test]
fn terrain_raised_over_the_water_lifts_it() {
    use rapier3d::prelude::Vector;
    let mut scene = Scene::new();
    scene.pour(1, [0.25, 0.25, 0.25], 1.0);
    let entity = scene.ecs.spawn(Some("Chunk"));
    let vertices = vec![
        Vector::new(-40.0, 0.0, -40.0),
        Vector::new(-40.0, 0.0, 40.0),
        Vector::new(40.0, 0.0, 40.0),
        Vector::new(40.0, 0.0, -40.0),
    ];
    scene.physics.set_entity_static_trimesh(
        entity,
        [0.0, 2.0, 0.0],
        vertices,
        vec![[0, 1, 2], [0, 2, 3]],
    );
    scene.settle();
    assert!(scene.water.surface.values().all(|c| c.floor >= 2.0));
    scene.assert_volume(1.0);
}

pub(super) fn top_area(water: &WaterSystem) -> f32 {
    let (vertices, indices, _, _) = water.build_mesh();
    indices
        .chunks(3)
        .map(|t| {
            let p = |i: u32| Vec3::from(vertices[i as usize].position);
            (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).y * 0.5
        })
        .sum()
}

#[test]
fn contained_pool_is_drawn_whole_with_few_vertices() {
    let mut scene = Scene::new();
    scene.basin(0.0, 32);
    scene.pour(1, [0.25, 0.25, 0.25], 32.0);
    // The surface runs half a column into the walls.
    let area = top_area(&scene.water);
    assert!(area > 255.5 && area < 272.5, "upward faces {area}");
    let (vertices, ..) = scene.water.build_mesh();
    assert!(vertices.len() < 1024, "{} vertices", vertices.len());
}

#[test]
fn flow_animates_then_stops() {
    let mut scene = Scene::new();
    scene.water.add_source(1, [0.25, 0.25, 0.25], CS);
    assert!(scene.tick());
    let start = top_area(&scene.water);
    let mut rebuilds = 0;
    for _ in 0..40 {
        rebuilds += u32::from(scene.frame());
    }
    assert!(rebuilds > 1 && top_area(&scene.water) > start);
    assert!(!scene.frame());
}

#[test]
fn caps_are_reported() {
    let mut water = WaterSystem::default();
    for id in 0..=MAX_SOURCES as u64 {
        water.add_source(id, [0.0; 3], CS);
    }
    assert_eq!(water.sources().len(), MAX_SOURCES);
    assert_eq!(water.take_limits(), [WaterLimit::Sources]);
}

#[test]
fn equal_scenes_give_equal_water() {
    let run = || {
        let mut scene = Scene::new();
        scene.basin(0.0, 6);
        scene.pour(1, [0.25, 0.25, 0.25], 3.0);
        scene.pour(2, [2.25, 0.25, 2.25], 5.0);
        scene
            .water
            .build_mesh()
            .0
            .iter()
            .map(|v| v.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn water_solved_before_the_colliders_arrive_is_computed_again() {
    let mut scene = Scene::new();
    // On bare ground both pools touch and become one body.
    scene.pour(1, [0.75, 0.5, 2.0], 2.0);
    scene.pour(2, [3.25, 0.5, 2.0], 2.0);
    assert_eq!(scene.water.body_count(), 1);
    // The late geometry: a basin split in two by a wall.
    scene.basin(0.0, 8);
    scene.boxed([2.0, 1.0, 2.0], [0.25, 1.0, 2.5]);
    scene.water.resettle();
    scene.settle();
    assert_eq!(scene.water.body_count(), 2);
}

#[test]
fn sources_survive_save_and_load() {
    let mut water = WaterSystem::default();
    water.add_liquid_source(
        WaterSource {
            id: 7,
            position: [1.0, 2.0, 3.0],
            amount: 3.5,
            fill_level: Some(4.0),
        },
        1.0,
        [0.9, 0.2, 0.4],
        0.7,
    );
    water.set_cohesion(0.25);
    let mut saved = Vec::new();
    water.export_into(&mut saved);
    let json = serde_json::to_string(&saved).unwrap();
    let loaded: Vec<SaveParticleEmitterSnapshot> = serde_json::from_str(&json).unwrap();

    let mut restored = WaterSystem::default();
    restored.add_source(99, [0.0; 3], CS);
    restored.restore(&loaded);
    assert_eq!(restored.sources(), water.sources());
    assert_eq!(restored.color(), [0.9, 0.2, 0.4]);
    assert_eq!(restored.viscosity, 0.7);
    assert_eq!(restored.cohesion, 0.25);
    assert_eq!(restored.cell_size(), 1.0);
    assert_eq!(liquid_depth_ramp_rgba(restored.color()).len(), 64 * 4);
}

/// Scaling of one computation and its mesh with the size of a closed basin.
#[test]
#[ignore = "manual measurement"]
fn large_volume_scaling() {
    for size in [32, 64, 128, 180] {
        let mut scene = Scene::new();
        scene.basin(0.0, size);
        // About 1 m deep.
        let cubes = (size * size) as f32 * CS * CS / 1.5;
        for id in 0..(cubes / 64.0).ceil() as u64 {
            scene.water.add_liquid_source(
                WaterSource {
                    id,
                    position: [0.25, 0.25, 0.25],
                    amount: (cubes - id as f32 * 64.0).min(64.0),
                    fill_level: None,
                },
                CS,
                DEFAULT_LIQUID_COLOR,
                DEFAULT_VISCOSITY,
            );
        }
        let start = std::time::Instant::now();
        let mut ticks = 0;
        while !scene.water.is_asleep() {
            scene.tick();
            ticks += 1;
            assert!(ticks < 5_000);
        }
        let settle = start.elapsed();
        let start = std::time::Instant::now();
        let body = scene.water.bodies[0].sources.clone();
        scene.water.bodies[0].dirty = true;
        while !scene.water.is_asleep() {
            scene.water.run_step(&scene.physics);
            scene.water.flow = 1.0;
        }
        let resolve = start.elapsed();
        let start = std::time::Instant::now();
        let (vertices, ..) = scene.water.build_mesh();
        let mesh = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            scene.frame();
        }
        let rest = start.elapsed() / 100;
        eprintln!(
            "columns={} sources={} ticks={ticks} settle={settle:?} resolve={resolve:?} \
             mesh={mesh:?} vertices={} rest_frame={rest:?}",
            scene.water.cell_count(),
            body.len(),
            vertices.len()
        );
    }
}

#[test]
fn a_source_added_without_id_keeps_the_saved_ones() {
    let mut water = WaterSystem::default();
    for x in [0.0, 4.0] {
        let id = water.next_source_id();
        water.add_source(id, [x, 0.0, 0.0], CS);
    }
    let first = water.sources()[0].id;
    let kept = water.sources()[1].id;
    water.remove_source(first);
    let id = water.next_source_id();
    water.add_source(id, [8.0, 0.0, 0.0], CS);
    assert_ne!(id, kept);
    assert_eq!(water.sources().len(), 2);
}
