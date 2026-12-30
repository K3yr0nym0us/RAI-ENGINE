//! Rests scattered models on the generated terrain mesh.
//!
//! The plugin places instances on its analytic height field, which differs from
//! the meshed surface. Each instance is snapped once, after the chunks exist;
//! the saved `WorldgenPlacement.position` keeps the plugin value, while the
//! entity transform carries the snapped one.

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};
use rapier3d::prelude::ColliderHandle;

use super::types::{WorldgenPlacement, WorldgenStatus};
use crate::engine3d::config_3d::physics_3d::PhysicsWorld;
use crate::engine3d::ecs::{EntityId, NameComponent, Transform};
use crate::engine3d::engine::State;

/// Sink of a rock, as a fraction of its scaled height.
const ROCK_SINK_HEIGHT_FRACTION: f32 = 0.25;
const ROCK_WORDS: &[&str] = &["rock", "stone", "boulder", "pebble", "cliff"];
/// Deepest a model is lowered to reach the downhill side of its footprint.
const MAX_SLOPE_SINK: f32 = 2.0;
/// Same limit as a fraction of the model height, so low plants stay visible.
const MAX_SLOPE_SINK_HEIGHT_FRACTION: f32 = 0.5;
/// Footprint sample offset, as a fraction of the collision half extents.
const FOOTPRINT_FRACTION: f32 = 0.7;
const SNAPS_PER_FRAME: usize = 64;
const SAME_POSE_EPS: f32 = 0.01;

type Bounds = ([f32; 3], [f32; 3]);

fn is_rock(identifiers: &[&str]) -> bool {
    identifiers.iter().any(|id| {
        id.to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|word| ROCK_WORDS.contains(&word.strip_suffix('s').unwrap_or(word)))
    })
}

/// Entity origin Y that puts the model base on `contact_y`.
fn origin_y(contact_y: f32, bounds: Bounds, scale_y: f32, sink: bool) -> f32 {
    let (min, max) = bounds;
    let mut y = contact_y - min[1] * scale_y;
    if sink {
        y -= (max[1] - min[1]).max(0.0) * scale_y * ROCK_SINK_HEIGHT_FRACTION;
    }
    y
}

/// Height the model base rests at: the mesh under its centre, lowered towards
/// the lowest footprint sample. `None` when there is no terrain under it.
fn terrain_contact_y(
    physics: &PhysicsWorld,
    terrain: &[ColliderHandle],
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    footprint: Bounds,
    height: f32,
) -> Option<f32> {
    let (min, max) = (Vec3::from(footprint.0), Vec3::from(footprint.1));
    let centre = (min + max) * 0.5;
    let half = (max - min) * 0.5 * FOOTPRINT_FRACTION;
    let under = |x: f32, z: f32| {
        let offset = rotation * (Vec3::new(x, 0.0, z) * scale);
        physics.top_surface(terrain, position.x + offset.x, position.z + offset.z)
    };
    let mut contact = under(centre.x, centre.z)?;
    let lowest_allowed = contact - MAX_SLOPE_SINK.min(height * MAX_SLOPE_SINK_HEIGHT_FRACTION);
    for (dx, dz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        if let Some(y) = under(centre.x + dx * half.x, centre.z + dz * half.z) {
            contact = contact.min(y.max(lowest_allowed));
        }
    }
    Some(contact)
}

/// `true` while the entity still stands where it was spawned from the plugin
/// height. Anything else was already snapped, moved by hand or by physics.
fn awaits_terrain(current: Vec3, plugin: Vec3, spawned: Vec3) -> bool {
    current.abs_diff_eq(plugin, SAME_POSE_EPS) || current.abs_diff_eq(spawned, SAME_POSE_EPS)
}

struct Pose<'a> {
    blueprint_id: &'a str,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
}

/// Pairs saved placements with the already restored entities of the manifest:
/// first by ground position, then, for instances moved by hand, by rotation and
/// scale. Each entity is used once.
fn match_restored(wanted: &[Pose], restored: &[(EntityId, Pose)]) -> Vec<Option<EntityId>> {
    let close = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SAME_POSE_EPS);
    let mut by_blueprint: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, (_, pose)) in restored.iter().enumerate() {
        by_blueprint
            .entry(pose.blueprint_id)
            .or_default()
            .push(index);
    }
    let mut used = vec![false; restored.len()];
    let mut found = vec![None; wanted.len()];
    for same_ground in [true, false] {
        for (slot, want) in found.iter_mut().zip(wanted) {
            if slot.is_some() {
                continue;
            }
            let Some(candidates) = by_blueprint.get(want.blueprint_id) else {
                continue;
            };
            let hit = candidates.iter().copied().find(|&index| {
                let pose = &restored[index].1;
                !used[index]
                    && close(&pose.rotation, &want.rotation)
                    && close(&pose.scale, &want.scale)
                    && (!same_ground
                        || close(
                            &[pose.position[0], pose.position[2]],
                            &[want.position[0], want.position[2]],
                        ))
            });
            if let Some(index) = hit {
                used[index] = true;
                *slot = Some(restored[index].0);
            }
        }
    }
    found
}

impl State {
    /// Spawn position on the plugin height, before any terrain mesh exists.
    pub(super) fn scatter_spawn_position(
        &self,
        model_path: &str,
        mut position: [f32; 3],
        scale: [f32; 3],
        blueprint_id: &str,
        name: &str,
        moves: bool,
    ) -> [f32; 3] {
        if let Some(bounds) = self.cached_model_bounds(model_path) {
            // A sunk dynamic body would be thrown out of the ground by physics.
            let sink = !moves && is_rock(&[blueprint_id, model_path, name]);
            position[1] = origin_y(position[1], bounds, scale[1], sink);
        }
        position
    }

    /// Bookkeeping of the placements, once every entity of the scene exists.
    pub(super) fn worldgen_tick_placements(&mut self) {
        if self.scene_stream_active() {
            return;
        }
        self.worldgen_resolve_restored_placements();
        // A deleted entity must not come back from its placement on reopen.
        if self.world.take_watched_removal() {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("worldgen/prune_placements");
            let world = &self.world;
            self.worldgen
                .placements
                .retain(|p| p.entity_id == 0 || world.get::<Transform>(p.entity_id).is_some());
        }
        self.worldgen_snap_placements();
    }

    /// The manifest stores every scattered model both as an entity and as a
    /// placement: adopt the entity, and spawn only what has none.
    fn worldgen_resolve_restored_placements(&mut self) {
        if !std::mem::take(&mut self.worldgen.restore_pending) {
            return;
        }
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("worldgen/restore_placements");
        let mut placements = std::mem::take(&mut self.worldgen.placements);
        let claimed: HashSet<EntityId> = placements.iter().map(|p| p.entity_id).collect();
        let restored: Vec<(EntityId, Pose)> = self
            .entity_blueprint_ids
            .iter()
            .filter(|(id, _)| !claimed.contains(id))
            .filter_map(|(&id, blueprint_id)| {
                let t = self.world.get::<Transform>(id)?;
                let pose = Pose {
                    blueprint_id,
                    position: t.position.to_array(),
                    rotation: t.rotation.to_array(),
                    scale: t.scale.to_array(),
                };
                Some((id, pose))
            })
            .collect();
        let wanted: Vec<Pose> = placements
            .iter()
            .filter(|p| p.restore.is_some())
            .map(|p| Pose {
                blueprint_id: &p.blueprint_id,
                position: p.position,
                rotation: p.rotation,
                scale: p.scale,
            })
            .collect();
        let matches = match_restored(&wanted, &restored);
        drop((wanted, restored));
        let pending = placements.iter_mut().filter(|p| p.restore.is_some());
        for (placement, adopted) in pending.zip(matches) {
            self.worldgen_restore_instance(placement, adopted);
        }
        self.worldgen.placements = placements;
    }

    fn worldgen_restore_instance(
        &mut self,
        placement: &mut WorldgenPlacement,
        adopted: Option<EntityId>,
    ) {
        let Some(spawn) = placement.restore.take() else {
            return;
        };
        let ground_blend = self
            .worldgen
            .blend_settings
            .resolve(None, Some(&placement.blueprint_id));
        // An adopted entity keeps what its manifest says.
        let entity_id = adopted.or_else(|| {
            let position = self.scatter_spawn_position(
                &spawn.model_path,
                placement.position,
                placement.scale,
                &placement.blueprint_id,
                &spawn.name,
                spawn.physics_enabled && spawn.physics_type != "static",
            );
            self.spawn_cached_model_entity_at(
                &spawn.model_path,
                position,
                placement.rotation,
                placement.scale,
                &spawn.name,
                "model",
                Some(placement.blueprint_id.clone()),
                spawn.category.clone(),
                spawn.physics_enabled,
                &spawn.physics_type,
                None,
                false,
            )
            .inspect(|&id| self.set_entity_ground_blend(id, ground_blend))
        });
        if let Some(entity_id) = entity_id {
            placement.entity_id = entity_id;
            placement.snap = true;
            self.world.watch_removal(entity_id);
            self.worldgen.snap_pending = true;
        }
    }

    /// Snaps a few pending instances per frame, and each of them only once.
    fn worldgen_snap_placements(&mut self) {
        if !self.worldgen.snap_pending
            || self.worldgen.status == WorldgenStatus::Generating
            || self.worldgen.spawned.is_empty()
        {
            return;
        }
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("worldgen/snap_placements");
        let pending: Vec<usize> = self
            .worldgen
            .placements
            .iter()
            .enumerate()
            .filter(|(_, p)| p.snap)
            .map(|(index, _)| index)
            .take(SNAPS_PER_FRAME)
            .collect();
        // A short batch is the last one.
        self.worldgen.snap_pending = pending.len() == SNAPS_PER_FRAME;
        if pending.is_empty() {
            return;
        }
        let chunks = self.worldgen.spawned.values().map(|chunk| chunk.entity_id);
        let terrain: Vec<ColliderHandle> =
            self.physics.entity_solids(chunks).keys().copied().collect();
        for index in pending {
            self.worldgen.placements[index].snap = false;
            if let Some((entity_id, delta)) = self.scatter_snap_delta(index, &terrain) {
                if let Some(t) = self.world.get_mut::<Transform>(entity_id) {
                    t.position += delta;
                }
                self.physics.translate_entity_body(entity_id, delta);
            }
        }
    }

    fn scatter_snap_delta(
        &self,
        index: usize,
        terrain: &[ColliderHandle],
    ) -> Option<(EntityId, Vec3)> {
        let placement = &self.worldgen.placements[index];
        let id = placement.entity_id;
        let current = self.world.get::<Transform>(id)?.position;
        let path = self.entity_asset_path_for_bounds(id)?;
        let bounds = self.cached_model_bounds(&path)?;
        let name = self
            .world
            .get::<NameComponent>(id)
            .map_or("", |n| n.name.as_str());
        let moves = !matches!(self.physics.get_body_type(id), "" | "static");
        let spawned = self.scatter_spawn_position(
            &path,
            placement.position,
            placement.scale,
            &placement.blueprint_id,
            name,
            moves,
        );
        if !awaits_terrain(current, placement.position.into(), spawned.into()) {
            return None;
        }
        let scale = Vec3::from(placement.scale);
        let contact = terrain_contact_y(
            &self.physics,
            terrain,
            placement.position.into(),
            Quat::from_array(placement.rotation),
            scale,
            self.model_collision_bounds(&path).unwrap_or(bounds),
            (bounds.1[1] - bounds.0[1]) * scale.y,
        )?;
        let sink = !moves && is_rock(&[&placement.blueprint_id, &path, name]);
        let y = origin_y(contact, bounds, scale.y, sink);
        Some((id, Vec3::new(0.0, y - current.y, 0.0)))
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::prelude::Vector;

    use super::*;

    const UNIT: Bounds = ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]);

    /// 40 m square whose height is `slope * x`.
    fn ramp(physics: &mut PhysicsWorld, id: EntityId, slope: f32) -> Vec<ColliderHandle> {
        let corner = |x: f32, z: f32| Vector::new(x, slope * x, z);
        physics.set_entity_static_trimesh(
            id,
            [0.0; 3],
            vec![
                corner(-20.0, -20.0),
                corner(20.0, -20.0),
                corner(20.0, 20.0),
                corner(-20.0, 20.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        );
        physics
            .entity_solids([id].into_iter())
            .keys()
            .copied()
            .collect()
    }

    fn contact(physics: &PhysicsWorld, terrain: &[ColliderHandle], x: f32, h: f32) -> Option<f32> {
        terrain_contact_y(
            physics,
            terrain,
            Vec3::new(x, 50.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
            UNIT,
            h,
        )
    }

    #[test]
    fn contact_is_the_terrain_mesh_and_ignores_props_above_it() {
        let mut physics = PhysicsWorld::new();
        let terrain = ramp(&mut physics, 1, 0.0);
        physics.set_entity_physics(
            2,
            true,
            "static",
            [5.0, 8.0, 0.0],
            Quat::IDENTITY,
            [3.0, 1.0, 3.0],
        );
        // No physics step: the query must not depend on the broad-phase.
        let y = contact(&physics, &terrain, 5.0, 2.0).expect("terrain below");
        assert!(y.abs() < 1e-3, "{y}");
    }

    #[test]
    fn on_a_slope_the_base_reaches_the_downhill_side() {
        let mut physics = PhysicsWorld::new();
        let terrain = ramp(&mut physics, 1, 0.5);
        // Centre height 2.0, downhill samples 0.7 m away are 0.35 m lower.
        let y = contact(&physics, &terrain, 4.0, 2.0).expect("terrain below");
        assert!((y - 1.65).abs() < 1e-3, "{y}");
        // A 0.4 m plant sinks at most half its height.
        let low = contact(&physics, &terrain, 4.0, 0.4).expect("terrain below");
        assert!((low - 1.8).abs() < 1e-3, "{low}");
    }

    #[test]
    fn without_terrain_under_the_centre_nothing_moves() {
        let mut physics = PhysicsWorld::new();
        let terrain = ramp(&mut physics, 1, 0.0);
        assert_eq!(contact(&physics, &terrain, 30.0, 2.0), None);
    }

    #[test]
    fn the_model_base_rests_on_the_contact_and_rocks_sink() {
        let bounds: Bounds = ([0.0, -0.5, 0.0], [1.0, 1.5, 1.0]);
        assert_eq!(origin_y(5.0, bounds, 2.0, false), 6.0);
        assert_eq!(origin_y(5.0, bounds, 2.0, true), 5.0);
        assert!(is_rock(&["models/Boulder_01.glb"]));
        assert!(is_rock(&["mossy_rocks"]));
        assert!(!is_rock(&["rocket_01", "pine_tree"]));
    }

    #[test]
    fn hand_moved_or_already_snapped_instances_are_left_alone() {
        let plugin = Vec3::new(1.0, 10.0, 2.0);
        let spawned = Vec3::new(1.0, 10.5, 2.0);
        assert!(awaits_terrain(plugin, plugin, spawned));
        assert!(awaits_terrain(spawned, plugin, spawned));
        assert!(!awaits_terrain(Vec3::new(1.0, 12.0, 2.0), plugin, spawned));
        assert!(!awaits_terrain(Vec3::new(3.0, 10.0, 2.0), plugin, spawned));
    }

    #[test]
    fn restored_entities_are_adopted_instead_of_duplicated() {
        let pose = |blueprint_id, x: f32, y: f32| Pose {
            blueprint_id,
            position: [x, y, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        };
        let wanted = [
            pose("tree", 0.0, 9.0),
            pose("tree", 5.0, 9.0),
            pose("tree", 8.0, 9.0),
            pose("rock", 0.0, 9.0),
        ];
        // Entity 11 was moved by hand, 12 was snapped to another height.
        let restored = [(11, pose("tree", 70.0, 1.0)), (12, pose("tree", 5.0, 7.5))];
        assert_eq!(
            match_restored(&wanted, &restored),
            vec![Some(11), Some(12), None, None]
        );
    }

    #[test]
    fn the_collider_follows_a_snapped_entity() {
        let mut physics = PhysicsWorld::new();
        physics.set_entity_physics(7, true, "static", [0.0, 5.0, 0.0], Quat::IDENTITY, [1.0; 3]);
        physics.translate_entity_body(7, Vec3::new(0.0, -3.0, 0.0));
        let handle = physics.collider_handle_for_entity(7).expect("collider");
        let (centre, _) = physics.collider_world_aabb(handle).expect("aabb");
        assert!((centre.y - 2.0).abs() < 1e-3, "{centre}");
    }
}
