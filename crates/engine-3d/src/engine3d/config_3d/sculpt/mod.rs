//! Object sculpting of figures and merged entities. A sculpted entity is a
//! merged entity whose mesh remembers its original shape, so it is saved,
//! collided, copied and played like any other merged one. Imported models
//! (static or skinned) are not sculptable.

pub mod geometry;
pub mod tool;

use glam::Vec3;

use crate::engine3d::config_3d::box_shape_sync;
use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::merge::SharedMergedMesh;
use crate::engine3d::merge::data::{MergedMesh, MergedPart, MergedSubmesh, SculptOrigin};
use crate::engine3d::mesh::{BoxShapeKind, build_box_shape_cpu};

pub use tool::{SculptBrush, SculptStrokeInProgress};

/// Geometry of a sculptable entity, as one undo step stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct SculptState {
    pub box_shape: Option<BoxShapeSnapshot>,
    pub mesh: Option<SharedMergedMesh>,
}

/// The figure as a merged mesh that remembers the figure.
pub fn figure_mesh(shape: &BoxShapeSnapshot) -> MergedMesh {
    let kind = BoxShapeKind::parse(&shape.shape);
    let (vertices, indices, _) = build_box_shape_cpu(shape);
    let (min, max) = shape_local_bounds(kind);
    let (min, max) = (Vec3::from_array(min), Vec3::from_array(max));
    MergedMesh {
        submeshes: vec![MergedSubmesh {
            color: shape.color,
            texture_path: shape.texture_path.clone().filter(|p| !p.trim().is_empty()),
            texture_repeat: shape.texture_repeat,
            positions: vertices.iter().map(|v| v.position).collect(),
            normals: vertices.iter().map(|v| v.normal).collect(),
            uvs: vertices.iter().map(|v| v.uv).collect(),
            indices,
        }],
        parts: vec![MergedPart {
            center: ((min + max) * 0.5).to_array(),
            rotation: [0.0, 0.0, 0.0, 1.0],
            half: ((max - min) * 0.5).to_array(),
        }],
        origin: Some(SculptOrigin::Figure(shape.clone())),
    }
}

/// What resetting `mesh` gives, under the entity's current `scale`; `None`
/// when it was never sculpted.
pub fn original_state(mesh: &MergedMesh, scale: [f32; 3]) -> Option<SculptState> {
    Some(match mesh.origin.as_ref()? {
        SculptOrigin::Figure(shape) => {
            let [width, height, depth] = box_shape_sync::figure_size_from_scale(scale);
            let mut restored = BoxShapeSnapshot {
                width,
                height,
                depth,
                ..shape.clone()
            };
            box_shape_sync::resize_box_shape_after_snapshot_edit(&mut restored, shape);
            SculptState {
                box_shape: Some(restored),
                mesh: None,
            }
        }
        SculptOrigin::Merged(original) => SculptState {
            box_shape: None,
            mesh: Some(SharedMergedMesh::new((**original).clone())),
        },
    })
}

#[cfg(test)]
mod tests;
