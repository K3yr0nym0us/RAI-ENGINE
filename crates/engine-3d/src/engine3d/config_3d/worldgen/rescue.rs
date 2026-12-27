//! After generating, and when play starts: whatever ended up inside solid
//! terrain goes to the surface. Caves and overhangs are air and stay.

use glam::Vec3;

use crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_EYE_OFFSET;
use crate::engine3d::ecs::EntityId;

/// Feet may sink this much without counting as buried.
const FEET_TOLERANCE: f32 = 0.1;
/// Height left between the surface and a rescued editor camera.
const CAMERA_CLEARANCE: f32 = 1.0;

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
}
