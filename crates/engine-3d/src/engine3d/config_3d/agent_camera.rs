//! Independent camera used by the AI agent for inspection screenshots.
//!
//! It is session state only: never saved with the project and never touches the
//! editor or player camera. In edit mode its frustum is drawn as a gizmo so the
//! user can see where the agent is looking.

use glam::{Mat4, Vec3};

/// Default vertical field of view of the agent camera (degrees).
pub const DEFAULT_AGENT_CAMERA_FOV_DEGREES: f32 = 55.0;
/// Smallest allowed vertical field of view (degrees).
pub const MIN_AGENT_CAMERA_FOV_DEGREES: f32 = 10.0;
/// Largest allowed vertical field of view (degrees).
pub const MAX_AGENT_CAMERA_FOV_DEGREES: f32 = 120.0;
/// Minimum eye-target distance so the view matrix stays well defined.
const MIN_TARGET_DISTANCE: f32 = 1e-3;

/// Agent inspection camera: absolute eye and target in world space plus its
/// own vertical FOV.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentCamera {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_y: f32,
}

impl AgentCamera {
    /// Builds a clamped, finite camera. Returns a user-facing error for
    /// non-finite values or an eye exactly on the target.
    pub fn new(eye: [f32; 3], target: [f32; 3], fov_degrees: f32) -> Result<Self, String> {
        if !eye.iter().all(|value| value.is_finite())
            || !target.iter().all(|value| value.is_finite())
        {
            return Err("agent camera position and target must be finite".to_string());
        }
        if !fov_degrees.is_finite() {
            return Err("agent camera fov must be finite".to_string());
        }
        let eye = Vec3::from_array(eye);
        let target = Vec3::from_array(target);
        if eye.distance(target) < MIN_TARGET_DISTANCE {
            return Err("agent camera position and target must be different".to_string());
        }
        let fov_degrees =
            fov_degrees.clamp(MIN_AGENT_CAMERA_FOV_DEGREES, MAX_AGENT_CAMERA_FOV_DEGREES);
        Ok(Self {
            eye,
            target,
            fov_y: fov_degrees.to_radians(),
        })
    }

    /// World-space view matrix from the eye to the target.
    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        let forward = (self.target - self.eye).normalize_or_zero();
        let up = if forward.y.abs() > 0.999 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        Mat4::look_at_rh(self.eye, self.target, up)
    }

    /// Projection matrix using this camera's FOV and the engine's near/far.
    #[must_use]
    pub fn proj_matrix(&self, aspect: f32, near: f32, far: f32) -> Mat4 {
        let near = near.max(0.01);
        Mat4::perspective_rh(self.fov_y, aspect.max(0.01), near, far.max(near + 0.1))
    }

    /// Yaw and pitch in the engine camera convention (used by the frustum gizmo).
    #[must_use]
    pub fn yaw_pitch(&self) -> (f32, f32) {
        let forward = (self.target - self.eye).normalize_or_zero();
        let pitch = (-forward.y).clamp(-1.0, 1.0).asin();
        let yaw = if forward.x.abs() < 1e-5 && forward.z.abs() < 1e-5 {
            0.0
        } else {
            (-forward.z).atan2(-forward.x)
        };
        (yaw, pitch)
    }

    /// Distance used to draw the frustum gizmo (clamped to a visible range).
    #[must_use]
    pub fn gizmo_distance(&self) -> f32 {
        self.eye.distance(self.target).clamp(1.5, 50.0)
    }

    #[must_use]
    pub fn eye_array(&self) -> [f32; 3] {
        self.eye.to_array()
    }

    #[must_use]
    pub fn target_array(&self) -> [f32; 3] {
        self.target.to_array()
    }

    #[must_use]
    pub fn fov_degrees(&self) -> f32 {
        self.fov_y.to_degrees()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_forward_matches_yaw_pitch_convention() {
        let camera = AgentCamera::new([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], 55.0).expect("camera");
        let (yaw, pitch) = camera.yaw_pitch();
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let forward = Vec3::new(-cy * cp, -sp, -sy * cp).normalize_or_zero();
        let expected = (camera.target - camera.eye).normalize();
        assert!(
            (forward - expected).length() < 1e-4,
            "{forward} != {expected}"
        );
        let view = camera.view_matrix();
        let view_forward = Vec3::new(-view.z_axis.x, -view.z_axis.y, -view.z_axis.z).normalize();
        assert!((view_forward - expected).length() < 1e-4);
    }

    #[test]
    fn invalid_camera_values_are_rejected_and_fov_clamped() {
        assert!(AgentCamera::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 55.0).is_err());
        assert!(AgentCamera::new([f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0], 55.0).is_err());
        assert!(AgentCamera::new([0.0, 0.0, 1.0], [0.0, 0.0, 0.0], f32::INFINITY).is_err());
        let camera = AgentCamera::new([0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 500.0).expect("camera");
        assert!((camera.fov_degrees() - MAX_AGENT_CAMERA_FOV_DEGREES).abs() < 1e-4);
    }
}
