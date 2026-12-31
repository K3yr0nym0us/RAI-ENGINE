//! Persisted geometry of a merged entity. It travels inside the save manifest,
//! so it is untrusted input: always [`MergedMesh::validate`] before use.

use std::sync::Arc;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::engine3d::config_3d::placement_solid::Obb;
use crate::engine3d::ipc::BoxShapeSnapshot;

/// Path marker of merged entities in the manifest.
pub const MERGED_MARKER: &str = "[Merged]";

pub const MAX_VERTICES: usize = 200_000;
pub const MAX_INDICES: usize = 600_000;
pub const MAX_SUBMESHES: usize = 64;
pub const MAX_PARTS: usize = 512;
/// Largest accepted local coordinate, in meters.
const MAX_COORD: f32 = 100_000.0;

fn default_texture_repeat() -> [f32; 2] {
    [1.0, 1.0]
}

/// Surfaces of the merged mesh that share one material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergedSubmesh {
    pub color: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_path: Option<String>,
    /// Tiling already baked into `uvs` (u, v); changing it rescales the UVs.
    #[serde(default = "default_texture_repeat")]
    pub texture_repeat: [f32; 2],
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Oriented box of one source part, relative to the merged pivot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MergedPart {
    pub center: [f32; 3],
    pub rotation: [f32; 4],
    pub half: [f32; 3],
}

impl MergedPart {
    pub fn rotation(&self) -> Quat {
        let [x, y, z, w] = self.rotation;
        Quat::from_xyzw(x, y, z, w).normalize()
    }

    /// Box in world space under the entity transform. Exact for uniform scale
    /// or unrotated parts; otherwise it bounds the sheared box.
    pub fn world_obb(&self, position: Vec3, rotation: Quat, scale: Vec3) -> Obb {
        let own = self.rotation();
        let center = Vec3::from_array(self.center);
        let half = Vec3::from_array(self.half);
        let uniform = scale.abs_diff_eq(Vec3::splat(scale.x), 1e-4);
        let (axes, half) = if uniform {
            let total = rotation * own;
            (
                [total * Vec3::X, total * Vec3::Y, total * Vec3::Z],
                half * scale.x.abs(),
            )
        } else {
            let mut extent = Vec3::ZERO;
            for axis in 0..3 {
                let mut direction = Vec3::ZERO;
                direction[axis] = half[axis];
                extent += ((own * direction) * scale).abs();
            }
            (
                [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z],
                extent,
            )
        };
        Obb {
            center: position + rotation * (center * scale),
            axes,
            half,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergedMesh {
    pub submeshes: Vec<MergedSubmesh>,
    pub parts: Vec<MergedPart>,
    /// Shape before sculpting; `None` while the mesh was never sculpted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SculptOrigin>,
}

/// What "reset shape" brings back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SculptOrigin {
    Figure(BoxShapeSnapshot),
    Merged(Box<MergedMesh>),
}

/// Cheap to clone: metadata and undo snapshots copy it around.
pub type SharedMergedMesh = Arc<MergedMesh>;

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
}

impl MergedMesh {
    pub fn validate(&self) -> Result<(), String> {
        if self.submeshes.is_empty() || self.submeshes.len() > MAX_SUBMESHES {
            return Err("merged mesh: invalid submesh count".into());
        }
        if self.parts.is_empty() || self.parts.len() > MAX_PARTS {
            return Err("merged mesh: invalid part count".into());
        }
        let (mut vertices, mut indices) = (0usize, 0usize);
        for sub in &self.submeshes {
            let count = sub.positions.len();
            vertices = vertices.saturating_add(count);
            indices = indices.saturating_add(sub.indices.len());
            if vertices > MAX_VERTICES || indices > MAX_INDICES {
                return Err("merged mesh: too large".into());
            }
            if count == 0 || sub.normals.len() != count || sub.uvs.len() != count {
                return Err("merged mesh: mismatched vertex attributes".into());
            }
            if sub.indices.is_empty()
                || !sub.indices.len().is_multiple_of(3)
                || sub.indices.iter().any(|&i| i as usize >= count)
            {
                return Err("merged mesh: invalid indices".into());
            }
            if !sub.positions.iter().all(|p| finite(p))
                || !sub.normals.iter().all(|n| finite(n))
                || !sub.uvs.iter().all(|uv| finite(uv))
                || !finite(&sub.color)
                || !sub
                    .texture_repeat
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= MAX_COORD)
            {
                return Err("merged mesh: non-finite values".into());
            }
            if !sub.texture_repeat.iter().all(|v| *v > 0.0) {
                return Err("merged mesh: invalid texture repeat".into());
            }
        }
        let valid_part = |p: &MergedPart| {
            finite(&p.center)
                && finite(&p.half)
                && finite(&p.rotation)
                && p.rotation.iter().map(|v| v * v).sum::<f32>() > 1e-6
        };
        if !self.parts.iter().all(valid_part) {
            return Err("merged mesh: invalid part bounds".into());
        }
        if let Some(SculptOrigin::Merged(original)) = &self.origin {
            if original.origin.is_some() {
                return Err("merged mesh: nested sculpt origin".into());
            }
            original.validate()?;
        }
        Ok(())
    }

    /// Local AABB of every vertex.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for position in self.submeshes.iter().flat_map(|s| &s.positions) {
            let p = Vec3::from_array(*position);
            min = min.min(p);
            max = max.max(p);
        }
        (min, max)
    }

    /// Whole surface, scaled, for the collider. Mirrored scales keep the
    /// outward winding.
    pub fn collision_triangles(&self, scale: Vec3) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let mirrored = Mat4::from_scale(scale).determinant() < 0.0;
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for sub in &self.submeshes {
            let base = vertices.len() as u32;
            vertices.extend(sub.positions.iter().map(|p| Vec3::from_array(*p) * scale));
            for tri in sub.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| i + base);
                triangles.push(if mirrored { [a, c, b] } else { [a, b, c] });
            }
        }
        (vertices, triangles)
    }
}
