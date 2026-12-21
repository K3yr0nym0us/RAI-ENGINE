use super::super::*;
use super::graph::compute_gltf_joint_worlds;
use super::ibm::{gltf_bind_globals_from_ibm, gltf_ibm_is_populated};

/// Endereza rigs IBM-only cuyo AABB no tiene Y como eje principal (p. ej. GLB 4K acostado).
pub fn apply_editor_upright_ibm_skinned(
    parts: &mut [SkinnedMeshPart],
    default_ibm: &mut [[[f32; 4]; 4]],
    bind_local: &[Mat4],
    joint_names: &[String],
) -> bool {
    let Some((min, max)) = gltf_skinned_parts_bounds(parts) else {
        return false;
    };
    let span = Vec3::from_array(max) - Vec3::from_array(min);
    let max_axis = span.x.max(span.y).max(span.z);
    if max_axis < 1e-4 || span.y >= max_axis * 0.82 {
        return false;
    }
    let ibm_globals = gltf_bind_globals_from_ibm(default_ibm, bind_local, bind_local);
    let joint_positions: Vec<Vec3> = ibm_globals
        .iter()
        .map(|m| m.transform_point3(Vec3::ZERO))
        .collect();
    let points = gltf_skinned_sample_points(parts);
    let upright =
        upright_quat_from_bind_joints(joint_names, &joint_positions).unwrap_or_else(|| {
            crate::engine3d::config_3d::mesh_3d::upright_quat_from_vertices_bounds(
                min, max, &points,
            )
        });
    if upright.w.abs() > 0.9999 && upright.x.abs() < 1e-4 && upright.y.abs() < 1e-4 {
        return false;
    }
    let norm = Mat4::from_quat(upright);
    let inv_norm = norm.inverse();
    for part in parts.iter_mut() {
        apply_normalize_to_skinned_vertices(&mut part.mesh.vertices, norm);
        for ibm in part.inverse_bind.iter_mut() {
            let m = Mat4::from_cols_array_2d(ibm);
            *ibm = (m * inv_norm).to_cols_array_2d();
        }
    }
    for ibm in default_ibm.iter_mut() {
        if gltf_ibm_is_populated(ibm) {
            let m = Mat4::from_cols_array_2d(ibm);
            *ibm = (m * inv_norm).to_cols_array_2d();
        }
    }
    true
}

/// Omite props/armas rígidas emparentadas al personaje (KSVR, kits sin skin, etc.).
pub fn should_skip_gltf_rigid_mesh(
    mesh_name: &str,
    skinned_part_count: usize,
    rigid_candidate_count: usize,
) -> bool {
    let n = mesh_name.to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "ksvr",
        "gun",
        "weapon",
        "rifle",
        "pistol",
        "firearm",
        "barrel",
        "trigger",
        "stockframe",
        "stockback",
        "stockthing",
        "stockbutton",
        "mag_low",
        "_mag",
        "muzzle",
        "silencer",
        "topgun",
        "bottomgun",
        "frontgrip",
        "frontsight",
        "backsight",
        "siderail",
        "toprail",
    ];
    if KEYWORDS.iter().any(|k| n.contains(k)) {
        return true;
    }
    // Kit de muchas piezas sin nombre (Object_N) + pocos skins de personaje.
    if skinned_part_count <= 5
        && rigid_candidate_count >= 12
        && (n.starts_with("object_") || n.is_empty())
    {
        return true;
    }
    false
}

pub const EDITOR_IBM_SKINNED_TARGET_EXTENT: f32 = 1.8;

pub const EDITOR_IBM_SKINNED_MAX_Y: f32 = 2.2;

/// Escala mallas IBM-only demasiado altas (~2.7 m) a ~1.8 m en editor.
/// También ajusta IBM: `IBM' = IBM × inverse(norm)` para que malla y skinning compartan espacio.
pub fn editor_normalize_oversized_ibm_skinned(
    parts: &mut [SkinnedMeshPart],
    skinned_only: usize,
) -> bool {
    let n = skinned_only.min(parts.len());
    if n == 0 {
        return false;
    }
    let Some((min, max)) = gltf_skinned_parts_bounds(&parts[..n]) else {
        return false;
    };
    let span = Vec3::from_array(max) - Vec3::from_array(min);
    let y_span = span.y;
    if y_span <= EDITOR_IBM_SKINNED_MAX_Y && span.length() <= 5.0 {
        return false;
    }
    let extent = y_span.max(span.length()).max(1e-4);
    let scale = EDITOR_IBM_SKINNED_TARGET_EXTENT / extent;
    let center = (Vec3::from_array(min) + Vec3::from_array(max)) * 0.5;
    let norm = Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_translation(-center);
    let inv_norm = norm.inverse();
    for part in parts.iter_mut().take(n) {
        apply_normalize_to_skinned_vertices(&mut part.mesh.vertices, norm);
        for ibm in part.inverse_bind.iter_mut() {
            let m = Mat4::from_cols_array_2d(ibm);
            *ibm = (m * inv_norm).to_cols_array_2d();
        }
    }
    true
}

pub fn gltf_skinned_parts_bounds(parts: &[SkinnedMeshPart]) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for part in parts {
        let Some((pmin, pmax)) = skinned_mesh_bounds(&part.mesh.vertices) else {
            continue;
        };
        any = true;
        for i in 0..3 {
            min[i] = min[i].min(pmin[i]);
            max[i] = max[i].max(pmax[i]);
        }
    }
    any.then_some((min, max))
}

pub fn gltf_skinned_sample_points(parts: &[SkinnedMeshPart]) -> Vec<Vec3> {
    parts
        .iter()
        .flat_map(|part| {
            part.mesh
                .vertices
                .iter()
                .map(|v| Vec3::from_array(v.position))
        })
        .collect()
}

pub fn find_joint_index_by_name(joint_names: &[String], needles: &[&str]) -> Option<usize> {
    for needle in needles {
        let needle = needle.to_ascii_lowercase();
        if let Some(ix) = joint_names
            .iter()
            .position(|name| name.to_ascii_lowercase().contains(&needle))
        {
            return Some(ix);
        }
    }
    None
}

pub fn bind_joint_world_positions(
    joint_gltf_nodes: &[usize],
    bind_local: &[Mat4],
    scene_parents: &HashMap<usize, usize>,
    bind_node_local: &HashMap<usize, Mat4>,
) -> Vec<Vec3> {
    compute_gltf_joint_worlds(joint_gltf_nodes, bind_local, scene_parents, bind_node_local)
        .into_iter()
        .map(|m| m.transform_point3(Vec3::ZERO))
        .collect()
}

pub fn upright_quat_from_bind_joints(joint_names: &[String], positions: &[Vec3]) -> Option<Quat> {
    if positions.is_empty() {
        return None;
    }
    let mut up = if let (Some(hip), Some(head)) = (
        find_joint_index_by_name(joint_names, &["hips", "pelvis", "root"]),
        find_joint_index_by_name(joint_names, &["head"]),
    ) {
        positions[head] - positions[hip]
    } else {
        let (min_i, max_i) =
            positions
                .iter()
                .enumerate()
                .fold((0usize, 0usize), |(min_i, max_i), (i, p)| {
                    let min_i = if p.y < positions[min_i].y { i } else { min_i };
                    let max_i = if p.y > positions[max_i].y { i } else { max_i };
                    (min_i, max_i)
                });
        positions[max_i] - positions[min_i]
    };
    if up.length_squared() < 1e-8 {
        return None;
    }
    up = up.normalize();
    if up.y > 0.999 {
        return Some(Quat::IDENTITY);
    }
    Some(Quat::from_rotation_arc(up, Vec3::Y))
}

pub fn upright_quat_for_gltf_play_character(
    parts: &[SkinnedMeshPart],
    joint_names: &[String],
    joint_gltf_nodes: &[usize],
    bind_local: &[Mat4],
    scene_parents: &HashMap<usize, usize>,
    bind_node_local: &HashMap<usize, Mat4>,
) -> Option<Quat> {
    let joint_positions =
        bind_joint_world_positions(joint_gltf_nodes, bind_local, scene_parents, bind_node_local);
    if let Some(upright) = upright_quat_from_bind_joints(joint_names, &joint_positions) {
        return Some(upright);
    }
    let (min, max) = gltf_skinned_parts_bounds(parts)?;
    let points = gltf_skinned_sample_points(parts);
    let upright =
        crate::engine3d::config_3d::mesh_3d::upright_quat_from_vertices_bounds(min, max, &points);
    Some(upright)
}

/// Altura y centro en espacio enderezado (malla + esqueleto) para escalar al jugador FP.
pub fn gltf_play_bind_height_and_center(
    parts: &[SkinnedMeshPart],
    joint_positions: &[Vec3],
    upright: Quat,
) -> Option<(f32, Vec3)> {
    let up_mat = Mat4::from_quat(upright);
    let mut min_u = Vec3::splat(f32::MAX);
    let mut max_u = Vec3::splat(f32::MIN);
    let mut count = 0usize;
    for p in joint_positions {
        let pu = up_mat.transform_point3(*p);
        min_u = min_u.min(pu);
        max_u = max_u.max(pu);
        count += 1;
    }
    for part in parts {
        for v in &part.mesh.vertices {
            let pu = up_mat.transform_point3(Vec3::from_array(v.position));
            min_u = min_u.min(pu);
            max_u = max_u.max(pu);
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let height = (max_u.y - min_u.y).max(1e-5);
    let center = (min_u + max_u) * 0.5;
    Some((height, center))
}
