//! Bounds de play character, forward en XZ y normalización de vértices.

use super::*;

pub fn model_asset_bind_pose_bounds(asset: &ModelAsset) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for part in &asset.parts {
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

pub fn apply_normalize_to_skinned_vertices(vertices: &mut [SkinnedVertex], norm: Mat4) {
    transform_skinned_vertices(vertices, norm);
}

pub fn transform_skinned_vertices(vertices: &mut [SkinnedVertex], transform: Mat4) {
    let normal_xform = transform.inverse().transpose();
    let tangent_xform = glam::Mat3::from_mat4(transform);
    for v in vertices.iter_mut() {
        v.position = transform
            .transform_point3(Vec3::from_array(v.position))
            .to_array();
        let n = normal_xform
            .transform_vector3(Vec3::from_array(v.normal))
            .normalize_or_zero();
        if n.length_squared() > 1e-8 {
            v.normal = n.to_array();
        }
        // La tangente es una dirección de la superficie: se transforma con la
        // parte lineal, no con la inversa traspuesta. La handedness no cambia.
        let t = (tangent_xform * Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]]))
            .normalize_or_zero();
        if t.length_squared() > 1e-8 {
            v.tangent = [t.x, t.y, t.z, v.tangent[3]];
        }
    }
}

pub fn skinned_vertex_position(palette: &[Mat4], vertex: &SkinnedVertex) -> Vec3 {
    let pos = Vec4::new(
        vertex.position[0],
        vertex.position[1],
        vertex.position[2],
        1.0,
    );
    let mut out = Vec4::ZERO;
    for slot in 0..4 {
        let w = vertex.weights[slot];
        if w <= 1e-8 {
            continue;
        }
        let ji = vertex.joints[slot] as usize;
        if ji >= palette.len() {
            continue;
        }
        out += palette[ji] * pos * w;
    }
    out.truncate()
}

/// AABB del bind pose skinned tal como lo dibuja la paleta (`mesh_normalize` incluido).
pub fn skinned_bind_pose_bounds(
    parts: &[SkinnedMeshPart],
    globals: &[Mat4],
    mesh_normalize: Mat4,
) -> Option<([f32; 3], [f32; 3])> {
    let inv_norm = mesh_normalize.inverse();
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    for part in parts {
        let palette_len = globals.len().max(part.inverse_bind.len());
        let mut palette = vec![Mat4::IDENTITY; palette_len];
        for (ji, global) in globals.iter().enumerate().take(part.inverse_bind.len()) {
            let g2b = Mat4::from_cols_array_2d(&part.inverse_bind[ji]);
            palette[ji] = mesh_normalize * *global * g2b * inv_norm;
        }
        for vertex in &part.mesh.vertices {
            let p = skinned_vertex_position(&palette, vertex);
            min = min.min(p);
            max = max.max(p);
            any = true;
        }
    }
    any.then_some(([min.x, min.y, min.z], [max.x, max.y, max.z]))
}

/// Escala bind poses de jerarquía (no IBM) demasiado grandes para el editor.
/// Devuelve `mesh_normalize` (identidad si el tamaño ya es métrico).
///
/// Pivote en los pies (min Y = 0) y centrado en X/Z, igual que
/// `normalize_prims_height_feet_pivot`: el jugador y la caché estática asumen
/// `Transform.position` = pies cuando `local_min[1] ≈ 0`.
pub fn editor_bind_pose_normalize(parts: &[SkinnedMeshPart], globals: &[Mat4]) -> Mat4 {
    let Some((min, max)) = skinned_bind_pose_bounds(parts, globals, Mat4::IDENTITY) else {
        return Mat4::IDENTITY;
    };
    let span = Vec3::from_array(max) - Vec3::from_array(min);
    if span.y <= EDITOR_IBM_SKINNED_MAX_Y && span.length() <= 5.0 {
        return Mat4::IDENTITY;
    }
    let extent = span.y.max(span.length()).max(1e-4);
    let scale = EDITOR_IBM_SKINNED_TARGET_EXTENT / extent;
    let offset = [-(min[0] + max[0]) * 0.5, -min[1], -(min[2] + max[2]) * 0.5];
    Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_translation(Vec3::from_array(offset))
}

/// AABB en bind pose deformado (glTF skinned), espacio local de entidad.
pub fn gltf_play_skinned_bind_pose_aabb(asset: &ModelAsset) -> Option<([f32; 3], [f32; 3])> {
    let joint_count = asset
        .bind_local
        .len()
        .min(MAX_JOINTS)
        .min(asset.joint_gltf_nodes.len());
    if joint_count == 0 {
        return None;
    }
    let locals = &asset.bind_local[..joint_count];
    let inv_norm = asset.mesh_normalize.inverse();
    let mut min_p = Vec3::splat(f32::MAX);
    let mut max_p = Vec3::splat(f32::MIN);
    let mut any = false;
    for part in &asset.parts {
        let global = gltf_skinned_part_globals_for_palette(asset, part, locals);
        let mut palette = vec![Mat4::IDENTITY; MAX_JOINTS];
        for ji in 0..joint_count.min(global.len()) {
            let g2b = Mat4::from_cols_array_2d(&part.inverse_bind[ji]);
            palette[ji] = asset.mesh_normalize * global[ji] * g2b * inv_norm;
        }
        for vertex in &part.mesh.vertices {
            let p = skinned_vertex_position(&palette, vertex);
            min_p = min_p.min(p);
            max_p = max_p.max(p);
            any = true;
        }
    }
    any.then_some(([min_p.x, min_p.y, min_p.z], [max_p.x, max_p.y, max_p.z]))
}

/// Centro del AABB en bind pose (jerarquía glTF, rigs con TRS en nodos).
pub fn gltf_play_bind_pose_aabb_center(
    parts: &[SkinnedMeshPart],
    joint_gltf_nodes: &[usize],
    bind_local: &[Mat4],
    scene_parents: &HashMap<usize, usize>,
    bind_node_local: &HashMap<usize, Mat4>,
    mesh_normalize: Mat4,
) -> Option<Vec3> {
    let joint_count = bind_local.len().min(MAX_JOINTS).min(joint_gltf_nodes.len());
    if joint_count == 0 {
        return None;
    }
    let global = compute_gltf_joint_worlds(
        &joint_gltf_nodes[..joint_count],
        bind_local,
        scene_parents,
        bind_node_local,
    );
    let inv_norm = mesh_normalize.inverse();
    let mut min_p = Vec3::splat(f32::MAX);
    let mut max_p = Vec3::splat(f32::MIN);
    let mut any = false;
    for part in parts {
        let mut palette = vec![Mat4::IDENTITY; MAX_JOINTS];
        for ji in 0..joint_count {
            let g2b = Mat4::from_cols_array_2d(&part.inverse_bind[ji]);
            palette[ji] = mesh_normalize * global[ji] * g2b * inv_norm;
        }
        for vertex in &part.mesh.vertices {
            let p = skinned_vertex_position(&palette, vertex);
            min_p = min_p.min(p);
            max_p = max_p.max(p);
            any = true;
        }
    }
    any.then_some((min_p + max_p) * 0.5)
}

/// AABB del jugador: bind pose skinned o vértices en reposo.
pub fn model_asset_play_character_visual_bounds(
    asset: &ModelAsset,
) -> Option<([f32; 3], [f32; 3])> {
    if !asset.joint_gltf_nodes.is_empty()
        && !asset.bind_local.is_empty()
        && let Some(bounds) = gltf_play_skinned_bind_pose_aabb(asset)
    {
        return Some(bounds);
    }
    model_asset_bind_pose_bounds(asset)
}

pub fn skinned_mesh_bounds(vertices: &[SkinnedVertex]) -> Option<([f32; 3], [f32; 3])> {
    if vertices.is_empty() {
        return None;
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices.iter() {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    Some((min, max))
}

// ── Orientación jugador FP (glTF/GLB) ────────────────────────────────────────

pub fn torso_vertex_indices(vertices: &[crate::engine3d::mesh::Vertex]) -> Vec<usize> {
    if vertices.is_empty() {
        return Vec::new();
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for v in vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    let h = (max[1] - min[1]).max(1e-5);
    let w = (max[0] - min[0]).max(1e-5);
    let cx = (min[0] + max[0]) * 0.5;
    let y_lo = min[1] + 0.18 * h;
    let y_hi = min[1] + 0.72 * h;
    let x_half = 0.42 * w;
    vertices
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            let p = &v.position;
            p[1] >= y_lo && p[1] <= y_hi && (p[0] - cx).abs() <= x_half
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn estimate_forward_from_normals(vertices: &[crate::engine3d::mesh::Vertex]) -> glam::Vec2 {
    let mut sum = glam::Vec2::ZERO;
    for v in vertices {
        let n = glam::Vec2::new(v.normal[0], v.normal[2]);
        let len = n.length();
        if len > 1e-5 {
            sum += n / len;
        }
    }
    if sum.length_squared() < 1e-6 {
        glam::Vec2::new(0.0, 1.0)
    } else {
        sum.normalize()
    }
}

pub fn estimate_forward_torso(vertices: &[crate::engine3d::mesh::Vertex]) -> glam::Vec2 {
    if vertices.is_empty() {
        return glam::Vec2::new(0.0, 1.0);
    }
    let torso_ix = torso_vertex_indices(vertices);
    let positions: Vec<[f32; 3]> = if torso_ix.len() >= 64 {
        torso_ix.iter().map(|&i| vertices[i].position).collect()
    } else {
        vertices.iter().map(|v| v.position).collect()
    };
    crate::engine3d::config_3d::mesh_3d::estimate_forward_xz_from_positions(&positions)
}

pub fn find_hips_joint_index(asset: &ModelAsset) -> Option<usize> {
    asset
        .joint_names
        .iter()
        .position(|n| n.to_ascii_lowercase().contains("hips"))
}

pub fn skinned_forward_core_vertices(asset: &ModelAsset) -> Vec<crate::engine3d::mesh::Vertex> {
    use crate::engine3d::mesh::Vertex;
    let mut verts: Vec<Vertex> = asset
        .parts
        .iter()
        .filter(|p| part_counts_for_play_forward(&p.name))
        .flat_map(|p| &p.mesh.vertices)
        .map(|v| Vertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
        })
        .collect();
    if verts.len() < 64 {
        verts = asset
            .parts
            .iter()
            .flat_map(|p| &p.mesh.vertices)
            .map(|v| Vertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                tangent: v.tangent,
            })
            .collect();
    }
    verts
}

pub fn estimate_skinned_forward_from_vertices(asset: &ModelAsset) -> glam::Vec2 {
    let verts = skinned_forward_core_vertices(asset);
    if verts.is_empty() {
        return asset.facing_forward_xz;
    }
    let est_pos = crate::engine3d::config_3d::mesh_3d::estimate_mesh_forward_xz(&verts);
    let est_norm = estimate_forward_from_normals(&verts);
    if asset.facing_forward_xz.dot(est_norm).abs() >= asset.facing_forward_xz.dot(est_pos).abs() {
        est_norm
    } else {
        est_pos
    }
}

pub fn estimate_skinned_forward_torso(asset: &ModelAsset) -> glam::Vec2 {
    let verts = skinned_forward_core_vertices(asset);
    if verts.is_empty() {
        return asset.facing_forward_xz;
    }
    estimate_forward_torso(&verts)
}

pub fn needs_skinned_forward_correction(asset: &ModelAsset) -> bool {
    let Some(hi) = find_hips_joint_index(asset) else {
        return false;
    };
    let (_, rot, _) = asset.bind_local[hi].to_scale_rotation_translation();
    let (bone_yaw, _, _) = rot.to_euler(glam::EulerRot::YXZ);
    bone_yaw.abs() >= 0.35
}

/// Compensa yaw del hueso raíz (los rigs de terceros suelen traer ~±90° en bind).
pub fn apply_hips_bind_yaw_to_forward(fwd: glam::Vec2, asset: &ModelAsset) -> glam::Vec2 {
    let Some(hi) = find_hips_joint_index(asset) else {
        return fwd;
    };
    let (_, rot, _) = asset.bind_local[hi].to_scale_rotation_translation();
    let (bone_yaw, _, _) = rot.to_euler(glam::EulerRot::YXZ);
    if bone_yaw.abs() < 0.35 {
        return fwd;
    }
    let (s, c) = (-bone_yaw).sin_cos();
    let fx = fwd.x;
    let fz = fwd.y;
    glam::Vec2::new(fx * c - fz * s, fx * s + fz * c).normalize_or_zero()
}

pub fn part_counts_for_play_forward(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.is_empty() {
        return true;
    }
    const SKIP: &[&str] = &[
        "hair",
        "gun",
        "weapon",
        "boost",
        "cape",
        "wing",
        "shield",
        "backpack",
        "acc",
        "accessory",
        "prop",
    ];
    !SKIP.iter().any(|s| n.contains(s))
}

pub fn display_forward_xz(asset: &ModelAsset) -> glam::Vec2 {
    let fwd = estimate_skinned_forward_torso(asset);
    apply_hips_bind_yaw_to_forward(fwd, asset)
}

/// Forward del jugador FP para asset skinned **glTF/GLB** (tras `try_bind`).
pub fn resolve_gltf_play_character_forward_xz(asset: &ModelAsset) -> glam::Vec2 {
    if needs_skinned_forward_correction(asset) {
        return display_forward_xz(asset);
    }
    let meta = asset.facing_forward_xz;
    let est_pos = {
        let verts = skinned_forward_core_vertices(asset);
        if verts.is_empty() {
            meta
        } else {
            crate::engine3d::config_3d::mesh_3d::estimate_mesh_forward_xz(&verts)
        }
    };
    let est_torso = estimate_skinned_forward_torso(asset);
    if est_pos.dot(est_torso) < -0.5 {
        return crate::engine3d::config_3d::mesh_3d::resolve_mesh_forward_xz(meta, est_torso);
    }
    let est = estimate_skinned_forward_from_vertices(asset);
    crate::engine3d::config_3d::mesh_3d::resolve_mesh_forward_xz(meta, est)
}

/// Forward del jugador FP para asset skinned **FBX** (tras `try_bind`).
pub fn resolve_fbx_play_character_forward_xz(asset: &ModelAsset) -> glam::Vec2 {
    if needs_skinned_forward_correction(asset) {
        return display_forward_xz(asset);
    }
    let meta = asset.facing_forward_xz;
    let est_pos = {
        let verts = skinned_forward_core_vertices(asset);
        if verts.is_empty() {
            meta
        } else {
            crate::engine3d::config_3d::mesh_3d::estimate_mesh_forward_xz(&verts)
        }
    };
    let est_torso = estimate_skinned_forward_torso(asset);
    if est_pos.dot(est_torso) < -0.5 {
        return crate::engine3d::config_3d::fbx_facing::resolve_fbx_forward_xz(meta, est_torso);
    }
    let est = estimate_skinned_forward_from_vertices(asset);
    crate::engine3d::config_3d::fbx_facing::resolve_fbx_forward_xz(meta, est)
}

#[cfg(test)]
mod bind_pose_normalize_tests {
    use super::*;

    fn unit_part(max: Vec3) -> SkinnedMeshPart {
        let vertices = vec![
            SkinnedVertex {
                position: Vec3::ZERO.to_array(),
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
            SkinnedVertex {
                position: max.to_array(),
                normal: [0.0, 1.0, 0.0],
                uv: [1.0, 1.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            },
        ];
        SkinnedMeshPart {
            name: "body".to_string(),
            material_index: 0,
            mesh: SkinnedMeshData {
                vertices,
                indices: vec![0, 1, 0],
                rgba: Vec::new(),
                width: 0,
                height: 0,
            },
            mesh_bind_world: Mat4::IDENTITY,
            inverse_bind: vec![Mat4::IDENTITY.to_cols_array_2d()],
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            emissive_factor: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            alpha_mode: 0,
            alpha_cutoff: 0.5,
        }
    }

    #[test]
    fn oversized_bind_pose_is_scaled_to_editor_extent() {
        let parts = vec![unit_part(Vec3::new(6.0, 16.0, 4.0))];
        let norm = editor_bind_pose_normalize(&parts, &[Mat4::IDENTITY]);
        assert_ne!(norm, Mat4::IDENTITY);
        let top = norm.transform_point3(Vec3::new(6.0, 16.0, 4.0));
        let bottom = norm.transform_point3(Vec3::ZERO);
        let height = top.y - bottom.y;
        assert!(height <= EDITOR_IBM_SKINNED_MAX_Y, "height = {height}");
        assert!(height > 1.0, "height = {height}");
        // Pivote en los pies: el mínimo queda en Y=0 y X/Z centrados.
        assert!(bottom.y.abs() < 1e-5, "pies y = {}", bottom.y);
        assert!(
            (top.x + bottom.x).abs() < 1e-5,
            "centro X = {}",
            (top.x + bottom.x) * 0.5
        );
        assert!(
            (top.z + bottom.z).abs() < 1e-5,
            "centro Z = {}",
            (top.z + bottom.z) * 0.5
        );
    }

    #[test]
    fn metric_bind_pose_keeps_identity() {
        let parts = vec![unit_part(Vec3::new(0.4, 1.75, 0.3))];
        let norm = editor_bind_pose_normalize(&parts, &[Mat4::IDENTITY]);
        assert_eq!(norm, Mat4::IDENTITY);
    }

    #[test]
    fn skinned_vertex_identity_palette_preserves_bind_and_rotation_moves_rigidly() {
        // Vértice rígido de pelo (100 % joint de cabeza) + vértice suave
        // (cabeza/cuello): con paleta identidad ambos quedan en su bind pose
        // (paridad ghost↔colocado en bind); rotando solo la cabeza, el rígido
        // se mueve como bloque con ella (sin colapsar hacia el cráneo) y el
        // suave interpola entre ambos joints.
        let rigid_hair = SkinnedVertex {
            position: [0.0, 2.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            joints: [0, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        };
        let soft = SkinnedVertex {
            position: [0.0, 2.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            joints: [0, 1, 0, 0],
            weights: [0.5, 0.5, 0.0, 0.0],
        };
        let identity = [Mat4::IDENTITY, Mat4::IDENTITY];
        assert_eq!(
            skinned_vertex_position(&identity, &rigid_hair),
            Vec3::new(0.0, 2.0, 0.0)
        );
        assert_eq!(
            skinned_vertex_position(&identity, &soft),
            Vec3::new(0.0, 2.0, 0.0)
        );

        // Rotación de 90° de la cabeza (joint 0) alrededor del origen.
        let head_rot = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let palette = [head_rot, Mat4::IDENTITY];
        let moved = skinned_vertex_position(&palette, &rigid_hair);
        assert!(
            (moved - Vec3::new(0.0, 0.0, 2.0)).length() < 1e-5,
            "rigid moved = {moved}"
        );
        assert!(
            (moved.length() - 2.0).abs() < 1e-5,
            "sin colapso: |p| = {}",
            moved.length()
        );
        let blended = skinned_vertex_position(&palette, &soft);
        assert!(
            (blended - Vec3::new(0.0, 1.0, 1.0)).length() < 1e-5,
            "soft = {blended}"
        );
    }

    #[test]
    fn bind_pose_bounds_follow_joint_global() {
        let parts = vec![unit_part(Vec3::new(0.0, 1.0, 0.0))];
        let raised = Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0));
        let bounds = skinned_bind_pose_bounds(&parts, &[raised], Mat4::IDENTITY).expect("bounds");
        assert!((bounds.0[1] - 2.0).abs() < 1e-5, "min y = {}", bounds.0[1]);
        assert!((bounds.1[1] - 3.0).abs() < 1e-5, "max y = {}", bounds.1[1]);
    }
}
