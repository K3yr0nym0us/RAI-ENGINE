//! Static geometry queries that do not depend on the broad-phase, which is only
//! refreshed by `PhysicsWorld::step` (never while editing). Used by resting
//! water to notice geometry changes and to find the floor under a column.

use std::collections::HashMap;

use glam::Vec3;
use rapier3d::prelude::*;

use crate::engine3d::ecs::EntityId;

use super::PhysicsWorld;

/// Identity and placement of a non-dynamic solid collider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidStamp {
    pose: [f32; 7],
    shape: usize,
    pub min: Vec3,
    pub max: Vec3,
    /// Triangle mesh (worldgen terrain): water can end up buried under it.
    pub terrain: bool,
}

pub type StaticSolids = HashMap<ColliderHandle, SolidStamp>;

fn stamp_of(collider: &Collider) -> SolidStamp {
    let pose = collider.position();
    let (t, r) = (pose.translation, pose.rotation);
    let aabb = collider.compute_aabb();
    SolidStamp {
        pose: [t.x, t.y, t.z, r.x, r.y, r.z, r.w],
        shape: std::sync::Arc::as_ptr(&collider.shared_shape().0) as *const u8 as usize,
        min: aabb.mins,
        max: aabb.maxs,
        terrain: collider.shape().as_trimesh().is_some(),
    }
}

impl PhysicsWorld {
    /// Every solid collider that is not moved by the simulation.
    pub fn static_solids(&self) -> StaticSolids {
        self.colliders
            .iter()
            .filter(|(_, collider)| {
                !collider.is_sensor()
                    && collider
                        .parent()
                        .and_then(|body| self.bodies.get(body))
                        .is_none_or(|body| !body.is_dynamic())
            })
            .map(|(handle, collider)| (handle, stamp_of(collider)))
            .collect()
    }

    /// Stamps of the triangle meshes of these entities.
    pub fn entity_solids(&self, entities: impl Iterator<Item = EntityId>) -> StaticSolids {
        entities
            .filter_map(|entity| {
                let &handle = self.entity_colliders.get(&entity)?;
                let collider = self.colliders.get(handle)?;
                collider.shape().as_trimesh()?;
                Some((handle, stamp_of(collider)))
            })
            .collect()
    }

    /// Height of the highest surface of these colliders on the vertical line
    /// `(x, z)`: what an open sky sees. Cave air under it is never reached.
    pub fn top_surface(&self, handles: &[ColliderHandle], x: f32, z: f32) -> Option<f32> {
        const SKY: f32 = 4096.0;
        let ray = Ray::new(Vector::new(x, SKY, z), Vector::new(0.0, -1.0, 0.0));
        handles
            .iter()
            .filter_map(|&handle| {
                let collider = self.colliders.get(handle)?;
                let time = collider
                    .shape()
                    .cast_ray(collider.position(), &ray, SKY * 2.0, true)?;
                Some(SKY - time)
            })
            .reduce(f32::max)
    }

    /// Height of the first static surface at or below `top` on the vertical
    /// line `(x, z)`. Returns `top` when that point is inside a solid or under
    /// a terrain surface, and `None` when there is nothing below.
    pub fn static_floor_below(
        &self,
        solids: &StaticSolids,
        x: f32,
        top: f32,
        z: f32,
    ) -> Option<f32> {
        let origin = Vector::new(x, top, z);
        let down = Ray::new(origin, Vector::new(0.0, -1.0, 0.0));
        let up = Ray::new(origin, Vector::new(0.0, 1.0, 0.0));
        let mut floor: Option<f32> = None;
        for (&handle, stamp) in solids {
            if x < stamp.min.x || x > stamp.max.x || z < stamp.min.z || z > stamp.max.z {
                continue;
            }
            let Some(collider) = self.colliders.get(handle) else {
                continue;
            };
            let (shape, pose) = (collider.shape(), collider.position());
            if stamp.terrain
                && stamp.max.y > top
                && let Some(mesh) = shape.as_trimesh()
                && let Some(hit) =
                    shape.cast_ray_and_get_normal(pose, &up, stamp.max.y - top + 1.0, true)
            {
                // Outward (winding) normal pointing up means `top` is beneath
                // the ground; a cave roof faces down and is ignored.
                let index = hit.feature.unwrap_face() % mesh.indices().len() as u32;
                if let Some(normal) = mesh.triangle(index).normal()
                    && (pose.rotation * normal).y > 0.0
                {
                    return Some(top);
                }
            }
            if stamp.min.y > top {
                continue;
            }
            let reach = (top - stamp.min.y).max(0.0) + 1.0;
            if let Some(hit) = shape.cast_ray_and_get_normal(pose, &down, reach, true) {
                let y = top - hit.time_of_impact;
                floor = Some(floor.map_or(y, |best| best.max(y)));
            }
        }
        floor
    }
}
