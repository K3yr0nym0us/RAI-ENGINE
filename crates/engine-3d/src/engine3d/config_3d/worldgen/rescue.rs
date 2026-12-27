//! After generating, and when play starts: whatever ended up inside solid
//! terrain goes to the surface. Caves and overhangs are air and stay. A newly
//! generated world also takes the player and the cameras out of its water.

use glam::{Vec2, Vec3};
use rapier3d::prelude::ColliderHandle;

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_EYE_OFFSET;
use crate::engine3d::ecs::EntityId;

/// Feet may sink this much without counting as buried.
const FEET_TOLERANCE: f32 = 0.1;
/// Height left between the surface and a rescued editor camera.
const CAMERA_CLEARANCE: f32 = 1.0;
/// Spacing (m) of the first rings searched for dry ground.
const SEARCH_STEP: f32 = 2.0;
/// Dry ground needed around the chosen point (m).
const SHORE_MARGIN: f32 = 1.5;
/// Height difference across that margin that still counts as standing room.
const MAX_STEP_HEIGHT: f32 = 1.5;

/// Point of `area` (`[min_x, min_z, max_x, max_z]`) nearest to `from`, within
/// the spacing of the search rings, for which `ground` gives a height.
fn nearest_ground(
    from: Vec2,
    area: [f32; 4],
    mut ground: impl FnMut(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    let min = Vec2::new(area[0], area[1]);
    let max = Vec2::new(area[2], area[3]);
    let reach = (from - min).abs().max((max - from).abs()).length();
    let mut radius = SEARCH_STEP;
    while radius <= reach {
        // Rings spread out with distance, so large worlds stay cheap.
        let step = (radius * 0.05).max(SEARCH_STEP);
        let count = (std::f32::consts::TAU * radius / step).ceil() as u32;
        for i in 0..count {
            let angle = std::f32::consts::TAU * i as f32 / count as f32;
            let at = from + Vec2::from_angle(angle) * radius;
            if at.cmpge(min).all()
                && at.cmple(max).all()
                && let Some(y) = ground(at)
            {
                return Some(Vec3::new(at.x, y, at.y));
            }
        }
        radius += step;
    }
    None
}

impl crate::engine3d::engine::State {
    /// Player, play camera and editor camera. Also covers the spawn of Play,
    /// which starts wherever the player stands.
    pub fn rescue_from_terrain(&mut self) {
        let terrain: Vec<EntityId> = self
            .worldgen
            .spawned
            .values()
            .map(|chunk| chunk.entity_id)
            .collect();
        if terrain.is_empty() {
            return;
        }
        if self.has_play_character() {
            let feet = self.play_character_feet_position();
            if let Some(y) = self
                .physics
                .buried_surface_y(feet + Vec3::Y * FEET_TOLERANCE, &terrain)
            {
                let surface = Vec3::new(feet.x, y + 0.02, feet.z);
                self.set_play_character_feet_position(surface);
                self.sync_play_camera_on_player_feet_moved(feet, surface);
                self.reset_play_controller_motion();
                self.emit_play_character_view_changed(true);
            }
            let eye = self.play_camera_eye_position;
            if let Some(y) = self.physics.buried_surface_y(eye, &terrain) {
                self.play_camera_eye_position.y = y + PLAY_CHARACTER_EYE_OFFSET;
            }
        }
        if self.uses_editor_viewport_camera() {
            let eye = self.camera_world_position();
            if let Some(y) = self.physics.buried_surface_y(eye, &terrain) {
                // Lift the pivot: the view keeps its angles and distance.
                self.editor_orbit_target =
                    self.editor_orbit_look_at_pivot() + Vec3::Y * (y + CAMERA_CLEARANCE - eye.y);
                self.sync_editor_camera_entity_from_viewport();
            }
        }
    }

    /// A player standing in or over a lake or river moves to the nearest dry
    /// ground, or floats on the surface if there is none. Cameras under water
    /// rise above it.
    pub(super) fn rescue_from_water(&mut self) {
        if self.has_play_character() {
            let feet = self.play_character_feet_position();
            // Caves under a lake bed are dry.
            if let Some((level, floor, _)) = self.water.mass.surface_at(feet.x, feet.z)
                && feet.y > floor - 1.0
            {
                let target = self
                    .dry_ground_near(Vec2::new(feet.x, feet.z))
                    .map(|ground| ground + Vec3::Y * 0.02)
                    .unwrap_or_else(|| Vec3::new(feet.x, feet.y.max(level), feet.z));
                self.set_play_character_feet_position(target);
                self.sync_play_camera_on_player_feet_moved(feet, target);
                self.reset_play_controller_motion();
                self.emit_play_character_view_changed(true);
            }
            let eye = self.play_camera_eye_position;
            if let Some(level) = self.water_above(eye) {
                self.play_camera_eye_position.y = level + PLAY_CHARACTER_EYE_OFFSET;
            }
        }
        if self.uses_editor_viewport_camera() {
            let eye = self.camera_world_position();
            if let Some(level) = self.water_above(eye) {
                self.editor_orbit_target = self.editor_orbit_look_at_pivot()
                    + Vec3::Y * (level + CAMERA_CLEARANCE - eye.y);
                self.sync_editor_camera_entity_from_viewport();
            }
        }
    }

    /// Surface of the water that covers `point`.
    fn water_above(&self, point: Vec3) -> Option<f32> {
        let (level, floor, _) = self.water.mass.surface_at(point.x, point.z)?;
        (point.y < level && point.y > floor - 1.0).then_some(level)
    }

    fn dry_ground_near(&self, from: Vec2) -> Option<Vec3> {
        let chunks = self.worldgen.spawned.values().map(|chunk| chunk.entity_id);
        let handles: Vec<ColliderHandle> =
            self.physics.entity_solids(chunks).keys().copied().collect();
        let dry = |at: Vec2| {
            if self.water.mass.surface_at(at.x, at.y).is_some() {
                return None;
            }
            self.physics.top_surface(&handles, at.x, at.y)
        };
        let b = self.world_bounds_3d;
        let area = [b.min_x(), b.min_z(), b.max_x(), b.max_z()];
        nearest_ground(from, area, |at| {
            let y = dry(at)?;
            [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                .into_iter()
                .all(|side| {
                    dry(at + side * SHORE_MARGIN).is_some_and(|h| (h - y).abs() <= MAX_STEP_HEIGHT)
                })
                .then_some(y)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: [f32; 4] = [-100.0, -100.0, 100.0, 100.0];

    #[test]
    fn the_nearest_shore_of_a_lake_is_chosen() {
        // A lake of 20 m radius centred 10 m east of the player.
        let found = nearest_ground(Vec2::ZERO, AREA, |at| {
            (at.distance(Vec2::new(10.0, 0.0)) > 20.0).then_some(3.0)
        })
        .expect("dry ground");
        assert_eq!(found.y, 3.0);
        // The shore closest to the player is 10 m away.
        let distance = Vec2::new(found.x, found.z).length();
        assert!((10.0..=12.5).contains(&distance), "{found}");
        assert!(found.x < 0.0, "{found}");
    }

    #[test]
    fn a_world_of_water_has_no_dry_ground() {
        assert_eq!(nearest_ground(Vec2::ZERO, AREA, |_| None), None);
    }

    #[test]
    fn the_search_stays_inside_the_area() {
        let found = nearest_ground(Vec2::new(99.0, 99.0), AREA, |at| {
            (at.x < 50.0).then_some(0.0)
        })
        .expect("dry ground");
        assert!(found.x < 50.0 && found.z <= 100.0, "{found}");
    }
}
