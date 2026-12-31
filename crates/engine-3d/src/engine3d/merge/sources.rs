//! Turns figures and merged meshes into world-space union inputs.

use glam::{DMat3, DMat4, DQuat, DVec2, DVec3, Vec3};

use super::data::MergedMesh;
use super::union::{Material, PartBox, SourceSolid, SourceTriangle};
use crate::engine3d::config_3d::placement_ghost::shape_local_bounds;
use crate::engine3d::ecs::Transform;
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::mesh::{BoxShapeKind, build_box_shape_cpu};

fn material_index(materials: &mut Vec<Material>, material: Material) -> usize {
    materials
        .iter()
        .position(|m| *m == material)
        .unwrap_or_else(|| {
            materials.push(material);
            materials.len() - 1
        })
}

struct Placed {
    matrix: DMat4,
    normal_matrix: DMat3,
    mirrored: bool,
    rotation: DQuat,
    scale: DVec3,
}

impl Placed {
    fn new(transform: &Transform) -> Result<Self, String> {
        let scale = transform.scale.as_dvec3();
        let rotation = transform.rotation.as_dquat().normalize();
        let position = transform.position.as_dvec3();
        if scale.abs().min_element() < 1e-4 {
            return Err("A part has zero size".into());
        }
        let matrix = DMat4::from_scale_rotation_translation(scale, rotation, position);
        let linear = DMat3::from_mat4(matrix);
        Ok(Self {
            matrix,
            normal_matrix: linear.inverse().transpose(),
            mirrored: linear.determinant() < 0.0,
            rotation,
            scale,
        })
    }

    fn triangle(
        &self,
        p: [Vec3; 3],
        n: [Vec3; 3],
        uv: [[f32; 2]; 3],
        material: usize,
    ) -> SourceTriangle {
        let order = if self.mirrored { [0, 2, 1] } else { [0, 1, 2] };
        SourceTriangle {
            p: order.map(|k| self.matrix.transform_point3(p[k].as_dvec3())),
            n: order.map(|k| (self.normal_matrix * n[k].as_dvec3()).normalize_or_zero()),
            uv: order.map(|k| DVec2::new(uv[k][0].into(), uv[k][1].into())),
            material,
        }
    }
}

pub fn figure_solid(
    shape: &BoxShapeSnapshot,
    transform: &Transform,
    materials: &mut Vec<Material>,
) -> Result<SourceSolid, String> {
    let placed = Placed::new(transform)?;
    let kind = BoxShapeKind::parse(&shape.shape);
    let (vertices, indices, _) = build_box_shape_cpu(shape);
    let material = material_index(
        materials,
        Material {
            color: shape.color,
            texture_path: shape.texture_path.clone().filter(|p| !p.trim().is_empty()),
            texture_repeat: shape.texture_repeat,
        },
    );
    let triangles = indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let v = tri.map(|i| &vertices[i as usize]);
            placed.triangle(
                v.map(|v| Vec3::from_array(v.position)),
                v.map(|v| Vec3::from_array(v.normal)),
                v.map(|v| v.uv),
                material,
            )
        })
        .collect();
    let (min, max) = shape_local_bounds(kind);
    let (min, max) = (
        Vec3::from_array(min).as_dvec3(),
        Vec3::from_array(max).as_dvec3(),
    );
    let center = (min + max) * 0.5;
    Ok(SourceSolid {
        triangles,
        boxes: vec![PartBox {
            center: placed.matrix.transform_point3(center),
            rotation: placed.rotation,
            half: (max - min) * 0.5 * placed.scale.abs(),
        }],
    })
}

/// A merged entity merged again keeps its surfaces and part boxes.
pub fn merged_solid(
    mesh: &MergedMesh,
    transform: &Transform,
    materials: &mut Vec<Material>,
) -> Result<SourceSolid, String> {
    mesh.validate()?;
    let placed = Placed::new(transform)?;
    let mut solid = SourceSolid::default();
    for sub in &mesh.submeshes {
        let material = material_index(
            materials,
            Material {
                color: sub.color,
                texture_path: sub.texture_path.clone(),
                texture_repeat: sub.texture_repeat,
            },
        );
        for tri in sub.indices.as_chunks::<3>().0 {
            let ids = tri.map(|i| i as usize);
            solid.triangles.push(placed.triangle(
                ids.map(|i| Vec3::from_array(sub.positions[i])),
                ids.map(|i| Vec3::from_array(sub.normals[i])),
                ids.map(|i| sub.uvs[i]),
                material,
            ));
        }
    }
    for part in &mesh.parts {
        let obb = part.world_obb(transform.position, transform.rotation, transform.scale);
        let [x, y, z] = obb.axes;
        solid.boxes.push(PartBox {
            center: obb.center.as_dvec3(),
            rotation: DQuat::from_mat3(&DMat3::from_cols(
                x.as_dvec3().normalize(),
                y.as_dvec3().normalize(),
                z.as_dvec3().normalize(),
            )),
            half: obb.half.as_dvec3(),
        });
    }
    Ok(solid)
}
