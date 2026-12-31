//! Independent camera used by the AI agent for inspection screenshots.
//!
//! It is session state only: never saved with the project and never touches the
//! editor or player camera. In edit mode its frustum is drawn as a gizmo so the
//! user can see where the agent is looking.

use std::collections::BTreeMap;

use glam::{Mat4, Vec3};

/// Default vertical field of view of the agent camera (degrees).
pub const DEFAULT_AGENT_CAMERA_FOV_DEGREES: f32 = 55.0;
/// Smallest allowed vertical field of view (degrees).
pub const MIN_AGENT_CAMERA_FOV_DEGREES: f32 = 10.0;
/// Largest allowed vertical field of view (degrees).
pub const MAX_AGENT_CAMERA_FOV_DEGREES: f32 = 120.0;
/// Maximum number of independent agent cameras kept alive at once.
pub const MAX_AGENT_CAMERAS: usize = 8;
/// Inactivity time after which an agent camera is pruned.
pub const DEFAULT_AGENT_CAMERA_TTL_MS: u64 = 600_000;
/// Maximum characters accepted for an agent camera owner key.
pub const MAX_AGENT_CAMERA_OWNER_CHARS: usize = 64;
/// Minimum eye-target distance so the view matrix stays well defined.
const MIN_TARGET_DISTANCE: f32 = 1e-3;

/// Distinguishable frustum colors, one per bounded agent camera slot.
const AGENT_CAMERA_COLORS: [[f32; 4]; MAX_AGENT_CAMERAS] = [
    [0.15, 0.85, 1.0, 0.95],
    [0.55, 0.95, 0.25, 0.95],
    [1.0, 0.55, 0.15, 0.95],
    [0.95, 0.35, 0.85, 0.95],
    [0.95, 0.9, 0.25, 0.95],
    [0.35, 0.45, 1.0, 0.95],
    [0.95, 0.3, 0.3, 0.95],
    [0.65, 0.4, 1.0, 0.95],
];

/// Frustum color assigned to a bounded camera slot.
#[must_use]
pub fn agent_camera_color(color_index: usize) -> [f32; 4] {
    AGENT_CAMERA_COLORS[color_index % AGENT_CAMERA_COLORS.len()]
}

/// Agent camera slot: its camera, last use timestamp and stable color index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentCameraSlot {
    pub camera: AgentCamera,
    pub last_used_ms: u64,
    pub color_index: usize,
}

/// Per-owner agent cameras with a hard bound, LRU eviction and TTL pruning.
#[derive(Default)]
pub struct AgentCameraBook {
    slots: BTreeMap<String, AgentCameraSlot>,
}

impl AgentCameraBook {
    /// Stores or replaces the camera of `owner`, evicting the least recently
    /// used entry when the book is full. Rejects invalid owner keys.
    pub fn set(&mut self, owner: &str, camera: AgentCamera, now_ms: u64) -> Result<(), String> {
        let chars = owner.chars().count();
        if chars == 0 {
            return Err("agent camera owner must be a non-empty string".to_string());
        }
        if chars > MAX_AGENT_CAMERA_OWNER_CHARS {
            return Err(format!(
                "agent camera owner is too long ({chars} chars; max {MAX_AGENT_CAMERA_OWNER_CHARS})"
            ));
        }
        if owner.chars().any(char::is_control) {
            return Err("agent camera owner must not contain control characters".to_string());
        }
        if let Some(slot) = self.slots.get_mut(owner) {
            slot.camera = camera;
            slot.last_used_ms = now_ms;
            return Ok(());
        }
        if self.slots.len() >= MAX_AGENT_CAMERAS {
            let mut victim: Option<(u64, String)> = None;
            for (key, slot) in &self.slots {
                let older = match &victim {
                    None => true,
                    Some((stamp, victim_key)) => {
                        slot.last_used_ms < *stamp
                            || (slot.last_used_ms == *stamp && key < victim_key)
                    }
                };
                if older {
                    victim = Some((slot.last_used_ms, key.clone()));
                }
            }
            if let Some((_, key)) = victim {
                self.slots.remove(&key);
            }
        }
        let color_index = (0..MAX_AGENT_CAMERAS)
            .find(|index| self.slots.values().all(|slot| slot.color_index != *index))
            .unwrap_or(0);
        self.slots.insert(
            owner.to_string(),
            AgentCameraSlot {
                camera,
                last_used_ms: now_ms,
                color_index,
            },
        );
        Ok(())
    }

    /// Removes `owner`'s camera; returns whether one existed.
    pub fn remove(&mut self, owner: &str) -> bool {
        self.slots.remove(owner).is_some()
    }

    /// Removes every agent camera (project switch / scene reset).
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// Camera of `owner` without refreshing its last use timestamp.
    #[must_use]
    pub fn get(&self, owner: &str) -> Option<AgentCamera> {
        self.slots.get(owner).map(|slot| slot.camera)
    }

    /// Camera of `owner`, refreshing its last use timestamp.
    pub fn touch(&mut self, owner: &str, now_ms: u64) -> Option<AgentCamera> {
        let slot = self.slots.get_mut(owner)?;
        slot.last_used_ms = now_ms;
        Some(slot.camera)
    }

    /// Drops cameras idle for at least `ttl_ms`; returns how many were removed.
    pub fn prune(&mut self, now_ms: u64, ttl_ms: u64) -> usize {
        let before = self.slots.len();
        self.slots
            .retain(|_, slot| now_ms.saturating_sub(slot.last_used_ms) < ttl_ms);
        before - self.slots.len()
    }

    /// `(owner, camera, color_index)` of every live camera, sorted by owner.
    #[must_use]
    pub fn entries(&self) -> Vec<(&str, AgentCamera, usize)> {
        self.slots
            .iter()
            .map(|(owner, slot)| (owner.as_str(), slot.camera, slot.color_index))
            .collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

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

    fn camera(eye: [f32; 3]) -> AgentCamera {
        AgentCamera::new(eye, [0.0, 0.0, 0.0], 55.0).expect("camera")
    }

    #[test]
    fn book_isolates_cameras_per_owner() {
        let mut book = AgentCameraBook::default();
        let alice = camera([0.0, 0.0, 5.0]);
        let bob = camera([5.0, 0.0, 0.0]);
        book.set("alice", alice, 1).expect("set alice");
        book.set("bob", bob, 2).expect("set bob");
        assert_eq!(book.get("alice"), Some(alice));
        assert_eq!(book.get("bob"), Some(bob));
        assert!(book.remove("alice"));
        assert!(!book.remove("alice"));
        assert_eq!(book.get("alice"), None);
        assert_eq!(book.get("bob"), Some(bob));
        book.clear();
        assert!(book.is_empty());
        assert!(book.set("", alice, 3).is_err());
        assert!(
            book.set(&"x".repeat(MAX_AGENT_CAMERA_OWNER_CHARS + 1), alice, 3)
                .is_err()
        );
    }

    #[test]
    fn book_is_bounded_evicts_lru_and_keeps_colors_distinct() {
        let mut book = AgentCameraBook::default();
        for index in 0..MAX_AGENT_CAMERAS {
            let owner = format!("agent-{index}");
            book.set(&owner, camera([index as f32, 0.0, 5.0]), index as u64 + 1)
                .expect("set");
        }
        let colors: std::collections::BTreeSet<usize> = book
            .entries()
            .into_iter()
            .map(|(_, _, color)| color)
            .collect();
        assert_eq!(colors.len(), MAX_AGENT_CAMERAS);
        assert_eq!(book.touch("agent-0", 100), Some(camera([0.0, 0.0, 5.0])));
        book.set("agent-new", camera([9.0, 0.0, 5.0]), 101)
            .expect("set new");
        assert_eq!(book.len(), MAX_AGENT_CAMERAS);
        assert!(book.get("agent-0").is_some());
        assert!(book.get("agent-1").is_none());
        assert!(book.get("agent-new").is_some());
    }

    #[test]
    fn book_prunes_expired_cameras_only() {
        let mut book = AgentCameraBook::default();
        book.set("old", camera([0.0, 0.0, 5.0]), 0)
            .expect("set old");
        book.set("fresh", camera([1.0, 0.0, 5.0]), 550)
            .expect("set fresh");
        assert_eq!(book.prune(650, 600), 1);
        assert_eq!(book.get("old"), None);
        assert!(book.get("fresh").is_some());
        assert_eq!(book.prune(2_000, 600), 1);
        assert!(book.is_empty());
    }
}
