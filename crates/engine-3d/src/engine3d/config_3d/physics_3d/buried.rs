//! Is a point inside solid terrain? Rays go straight to the terrain colliders,
//! without the broad phase, so colliders added this frame already count.

use glam::Vec3;
use rapier3d::prelude::*;

use super::PhysicsWorld;
use crate::engine3d::ecs::EntityId;

/// Distance used to step past a hit and to merge hits on a shared edge.
const HIT_GAP: f32 = 0.01;
const MAX_HITS: usize = 32;
const MAX_RAY: f32 = 4096.0;

impl PhysicsWorld {
    /// `None` when `point` is in open air, caves and overhangs included. When
    /// it is inside solid terrain, the height of the highest surface above it.
    ///
    /// The terrain is closed from above, so a point is buried when an upward
    /// ray crosses it an odd number of times, or when it has ceiling but no
    /// floor at all.
    pub fn buried_surface_y(&self, point: Vec3, terrain: &[EntityId]) -> Option<f32> {
        let colliders: Vec<&Collider> = terrain
            .iter()
            .filter_map(|id| self.entity_colliders.get(id))
            .filter_map(|&handle| self.colliders.get(handle))
            .filter(|collider| {
                let aabb = collider.compute_aabb();
                (aabb.mins.x..=aabb.maxs.x).contains(&point.x)
                    && (aabb.mins.z..=aabb.maxs.z).contains(&point.z)
            })
            .collect();
        let above = column_hits(&colliders, point, 1.0);
        let top = *above.last()?;
        (above.len() % 2 == 1 || column_hits(&colliders, point, -1.0).is_empty()).then_some(top)
    }
}

/// Heights of the surfaces crossed from `from` upwards (`dir` 1) or
/// downwards (`dir` -1), nearest first.
fn column_hits(colliders: &[&Collider], from: Vec3, dir: f32) -> Vec<f32> {
    let mut hits = Vec::new();
    let mut y = from.y;
    while hits.len() < MAX_HITS {
        let ray = Ray::new(Vector::new(from.x, y, from.z), Vector::new(0.0, dir, 0.0));
        let nearest = colliders
            .iter()
            .filter_map(|collider| {
                collider
                    .shape()
                    .cast_ray(collider.position(), &ray, MAX_RAY, true)
            })
            .min_by(f32::total_cmp);
        let Some(distance) = nearest else {
            break;
        };
        let hit = y + dir * distance;
        hits.push(hit);
        y = hit + dir * HIT_GAP;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat square of 20 m at height `y`.
    fn sheet(physics: &mut PhysicsWorld, id: EntityId, y: f32) {
        let corner = |x: f32, z: f32| Vector::new(x, y, z);
        physics.set_entity_static_trimesh(
            id,
            [0.0; 3],
            vec![
                corner(-10.0, -10.0),
                corner(10.0, -10.0),
                corner(10.0, 10.0),
                corner(-10.0, 10.0),
            ],
            vec![[0, 2, 1], [0, 3, 2]],
        );
    }

    /// Surface at 10 m over a cave spanning 2..5 m.
    fn hill_with_cave() -> PhysicsWorld {
        let mut physics = PhysicsWorld::default();
        sheet(&mut physics, 1, 2.0);
        sheet(&mut physics, 2, 5.0);
        sheet(&mut physics, 3, 10.0);
        physics
    }

    fn buried(physics: &PhysicsWorld, y: f32) -> Option<f32> {
        physics.buried_surface_y(Vec3::new(1.0, y, 2.0), &[1, 2, 3])
    }

    #[test]
    fn open_air_and_caves_are_left_alone() {
        let physics = hill_with_cave();
        assert_eq!(buried(&physics, 10.1), None);
        assert_eq!(buried(&physics, 40.0), None);
        assert_eq!(buried(&physics, 2.1), None);
        assert_eq!(buried(&physics, 4.0), None);
    }

    #[test]
    fn solid_points_go_to_the_top_surface() {
        let physics = hill_with_cave();
        // Between cave and surface, and below everything.
        for y in [7.0, -30.0] {
            let top = buried(&physics, y).expect("buried");
            assert!((top - 10.0).abs() < 1e-3, "{top}");
        }
    }

    #[test]
    fn outside_the_terrain_footprint_nothing_is_buried() {
        let physics = hill_with_cave();
        let point = Vec3::new(50.0, -5.0, 0.0);
        assert_eq!(physics.buried_surface_y(point, &[1, 2, 3]), None);
    }
}
