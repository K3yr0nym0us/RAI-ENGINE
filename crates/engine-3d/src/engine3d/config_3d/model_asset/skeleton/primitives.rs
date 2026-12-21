use super::super::*;

pub fn read_skinned_gltf_primitive(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    material_albedos: &HashMap<usize, gltf::image::Data>,
) -> Option<SkinnedMeshData> {
    let reader = primitive.reader(|buf| Some(&buffers[buf.index()]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|n| n.collect())
        .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(0)
        .map(|tc| tc.into_f32().collect())
        .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);
    let joints_reader = reader.read_joints(0)?;
    let joint_data: Vec<[u16; 4]> = joints_reader.into_u16().collect();
    let weights_reader = reader.read_weights(0)?;
    let weight_data: Vec<[f32; 4]> = weights_reader.into_f32().collect();
    if joint_data.len() != positions.len() || weight_data.len() != positions.len() {
        return None;
    }
    let indices: Vec<u32> = reader
        .read_indices()
        .map(|i| i.into_u32().collect())
        .unwrap_or_else(|| (0..positions.len() as u32).collect());
    // El glTF puede traer TANGENT: se respeta (misma convención que MikkTSpace).
    let tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(|t| t.collect());

    let mut vertices = Vec::with_capacity(positions.len());
    for i in 0..positions.len() {
        let j = joint_data.get(i).copied().unwrap_or([0, 0, 0, 0]);
        let (j0, j1, j2, j3) = (j[0] as u32, j[1] as u32, j[2] as u32, j[3] as u32);
        let w = weight_data.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]);
        let (w0, w1, w2, w3) = (w[0], w[1], w[2], w[3]);
        let sum = w0 + w1 + w2 + w3;
        let (w0, w1, w2, w3) = if sum > 1e-6 {
            (w0 / sum, w1 / sum, w2 / sum, w3 / sum)
        } else {
            (1.0, 0.0, 0.0, 0.0)
        };
        vertices.push(SkinnedVertex {
            position: positions[i],
            normal: normals[i],
            uv: uvs[i],
            tangent: tangents
                .as_ref()
                .and_then(|t| t.get(i).copied())
                .unwrap_or(crate::engine3d::mesh::MISSING_TANGENT),
            joints: [j0, j1, j2, j3],
            weights: [w0, w1, w2, w3],
        });
    }
    crate::engine3d::mesh::generate_tangents_skinned(&mut vertices, &indices);

    let (rgba, width, height) = gltf_texture_rgba(primitive, material_albedos);

    Some(SkinnedMeshData {
        vertices,
        indices,
        rgba,
        width,
        height,
    })
}

/// Malla sin JOINTS_0 (ojos, pestañas, dientes…) anclada 100 % al joint ancestro más cercano.
pub fn read_gltf_rigid_primitive(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    material_albedos: &HashMap<usize, gltf::image::Data>,
    joint_ui: u32,
) -> Option<SkinnedMeshData> {
    let reader = primitive.reader(|buf| Some(&buffers[buf.index()]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    if positions.is_empty() {
        return None;
    }
    let normals: Vec<[f32; 3]> = reader
        .read_normals()
        .map(|n| n.collect())
        .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
    let uvs: Vec<[f32; 2]> = reader
        .read_tex_coords(0)
        .map(|tc| tc.into_f32().collect())
        .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);
    let indices: Vec<u32> = reader
        .read_indices()
        .map(|i| i.into_u32().collect())
        .unwrap_or_else(|| (0..positions.len() as u32).collect());
    // El glTF puede traer TANGENT: se respeta (misma convención que MikkTSpace).
    let tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(|t| t.collect());
    let mut vertices: Vec<SkinnedVertex> = positions
        .into_iter()
        .enumerate()
        .map(|(i, position)| SkinnedVertex {
            position,
            normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
            uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            tangent: tangents
                .as_ref()
                .and_then(|t| t.get(i).copied())
                .unwrap_or(crate::engine3d::mesh::MISSING_TANGENT),
            joints: [joint_ui, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        })
        .collect();
    crate::engine3d::mesh::generate_tangents_skinned(&mut vertices, &indices);
    let (rgba, width, height) = gltf_texture_rgba(primitive, material_albedos);
    Some(SkinnedMeshData {
        vertices,
        indices,
        rgba,
        width,
        height,
    })
}

/// Hornea la transform del nodo mesh en vértices, normales e IBM (espacio escena = joints + paleta Khronos).
pub fn bake_gltf_mesh_bind_world(part: &mut SkinnedMeshPart) {
    let bind = part.mesh_bind_world;
    if bind == Mat4::IDENTITY {
        return;
    }
    let inv_bind = bind.inverse();
    transform_skinned_vertices(&mut part.mesh.vertices, bind);
    for ibm in part.inverse_bind.iter_mut() {
        *ibm = (Mat4::from_cols_array_2d(ibm) * inv_bind).to_cols_array_2d();
    }
    part.mesh_bind_world = Mat4::IDENTITY;
}
