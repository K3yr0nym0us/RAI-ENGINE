use glam::{Quat, Vec2, Vec3};

use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::PlayCameraFollowMode;

/// Editor camera while playing: above and behind the player.
const FOLLOW_PITCH: f32 = 0.3;
const FOLLOW_DISTANCE: f32 = 4.0;
/// Under this the orbit view turns into a first person one.
const FOLLOW_MIN_DISTANCE: f32 = 0.6;

/// Orbit yaw that puts the camera behind someone facing `forward_xz`.
fn behind_player_yaw(forward_xz: Vec2) -> f32 {
    (-forward_xz.y).atan2(-forward_xz.x)
}

/// From the player's head to the editor camera that follows.
fn follow_eye_offset(yaw: f32) -> Vec3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = FOLLOW_PITCH.sin_cos();
    Vec3::new(cy * cp, sp, sy * cp) * FOLLOW_DISTANCE
}

#[derive(Clone, Copy)]
pub struct PreviewEntityTransform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Clone, Copy)]
pub struct PreviewFpEditorView {
    pub play_camera_eye_position: Vec3,
    /// The saved eye relative to the player's head and facing.
    pub eye_offset_local: Vec3,
    pub play_camera_fixed_position: Option<Vec3>,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub fov_y: f32,
    pub frustum_distance: f32,
    pub follow_mode: PlayCameraFollowMode,
    pub camera_view: crate::engine3d::ipc::PlayCameraView,
    pub editor_orbit_target: Vec3,
    pub editor_viewport_yaw: f32,
    pub editor_viewport_pitch: f32,
    pub editor_viewport_distance: f32,
}

impl State {
    pub fn capture_preview_editor_snapshots(&mut self) {
        self.preview_entity_transform_snapshots.clear();
        for &id in self.world.entities() {
            let Some(t) = self.world.get::<Transform>(id) else {
                continue;
            };
            self.preview_entity_transform_snapshots.insert(
                id,
                PreviewEntityTransform {
                    position: t.position,
                    rotation: t.rotation,
                    scale: t.scale,
                },
            );
        }

        self.capture_play_camera_follow_offset();
        self.preview_fp_view_snapshot = if self.has_play_character() {
            Some(PreviewFpEditorView {
                play_camera_eye_position: self.play_camera_eye_position,
                eye_offset_local: self.play_camera_follow_offset_local,
                play_camera_fixed_position: self.play_camera_fixed_position,
                camera_yaw: self.camera.yaw,
                camera_pitch: self.camera.pitch,
                fov_y: self.camera.fov_y,
                frustum_distance: self.fps_editor_frustum_distance,
                follow_mode: self.play_camera_follow_mode,
                camera_view: self.play_camera_view,
                editor_orbit_target: self.editor_orbit_target,
                editor_viewport_yaw: self.editor_viewport_yaw,
                editor_viewport_pitch: self.editor_viewport_pitch,
                editor_viewport_distance: self.editor_viewport_distance,
            })
        } else {
            None
        };
    }

    pub fn restore_preview_editor_snapshots_on_enter(&mut self) {
        let ids: Vec<EntityId> = self
            .preview_entity_transform_snapshots
            .keys()
            .copied()
            .collect();
        for id in ids {
            let Some(snap) = self.preview_entity_transform_snapshots.get(&id).copied() else {
                continue;
            };
            if let Some(t) = self.world.get_mut::<Transform>(id) {
                t.position = snap.position;
                t.rotation = snap.rotation;
                t.scale = snap.scale;
            }
        }

        if let Some(fp) = self.preview_fp_view_snapshot {
            self.play_camera_eye_position = fp.play_camera_eye_position;
            self.play_camera_fixed_position = fp.play_camera_fixed_position;
            self.camera.yaw = fp.camera_yaw;
            self.camera.pitch = fp.camera_pitch;
            self.camera.fov_y = fp.fov_y;
            self.fps_editor_frustum_distance = fp.frustum_distance;
            self.play_camera_follow_mode = fp.follow_mode;
            self.play_camera_view = fp.camera_view;
            self.editor_orbit_target = fp.editor_orbit_target;
            self.editor_viewport_yaw = fp.editor_viewport_yaw;
            self.editor_viewport_pitch = fp.editor_viewport_pitch;
            self.editor_viewport_distance = fp.editor_viewport_distance;
            self.sync_editor_camera_entity_from_viewport();
            self.capture_play_camera_follow_offset();
        }

        if self.play_character_entity.is_some() {
            self.ensure_play_character_kinematic_only();
        }
    }

    /// Moves the editor viewport behind the player; the game camera is not
    /// touched.
    pub(crate) fn follow_player_with_editor_camera(&mut self) {
        let Some(player) = self.play_character_entity else {
            return;
        };
        let yaw = if self.play_camera_view.uses_mouse_look() {
            self.camera.yaw
        } else {
            let Some(t) = self.world.get::<Transform>(player) else {
                return;
            };
            let mesh = self.play_character_mesh_forward_xz;
            let forward = t.rotation * Vec3::new(mesh.x, 0.0, mesh.y);
            behind_player_yaw(Vec2::new(forward.x, forward.z))
        };
        let head = self.play_character_head_world();
        let eye = self.resolve_play_camera_eye_line_of_sight(head, head + follow_eye_offset(yaw));
        self.editor_orbit_target = head;
        self.editor_viewport_yaw = yaw;
        self.editor_viewport_pitch = FOLLOW_PITCH;
        self.editor_viewport_distance = (eye - head)
            .length()
            .clamp(FOLLOW_MIN_DISTANCE, FOLLOW_DISTANCE);
    }

    /// Play stopped keeping its results: the authored game camera follows the
    /// player to where it ended, looking where it looked, and the editor
    /// viewport stays behind it.
    pub(crate) fn keep_preview_editor_view(&mut self) {
        if let Some(fp) = self.preview_fp_view_snapshot {
            self.play_crouch_drop = 0.0;
            self.play_camera_fixed_position = fp.play_camera_fixed_position;
            self.camera.fov_y = fp.fov_y;
            self.fps_editor_frustum_distance = fp.frustum_distance;
            self.play_camera_follow_mode = fp.follow_mode;
            self.play_camera_view = fp.camera_view;
            self.play_camera_eye_position = self.play_character_head_world()
                + Self::follow_offset_world_from_local(
                    fp.eye_offset_local,
                    self.play_character_body_yaw(),
                );
            self.follow_player_with_editor_camera();
            self.sync_editor_camera_entity_from_viewport();
            self.capture_play_camera_follow_offset();
        }

        if self.play_character_entity.is_some() {
            self.ensure_play_character_kinematic_only();
        }
    }

    pub fn clear_preview_editor_snapshots(&mut self) {
        self.play_session = None;
        self.script_engine.discard_suspended_entities();
        self.preview_entity_transform_snapshots.clear();
        self.preview_fp_view_snapshot = None;
        self.play_session_body_yaw_baseline = 0.0;
        self.play_session_camera_yaw_baseline = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_camera_stays_above_and_behind_the_player() {
        for yaw in [0.0_f32, 0.8, -2.5, 3.0] {
            let forward = Vec2::new(-yaw.cos(), -yaw.sin());
            let behind = behind_player_yaw(forward);
            assert!((behind.sin() - yaw.sin()).abs() < 1e-5);
            assert!((behind.cos() - yaw.cos()).abs() < 1e-5);

            let eye = follow_eye_offset(behind);
            assert!(eye.y > 0.0);
            assert!(Vec2::new(eye.x, eye.z).dot(forward) < 0.0);
        }
    }
}
