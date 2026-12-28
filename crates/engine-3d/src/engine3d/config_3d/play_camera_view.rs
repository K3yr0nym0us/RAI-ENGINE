use glam::{Mat4, Vec3};

use crate::engine3d::engine::State;
use crate::engine3d::ipc::PlayCameraView;

/// Resolved game-camera pose (eye + orientation) for the active play view.
#[derive(Clone, Copy, Debug)]
pub struct PlayCameraPose {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// When set, use this view matrix instead of `look_at_rh(eye, eye+forward(yaw,pitch), Y)`.
    /// Needed for top-down where forward is parallel to world up.
    pub view: Option<Mat4>,
}

impl PlayCameraPose {
    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        if let Some(view) = self.view {
            return view;
        }
        // Engine convention (Camera::view_matrix_from_eye): positive pitch looks DOWN.
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let forward = Vec3::new(-cy * cp, -sp, -sy * cp);
        Mat4::look_at_rh(self.eye, self.eye + forward, Vec3::Y)
    }

    /// Horizontal forward projected to the ground plane (engine convention).
    #[must_use]
    pub fn forward_xz(self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let forward = Vec3::new(-cy, 0.0, -sy);
        let len = forward.length();
        if len > 1e-6 {
            forward / len
        } else {
            Vec3::NEG_Z
        }
    }

    /// Horizontal right projected to the ground plane (engine convention).
    #[must_use]
    pub fn right_xz(self) -> Vec3 {
        let forward = self.forward_xz();
        let right = forward.cross(Vec3::Y);
        let len = right.length();
        if len > 1e-6 { right / len } else { Vec3::X }
    }
}

const THIRD_PERSON_DISTANCE: f32 = 4.0;
const THIRD_PERSON_LIFT: f32 = 0.35;
const OVER_SHOULDER_DISTANCE: f32 = 1.8;
const OVER_SHOULDER_RIGHT: f32 = 0.55;
const OVER_SHOULDER_LIFT: f32 = 0.15;
const HIGH_ANGLE_DISTANCE: f32 = 10.0;
const HIGH_ANGLE_PITCH: f32 = 55.0_f32.to_radians();
const ISOMETRIC_DISTANCE: f32 = 10.0;
const ISOMETRIC_PITCH: f32 = 35.0_f32.to_radians();
const ISOMETRIC_YAW_OFFSET: f32 = 45.0_f32.to_radians();
const SIDE_SCROLLER_DISTANCE: f32 = 8.0;
const FRONT_DISTANCE: f32 = 6.0;
const FRONT_LIFT: f32 = 0.2;
const TOP_DOWN_HEIGHT: f32 = 10.0;

/// Engine convention: (-cos(yaw)*cos(pitch), -sin(pitch), -sin(yaw)*cos(pitch)).
/// Positive pitch looks DOWN.
fn dir_from_yaw_pitch(yaw: f32, pitch: f32) -> Vec3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    Vec3::new(-cy * cp, -sp, -sy * cp).normalize_or_zero()
}

fn yaw_pitch_from_dir(dir: Vec3) -> (f32, f32) {
    let dir = dir.normalize_or_zero();
    if dir.length_squared() < 1e-8 {
        return (0.0, 0.0);
    }
    // dir = (-cy*cp, -sp, -sy*cp)
    let pitch = (-dir.y).clamp(-1.0, 1.0).asin();
    let yaw = (-dir.z).atan2(-dir.x);
    (yaw, pitch)
}

fn look_at_pose(eye: Vec3, target: Vec3, fallback_yaw: f32) -> PlayCameraPose {
    let dir = (target - eye).normalize_or_zero();
    let (yaw, pitch) = if dir.length_squared() < 1e-8 {
        (fallback_yaw, 0.0)
    } else {
        yaw_pitch_from_dir(dir)
    };
    PlayCameraPose {
        eye,
        yaw,
        pitch,
        view: Some(Mat4::look_at_rh(eye, target, Vec3::Y)),
    }
}

/// Screen-relative movement basis derived from the actual view matrix.
/// W = up/away on screen, D = right on screen, projected to ground plane.
fn screen_move_basis_from_view(view: Mat4) -> (Vec3, Vec3) {
    let inv = view.inverse();
    let forward_world = inv.transform_vector3(Vec3::NEG_Z); // camera forward
    let right_world = inv.transform_vector3(Vec3::X);
    let mut forward = Vec3::new(forward_world.x, 0.0, forward_world.z);
    if forward.length_squared() < 1e-6 {
        // Top-down: forward is straight down, use screen-up instead.
        let up_world = inv.transform_vector3(Vec3::Y);
        forward = Vec3::new(up_world.x, 0.0, up_world.z);
    }
    let forward = if forward.length_squared() > 1e-6 {
        forward.normalize()
    } else {
        Vec3::NEG_Z
    };
    let mut right = Vec3::new(right_world.x, 0.0, right_world.z);
    if right.length_squared() < 1e-6 {
        right = forward.cross(Vec3::Y);
    }
    let right = if right.length_squared() > 1e-6 {
        right.normalize()
    } else {
        Vec3::X
    };
    (forward, right)
}

fn top_down_up(yaw: f32) -> Vec3 {
    let up = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
    if up.length_squared() < 1e-6 {
        Vec3::NEG_Z
    } else {
        up.normalize()
    }
}

impl State {
    /// Single source of truth for the active GAME camera pose.
    /// Used by view matrix, camera world position, uniforms and gizmo.
    #[must_use]
    pub fn play_camera_pose(&self) -> PlayCameraPose {
        let base_yaw = self.camera.yaw;
        let base_pitch = self.camera.pitch;
        let head = self.play_character_head_world();
        match self.play_camera_view {
            PlayCameraView::FirstPerson => PlayCameraPose {
                eye: self.play_view_eye(),
                yaw: base_yaw,
                pitch: base_pitch,
                view: None,
            },
            PlayCameraView::OverShoulder => {
                let forward = dir_from_yaw_pitch(base_yaw, base_pitch);
                let right = forward.cross(Vec3::Y).normalize_or_zero();
                let desired = head - forward * OVER_SHOULDER_DISTANCE
                    + right * OVER_SHOULDER_RIGHT
                    + Vec3::Y * OVER_SHOULDER_LIFT;
                let eye = self.resolve_play_camera_eye_line_of_sight(head, desired);
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: base_pitch,
                    view: None,
                }
            }
            PlayCameraView::ThirdPerson => {
                let forward = dir_from_yaw_pitch(base_yaw, base_pitch);
                let desired = head - forward * THIRD_PERSON_DISTANCE + Vec3::Y * THIRD_PERSON_LIFT;
                let eye = self.resolve_play_camera_eye_line_of_sight(head, desired);
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: base_pitch,
                    view: None,
                }
            }
            PlayCameraView::TopDown => {
                let eye = head + Vec3::Y * TOP_DOWN_HEIGHT;
                // Looking straight down: use a fixed up that is not parallel to forward.
                // The up vector is also the screen-up movement direction (must match).
                let up = top_down_up(base_yaw);
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: -std::f32::consts::FRAC_PI_2 + 0.001,
                    view: Some(Mat4::look_at_rh(eye, head, up)),
                }
            }
            PlayCameraView::Isometric => {
                let yaw = base_yaw + ISOMETRIC_YAW_OFFSET;
                let forward = dir_from_yaw_pitch(yaw, ISOMETRIC_PITCH);
                let eye = head - forward * ISOMETRIC_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::SideScroller => {
                let yaw = base_yaw + std::f32::consts::FRAC_PI_2;
                let forward = dir_from_yaw_pitch(yaw, 0.0);
                let eye = head - forward * SIDE_SCROLLER_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::Front => {
                let yaw = base_yaw + std::f32::consts::PI;
                let forward = dir_from_yaw_pitch(yaw, 0.0);
                let eye = head - forward * FRONT_DISTANCE + Vec3::Y * FRONT_LIFT;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::HighAngle => {
                let yaw = base_yaw;
                let forward = dir_from_yaw_pitch(yaw, HIGH_ANGLE_PITCH);
                let eye = head - forward * HIGH_ANGLE_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::FixedTracking => {
                let eye = self
                    .play_camera_fixed_position
                    .unwrap_or(self.play_camera_eye_position);
                look_at_pose(eye, head, base_yaw)
            }
        }
    }

    /// Screen-relative ground movement basis for fixed-angle views.
    /// Derived from the ACTUAL view pose (matrix) of the active view.
    /// Returns (forward_on_ground, right_on_ground) normalized.
    #[must_use]
    pub fn play_screen_move_basis(&self) -> (Vec3, Vec3) {
        screen_move_basis_from_view(self.play_camera_pose().view_matrix())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::config_3d::camera_3d::Camera;

    fn camera_forward(yaw: f32, pitch: f32) -> Vec3 {
        let mut cam = Camera::new();
        cam.yaw = yaw;
        cam.pitch = pitch;
        cam.view_forward()
    }

    fn camera_view(yaw: f32, pitch: f32, eye: Vec3) -> Mat4 {
        let cam = Camera::new();
        cam.view_matrix_from_eye(eye, yaw, pitch)
    }

    fn pose_no_los(
        view: PlayCameraView,
        head: Vec3,
        saved_eye: Vec3,
        fixed_eye: Option<Vec3>,
        base_yaw: f32,
        base_pitch: f32,
    ) -> PlayCameraPose {
        match view {
            PlayCameraView::FirstPerson => PlayCameraPose {
                eye: saved_eye,
                yaw: base_yaw,
                pitch: base_pitch,
                view: None,
            },
            PlayCameraView::OverShoulder => {
                let forward = dir_from_yaw_pitch(base_yaw, base_pitch);
                let right = forward.cross(Vec3::Y).normalize_or_zero();
                let eye = head - forward * OVER_SHOULDER_DISTANCE
                    + right * OVER_SHOULDER_RIGHT
                    + Vec3::Y * OVER_SHOULDER_LIFT;
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: base_pitch,
                    view: None,
                }
            }
            PlayCameraView::ThirdPerson => {
                let forward = dir_from_yaw_pitch(base_yaw, base_pitch);
                let eye = head - forward * THIRD_PERSON_DISTANCE + Vec3::Y * THIRD_PERSON_LIFT;
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: base_pitch,
                    view: None,
                }
            }
            PlayCameraView::TopDown => {
                let eye = head + Vec3::Y * TOP_DOWN_HEIGHT;
                let up = top_down_up(base_yaw);
                PlayCameraPose {
                    eye,
                    yaw: base_yaw,
                    pitch: -std::f32::consts::FRAC_PI_2 + 0.001,
                    view: Some(Mat4::look_at_rh(eye, head, up)),
                }
            }
            PlayCameraView::Isometric => {
                let yaw = base_yaw + ISOMETRIC_YAW_OFFSET;
                let forward = dir_from_yaw_pitch(yaw, ISOMETRIC_PITCH);
                let eye = head - forward * ISOMETRIC_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::SideScroller => {
                let yaw = base_yaw + std::f32::consts::FRAC_PI_2;
                let forward = dir_from_yaw_pitch(yaw, 0.0);
                let eye = head - forward * SIDE_SCROLLER_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::Front => {
                let yaw = base_yaw + std::f32::consts::PI;
                let forward = dir_from_yaw_pitch(yaw, 0.0);
                let eye = head - forward * FRONT_DISTANCE + Vec3::Y * FRONT_LIFT;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::HighAngle => {
                let yaw = base_yaw;
                let forward = dir_from_yaw_pitch(yaw, HIGH_ANGLE_PITCH);
                let eye = head - forward * HIGH_ANGLE_DISTANCE;
                look_at_pose(eye, head, yaw)
            }
            PlayCameraView::FixedTracking => {
                let eye = fixed_eye.unwrap_or(saved_eye);
                look_at_pose(eye, head, base_yaw)
            }
        }
    }

    fn assert_head_in_front_of_camera(pose: PlayCameraPose, head: Vec3, name: &str) {
        let view = pose.view_matrix();
        let view_head = view.transform_point3(head);
        let cam_dist = (pose.eye - head).length();
        if cam_dist < 0.05 {
            // First-person: camera is at the head/eye point.
            assert!(
                view_head.z.abs() < 0.1,
                "{name}: head should be at camera origin in view"
            );
        } else {
            assert!(
                view_head.z < -0.01,
                "{name}: head should be in front of camera, view-space z={}",
                view_head.z
            );
        }
    }

    fn assert_screen_basis(name: &str, pose: PlayCameraPose) {
        let view = pose.view_matrix();
        let inv = view.inverse();
        let screen_up_world = inv.transform_vector3(Vec3::Y);
        let screen_right_world = inv.transform_vector3(Vec3::X);
        let (fwd, right) = screen_move_basis_from_view(view);
        assert!(
            fwd.is_finite() && right.is_finite(),
            "{name}: non-finite basis"
        );
        assert!(
            (fwd.length() - 1.0).abs() < 1e-3,
            "{name}: forward not normalized"
        );
        assert!(
            (right.length() - 1.0).abs() < 1e-3,
            "{name}: right not normalized"
        );

        let up_xz = Vec3::new(screen_up_world.x, 0.0, screen_up_world.z).normalize_or_zero();
        let right_xz =
            Vec3::new(screen_right_world.x, 0.0, screen_right_world.z).normalize_or_zero();
        // W should go up/away on screen (same ground direction as camera forward or screen-up).
        let forward_world = inv.transform_vector3(Vec3::NEG_Z);
        let away_xz = Vec3::new(forward_world.x, 0.0, forward_world.z).normalize_or_zero();
        let expected_w = if away_xz.length_squared() > 1e-4 {
            away_xz
        } else {
            up_xz
        };
        assert!(
            fwd.dot(expected_w) > 0.6,
            "{name}: W not up/away on screen (dot={})",
            fwd.dot(expected_w)
        );
        if right_xz.length_squared() > 1e-4 {
            assert!(
                right.dot(right_xz) > 0.6,
                "{name}: D not right on screen (dot={})",
                right.dot(right_xz)
            );
        }
    }

    #[test]
    fn yaw_pitch_roundtrip_matches_engine_convention() {
        let yaw = 0.7;
        let pitch = -0.3; // looking up (positive pitch is down in engine convention)
        let dir = dir_from_yaw_pitch(yaw, pitch);
        let expected = camera_forward(yaw, pitch);
        assert!((dir - expected).length() < 1e-5);
        let (ry, rp) = yaw_pitch_from_dir(dir);
        assert!((ry - yaw).abs() < 1e-4);
        assert!((rp - pitch).abs() < 1e-4);
    }

    #[test]
    fn first_person_pose_uses_engine_view_matrix() {
        let eye = Vec3::new(1.0, 2.0, 3.0);
        let yaw = 0.4;
        let pitch = -0.2;
        let pose = PlayCameraPose {
            eye,
            yaw,
            pitch,
            view: None,
        };
        let got = pose.view_matrix().to_cols_array_2d();
        let expected = camera_view(yaw, pitch, eye).to_cols_array_2d();
        for i in 0..4 {
            for j in 0..4 {
                assert!(
                    (got[i][j] - expected[i][j]).abs() < 1e-5,
                    "mismatch at [{i}][{j}]"
                );
            }
        }
    }

    #[test]
    fn each_view_keeps_head_in_front_and_fixed_angles_have_screen_basis() {
        let head = Vec3::new(2.0, 1.7, -1.0);
        let saved_eye = Vec3::new(2.0, 1.7, -1.0);
        let fixed_eye = Some(Vec3::new(5.0, 4.0, 3.0));
        let base_yaw = 0.35;
        let base_pitch = -0.1;
        let views = [
            PlayCameraView::FirstPerson,
            PlayCameraView::OverShoulder,
            PlayCameraView::ThirdPerson,
            PlayCameraView::TopDown,
            PlayCameraView::Isometric,
            PlayCameraView::SideScroller,
            PlayCameraView::Front,
            PlayCameraView::HighAngle,
            PlayCameraView::FixedTracking,
        ];
        for view in views {
            let pose = pose_no_los(view, head, saved_eye, fixed_eye, base_yaw, base_pitch);
            let name = format!("{view:?}");
            let m = pose.view_matrix();
            assert!(
                m.to_cols_array().iter().all(|v| v.is_finite()),
                "{name}: non-finite matrix"
            );
            assert_head_in_front_of_camera(pose, head, &name);
            if view.is_fixed_angle() {
                assert_screen_basis(&name, pose);
            }
        }
    }

    #[test]
    fn elevated_views_look_down_from_above_the_character() {
        let head = Vec3::new(2.0, 1.7, -1.0);
        for view in [
            PlayCameraView::TopDown,
            PlayCameraView::Isometric,
            PlayCameraView::HighAngle,
        ] {
            let pose = pose_no_los(view, head, head, None, 0.35, 0.0);
            assert!(pose.eye.y > head.y + 1.0, "{view:?}: eye {}", pose.eye);
        }
    }

    #[test]
    fn third_person_camera_is_behind_character() {
        let head = Vec3::new(0.0, 1.7, 0.0);
        let base_yaw = 0.2;
        let base_pitch = 0.0;
        let pose = pose_no_los(
            PlayCameraView::ThirdPerson,
            head,
            head,
            None,
            base_yaw,
            base_pitch,
        );
        let forward = camera_forward(base_yaw, base_pitch);
        let to_camera = pose.eye - head;
        assert!(
            to_camera.dot(forward) < -0.5,
            "third person should be behind character"
        );
        assert_head_in_front_of_camera(pose, head, "ThirdPerson");
    }

    #[test]
    fn top_down_matrix_up_matches_movement_forward() {
        let head = Vec3::new(0.0, 1.7, 0.0);
        let base_yaw = 0.6;
        let pose = pose_no_los(PlayCameraView::TopDown, head, head, None, base_yaw, 0.0);
        let (forward, _right) = screen_move_basis_from_view(pose.view_matrix());
        let up = top_down_up(base_yaw);
        assert!(
            forward.dot(up) > 0.99,
            "top-down W must match matrix up vector"
        );
    }

    #[test]
    fn fixed_angle_helpers_match_expected_views() {
        assert!(PlayCameraView::FirstPerson.is_first_person());
        assert!(PlayCameraView::OverShoulder.uses_mouse_look());
        assert!(PlayCameraView::ThirdPerson.uses_mouse_look());
        assert!(!PlayCameraView::TopDown.uses_mouse_look());
        assert!(PlayCameraView::TopDown.is_fixed_angle());
        assert!(PlayCameraView::FixedTracking.is_fixed_angle());
        assert!(PlayCameraView::Front.follows_head());
        assert!(!PlayCameraView::FixedTracking.follows_head());
        assert!(!PlayCameraView::FirstPerson.follows_head());
    }

    #[test]
    fn camera_view_serde_default_and_unknown_are_first_person() {
        let missing: PlayCameraView = serde_json::from_str("\"unknown_future_view\"").unwrap();
        assert_eq!(missing, PlayCameraView::FirstPerson);
        assert_eq!(PlayCameraView::default(), PlayCameraView::FirstPerson);

        let ok: PlayCameraView = serde_json::from_str("\"third_person\"").unwrap();
        assert_eq!(ok, PlayCameraView::ThirdPerson);
        assert_eq!(ok.as_wire(), "third_person");
    }
}
