use super::super::*;
use super::graph::{
    compute_gltf_joint_worlds, gltf_skin_joint_node_indices, world_matrix_for_gltf_node_index,
};

pub fn part_inverse_bind_for_gltf_skin(
    skin: &gltf::Skin,
    buffers: &[gltf::buffer::Data],
    node_to_unified: &HashMap<usize, usize>,
    joint_count: usize,
    _mesh_bind_world: Mat4,
    doc: &gltf::Document,
    scene_parents: &HashMap<usize, usize>,
) -> (Vec<[[f32; 4]; 4]>, u32) {
    let mut ibm = vec![[[0.0; 4]; 4]; joint_count];
    let skin_joint_nodes = gltf_skin_joint_node_indices(skin);
    let skin_reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
    let mut ibm_fallback = 0u32;
    if let Some(iter) = skin_reader.read_inverse_bind_matrices() {
        for (si, m) in iter.enumerate() {
            let Some(&node_ix) = skin_joint_nodes.get(si) else {
                continue;
            };
            let Some(&ui) = node_to_unified.get(&node_ix) else {
                continue;
            };
            ibm[ui] = m;
        }
    }
    for &node_ix in &skin_joint_nodes {
        let Some(&ui) = node_to_unified.get(&node_ix) else {
            continue;
        };
        if ibm[ui] == [[0.0; 4]; 4] {
            let joint_world = world_matrix_for_gltf_node_index(doc, scene_parents, node_ix);
            ibm[ui] = joint_world.inverse().to_cols_array_2d();
            ibm_fallback += 1;
        }
    }
    (ibm, ibm_fallback)
}

/// Inversa segura de IBM (evita NaN con matrices cero; no filtra por determinante).
pub fn mat4_from_ibm_inverse(ibm: &[[f32; 4]; 4]) -> Option<Mat4> {
    if ibm.iter().flatten().all(|&c| c == 0.0) {
        return None;
    }
    let m = Mat4::from_cols_array_2d(ibm);
    if !m.to_cols_array().iter().all(|v| v.is_finite()) {
        return None;
    }
    let inv = m.inverse();
    if !inv.to_cols_array().iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(inv)
}

pub fn gltf_ibm_is_populated(ibm: &[[f32; 4]; 4]) -> bool {
    !ibm.iter().flatten().all(|&c| c == 0.0)
}

/// Fusiona IBM por hueso unificado desde todas las piezas skinned (varios `skin` en un GLB).
pub fn merge_gltf_unified_inverse_bind(
    parts: &[SkinnedMeshPart],
    joint_count: usize,
) -> (Vec<[[f32; 4]; 4]>, usize) {
    let empty = [[0.0f32; 4]; 4];
    let mut merged = vec![empty; joint_count];
    let mut gaps_filled = 0usize;
    for (pi, part) in parts.iter().enumerate() {
        for (ji, merged_ibm) in merged.iter_mut().enumerate().take(part.inverse_bind.len()) {
            let src = &part.inverse_bind[ji];
            if !gltf_ibm_is_populated(src) {
                continue;
            }
            if !gltf_ibm_is_populated(merged_ibm) {
                *merged_ibm = *src;
                if pi > 0 {
                    gaps_filled += 1;
                }
            }
        }
    }
    (merged, gaps_filled)
}

/// Rellena huecos de IBM por pieza (p. ej. Head en skin del cuerpo) sin pisar la IBM propia del skin.
pub fn fill_gltf_part_inverse_bind_gaps(parts: &mut [SkinnedMeshPart], unified: &[[[f32; 4]; 4]]) {
    for part in parts.iter_mut() {
        for (ji, part_ibm) in part.inverse_bind.iter_mut().enumerate().take(unified.len()) {
            if !gltf_ibm_is_populated(part_ibm) && gltf_ibm_is_populated(&unified[ji]) {
                *part_ibm = unified[ji];
            }
        }
    }
}

/// global[j] = inverse(IBM[j]) × (local[j] × inverse(bind_local[j]))
pub fn gltf_bind_globals_from_ibm(
    inverse_bind: &[[[f32; 4]; 4]],
    bind_local: &[Mat4],
    locals: &[Mat4],
) -> Vec<Mat4> {
    let n = locals.len().min(bind_local.len()).min(inverse_bind.len());
    (0..n)
        .map(|ji| {
            let rel = locals[ji] * bind_local[ji].inverse();
            mat4_from_ibm_inverse(&inverse_bind[ji])
                .map(|bind_global| bind_global * rel)
                .unwrap_or(Mat4::IDENTITY)
        })
        .collect()
}

/// Globals de bind para paleta GPU (IBM por pieza si `bind_pose_from_ibm`).
pub fn gltf_skinned_part_globals_for_palette(
    asset: &ModelAsset,
    part: &SkinnedMeshPart,
    locals: &[Mat4],
) -> Vec<Mat4> {
    let joint_count = asset
        .joint_parents
        .len()
        .min(MAX_JOINTS)
        .min(asset.bind_local.len())
        .min(locals.len());
    if asset.bind_pose_from_ibm && !asset.joint_gltf_nodes.is_empty() {
        return gltf_bind_globals_from_ibm(
            &part.inverse_bind,
            &asset.bind_local[..joint_count],
            &locals[..joint_count],
        );
    }
    compute_gltf_joint_worlds(
        &asset.joint_gltf_nodes[..joint_count.min(asset.joint_gltf_nodes.len())],
        &locals[..joint_count],
        &asset.gltf_scene_parents,
        &asset.gltf_bind_node_local,
    )
}

pub fn skinned_mesh_extent(vertices: &[SkinnedVertex]) -> f32 {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for v in vertices {
        if !v.position.iter().all(|c| c.is_finite()) {
            continue;
        }
        any = true;
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    if any {
        (Vec3::from_array(max) - Vec3::from_array(min)).length()
    } else {
        0.0
    }
}

pub fn skeleton_extent_from_globals(globals: &[Mat4]) -> f32 {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for g in globals {
        let p = g.transform_point3(Vec3::ZERO);
        if !p.is_finite() {
            continue;
        }
        any = true;
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    if any {
        (Vec3::from_array(max) - Vec3::from_array(min)).length()
    } else {
        0.0
    }
}

/// Estadísticas de jerarquía vs IBM para detectar rigs con bind pose en IBM.
pub fn skin_bind_hierarchy_ibm_stats(
    hierarchy_globals: &[Mat4],
    inverse_bind: &[[[f32; 4]; 4]],
) -> (usize, usize, f32) {
    let joint_count = hierarchy_globals.len().min(inverse_bind.len());
    let mut mismatch = 0usize;
    let mut ibm_pos = 0usize;
    for ji in 0..joint_count {
        let engine_t = hierarchy_globals[ji].transform_point3(Vec3::ZERO);
        let Some(ibm_inv) = mat4_from_ibm_inverse(&inverse_bind[ji]) else {
            continue;
        };
        let ibm_t = ibm_inv.transform_point3(Vec3::ZERO);
        if ibm_t.length() > 1e-2 {
            ibm_pos += 1;
        }
        if engine_t.length() < 1e-3 && ibm_t.length() > 1e-2 {
            mismatch += 1;
        }
    }
    let skel_span = skeleton_extent_from_globals(hierarchy_globals);
    (mismatch, ibm_pos, skel_span)
}

/// Detecta rigs FBX→GLB donde la bind pose vive en IBM y los nodos tienen TRS≈identidad.
pub fn detect_bind_pose_from_ibm(
    hierarchy_globals: &[Mat4],
    inverse_bind: &[[[f32; 4]; 4]],
    mesh_vertices: &[SkinnedVertex],
) -> bool {
    let joint_count = hierarchy_globals.len().min(inverse_bind.len());
    if joint_count == 0 {
        return false;
    }

    let mesh_span = skinned_mesh_extent(mesh_vertices);
    let (mismatch, ibm_pos, skel_span) =
        skin_bind_hierarchy_ibm_stats(hierarchy_globals, inverse_bind);

    if skel_span < 0.001 && mesh_span > 0.1 {
        return true;
    }

    if ibm_pos == 0 {
        return false;
    }

    if mismatch >= 20 && mismatch * 2 >= ibm_pos {
        return true;
    }

    if mismatch * 2 >= joint_count {
        return true;
    }

    // Partially collapsed hierarchies: enough joints sit at the origin that
    // the node-rest skeleton cannot be a usable bind frame even when fewer
    // than half of all joints are collapsed (e.g. rigs with helper/prop joints
    // keeping their node translations). Non-collapsed posed stances (FBX /
    // Sketchfab) have mismatch == 0 here and stay on the hierarchy path, where
    // node-rest and animation locals share one space.
    if mismatch >= 8 && mismatch * 3 >= joint_count {
        return true;
    }

    false
}
