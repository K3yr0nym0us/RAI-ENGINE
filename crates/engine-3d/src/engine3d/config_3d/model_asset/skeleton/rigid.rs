use super::super::*;
use super::graph::world_matrix_for_gltf_node_index;
use super::unified::GltfJointOrigin;

pub fn is_valid_rigid_anchor_origin(origin: GltfJointOrigin) -> bool {
    matches!(
        origin,
        GltfJointOrigin::SkinJoint | GltfJointOrigin::AnimNode
    )
}

pub fn mat4_world_translation(m: Mat4) -> Vec3 {
    m.transform_point3(Vec3::ZERO)
}

/// Centro del AABB de todas las primitivas POSITION del nodo mesh (espacio local del nodo).
pub fn gltf_mesh_node_local_aabb_center(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    node_index: usize,
) -> Option<Vec3> {
    let node = doc.nodes().nth(node_index)?;
    let mesh = node.mesh()?;
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    for prim in mesh.primitives() {
        let reader = prim.reader(|buf| Some(&buffers[buf.index()]));
        let Some(iter) = reader.read_positions() else {
            continue;
        };
        for p in iter {
            any = true;
            let v = Vec3::from(p);
            min = min.min(v);
            max = max.max(v);
        }
    }
    any.then_some((min + max) * 0.5)
}

/// Matriz bind del nodo + punto de referencia espacial (centro geométrico en espacio escena).
pub fn gltf_rigid_mesh_spatial_reference(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    node_parents: &HashMap<usize, usize>,
    node_index: usize,
) -> (Mat4, Vec3) {
    let mesh_bind_world = world_matrix_for_gltf_node_index(doc, node_parents, node_index);
    let node_origin = mat4_world_translation(mesh_bind_world);
    let mesh_world_ref = gltf_mesh_node_local_aabb_center(doc, buffers, node_index)
        .map(|local| mesh_bind_world.transform_point3(local))
        .unwrap_or(node_origin);
    (mesh_bind_world, mesh_world_ref)
}

pub fn nearest_skin_joint_spatial(
    mesh_world_ref: Vec3,
    skin_joint_set: &HashSet<usize>,
    node_to_joint: &HashMap<usize, usize>,
    runtime_globals: &[Mat4],
) -> Option<usize> {
    if skin_joint_set.is_empty() {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for &gltf_node in skin_joint_set {
        let Some(&ui) = node_to_joint.get(&gltf_node) else {
            continue;
        };
        let joint_m = runtime_globals.get(ui).copied().unwrap_or(Mat4::IDENTITY);
        let joint_pos = mat4_world_translation(joint_m);
        let dist = (mesh_world_ref - joint_pos).length();
        if best.as_ref().is_none_or(|(_, d)| dist < *d) {
            best = Some((ui, dist));
        }
    }
    best.map(|(ui, _)| ui)
}

/// Recorre padres desde la malla; el anchor válido es el primer nodo en `node_to_joint`
/// con origen `SkinJoint` o `AnimNode`. Si no hay anchor en cadena, fallback espacial.
pub fn resolve_rigid_joint_ui(
    mesh_node: usize,
    mesh_world_ref: Vec3,
    scene_parents: &HashMap<usize, usize>,
    node_to_joint: &HashMap<usize, usize>,
    skin_joint_set: &HashSet<usize>,
    joint_origins: &[GltfJointOrigin],
    runtime_globals: &[Mat4],
) -> Option<usize> {
    let mut cur = mesh_node;
    for _ in 0..512 {
        if let Some(&anchor_ui) = node_to_joint.get(&cur) {
            let anchor_origin = joint_origins
                .get(anchor_ui)
                .copied()
                .unwrap_or(GltfJointOrigin::SkinJoint);
            if is_valid_rigid_anchor_origin(anchor_origin) {
                return Some(anchor_ui);
            }
        }
        let Some(&parent) = scene_parents.get(&cur) else {
            break;
        };
        cur = parent;
    }

    nearest_skin_joint_spatial(
        mesh_world_ref,
        skin_joint_set,
        node_to_joint,
        runtime_globals,
    )
    .or_else(|| {
        log::warn!(
            "[model_asset] malla rígida sin joint cercano (skin_joint_set={})",
            skin_joint_set.len(),
        );
        None
    })
}
