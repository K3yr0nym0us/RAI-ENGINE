//! Exact copy of an entity's Rapier body, taken when play starts.
//!
//! Rebuilding a body from the entity's bounds is lossy: it turns terrain
//! triangle meshes, spheres and rotated walls into axis aligned boxes.

use std::sync::Arc;

use rapier3d::prelude::*;

use super::PhysicsWorld;
use crate::engine3d::ecs::EntityId;

pub struct EntityBodySnapshot {
    body_type: String,
    body: RigidBody,
    collider: Collider,
}

impl PhysicsWorld {
    pub fn snapshot_entity_body(&self, entity: EntityId) -> Option<EntityBodySnapshot> {
        let body = self.bodies.get(*self.entity_bodies.get(&entity)?)?;
        let collider = self.colliders.get(*self.entity_colliders.get(&entity)?)?;
        Some(EntityBodySnapshot {
            body_type: self.entity_body_types.get(&entity)?.clone(),
            body: body.clone(),
            collider: collider.clone(),
        })
    }

    /// Puts the body back as captured, at rest. One that did not change keeps
    /// its handles, so nothing watching the terrain sees an edit.
    pub fn restore_entity_body(&mut self, entity: EntityId, saved: EntityBodySnapshot) {
        if self.entity_body_matches(entity, &saved) {
            return;
        }
        self.remove_entity_body(entity);
        let EntityBodySnapshot {
            body_type,
            mut body,
            mut collider,
        } = saved;
        body.set_linvel(Vector::ZERO, false);
        body.set_angvel(Vector::ZERO, false);
        // `insert_with_parent` reads the collider position as the local one.
        if let Some(local) = collider.position_wrt_parent().copied() {
            collider.set_position(local);
        }
        let handle = self.bodies.insert(body);
        let collider_handle = self
            .colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        self.entity_bodies.insert(entity, handle);
        self.entity_colliders.insert(entity, collider_handle);
        self.entity_body_types.insert(entity, body_type);
    }

    /// Stops the body where it is.
    pub fn rest_entity_body(&mut self, entity: EntityId) {
        if let Some(handle) = self.entity_bodies.get(&entity)
            && let Some(body) = self.bodies.get_mut(*handle)
        {
            body.set_linvel(Vector::ZERO, false);
            body.set_angvel(Vector::ZERO, false);
        }
    }

    fn entity_body_matches(&self, entity: EntityId, saved: &EntityBodySnapshot) -> bool {
        let Some(current) = self.snapshot_entity_body(entity) else {
            return false;
        };
        current.body_type == saved.body_type
            && current.body.position() == saved.body.position()
            && current.collider.position() == saved.collider.position()
            && Arc::ptr_eq(
                &current.collider.shared_shape().0,
                &saved.collider.shared_shape().0,
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::ecs::World;

    fn floor_quad() -> (Vec<Vector>, Vec<[u32; 3]>) {
        let points = vec![
            Vector::new(-5.0, 0.0, -5.0),
            Vector::new(5.0, 0.0, -5.0),
            Vector::new(5.0, 0.0, 5.0),
            Vector::new(-5.0, 0.0, 5.0),
        ];
        (points, vec![[0, 2, 1], [0, 3, 2]])
    }

    #[test]
    fn untouched_terrain_keeps_its_handle_across_play() {
        let mut physics = PhysicsWorld::new();
        let chunk = World::new().spawn(Some("TerrainChunk"));
        let (points, triangles) = floor_quad();
        physics.set_entity_static_trimesh(chunk, [0.0, 3.0, 0.0], points, triangles);
        let handle = physics.collider_handle_for_entity(chunk);

        let saved = physics.snapshot_entity_body(chunk).expect("body");
        physics.restore_entity_body(chunk, saved);

        assert_eq!(physics.collider_handle_for_entity(chunk), handle);
    }

    #[test]
    fn a_rested_body_keeps_its_pose_without_velocity() {
        let mut physics = PhysicsWorld::new();
        let ball = World::new().spawn(Some("Ball"));
        physics.set_entity_physics(
            ball,
            true,
            "dynamic",
            [1.0, 2.0, 3.0],
            glam::Quat::IDENTITY,
            [0.5; 3],
        );
        let handle = physics.entity_bodies[&ball];
        physics
            .bodies
            .get_mut(handle)
            .expect("body")
            .set_linvel(Vector::new(3.0, 0.0, 0.0), true);

        physics.rest_entity_body(ball);

        let body = physics.bodies.get(handle).expect("body");
        assert_eq!(body.linvel().length(), 0.0);
        assert_eq!(body.translation().y, 2.0);
    }

    #[test]
    fn a_replaced_body_comes_back_with_its_shape_and_pose() {
        let mut physics = PhysicsWorld::new();
        let chunk = World::new().spawn(Some("TerrainChunk"));
        let (points, triangles) = floor_quad();
        physics.set_entity_static_trimesh(chunk, [0.0, 3.0, 0.0], points, triangles);
        let saved = physics.snapshot_entity_body(chunk).expect("body");

        physics.set_entity_physics(
            chunk,
            true,
            "static",
            [9.0, 9.0, 9.0],
            glam::Quat::IDENTITY,
            [0.5; 3],
        );
        physics.restore_entity_body(chunk, saved);

        let handle = physics.collider_handle_for_entity(chunk).expect("collider");
        let collider = &physics.colliders[handle];
        assert!(collider.shape().as_trimesh().is_some());
        assert_eq!(collider.position().translation, Vector::new(0.0, 3.0, 0.0));
    }

    #[test]
    fn play_baseline_keeps_a_rotated_collider_orientation() {
        let mut physics = PhysicsWorld::new();
        let mut ecs = World::new();
        let entity = ecs.spawn(Some("Rotated"));
        let rotation = glam::Quat::from_xyzw(
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        )
        .normalize();
        let half = [0.175, 1.5, 0.175];
        physics.set_entity_physics(entity, true, "static", [0.0; 3], rotation, half);
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        let saved = physics.snapshot_entity_body(entity).expect("body");
        physics.set_entity_physics(
            entity,
            true,
            "static",
            [1.0, 2.0, 3.0],
            glam::Quat::IDENTITY,
            half,
        );
        physics.restore_entity_body(entity, saved);
        physics.step(1.0 / 60.0, &mut ecs, &[]);
        let handle = physics
            .collider_handle_for_entity(entity)
            .expect("collider");
        let (center, restored) = physics.collider_world_aabb(handle).expect("aabb");
        assert!(center.length() < 1e-3, "{center:?}");
        assert!((restored.x - 1.5).abs() < 1e-3, "{restored:?}");
        assert!((restored.y - 0.175).abs() < 1e-3, "{restored:?}");
    }
}
