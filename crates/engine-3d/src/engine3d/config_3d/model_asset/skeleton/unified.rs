use super::super::*;
use super::graph::{gltf_skin_joint_node_indices, gltf_skinned_vertex_count};
use crate::engine3d::config_3d::skin_diag;

/// Origen de un hueso en el esqueleto unificado (útil para diagnosticar anchors rígidos).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GltfJointOrigin {
    SkinJoint,
    SkeletonRoot,
    SceneAncestor,
    AnimNode,
}

/// Esqueleto unificado: varios `skin` en un GLB comparten nodos o usan listas distintas.
pub struct GltfUnifiedSkeleton {
    pub node_to_unified: HashMap<usize, usize>,
    pub joint_gltf_nodes: Vec<usize>,
    pub joint_names: Vec<String>,
    pub joint_origins: Vec<GltfJointOrigin>,
}

/// Nodo con malla skinned y el `skin` glTF a usar (propio o heredado del padre).
pub struct SkinnedMeshNode {
    pub node_index: usize,
    pub skin_index: usize,
}

pub fn build_gltf_unified_skeleton(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    skinned_nodes: &[SkinnedMeshNode],
) -> Option<GltfUnifiedSkeleton> {
    let mut skin_stats: HashMap<usize, (usize, Vec<usize>)> = HashMap::new();
    for entry in skinned_nodes {
        let skin = doc.skins().nth(entry.skin_index)?;
        let joint_nodes = gltf_skin_joint_node_indices(&skin);
        let stat = skin_stats
            .entry(entry.skin_index)
            .or_insert_with(|| (0, joint_nodes));
        stat.0 += gltf_skinned_vertex_count(doc, buffers, entry.node_index);
    }
    if skin_stats.is_empty() {
        return None;
    }

    // Orden de skins: más vértices y más huesos primero. El desempate usa el
    // índice de nodo glTF del primer joint, que sale del propio archivo; así el
    // resultado no depende del orden de iteración del `HashMap`. Último recurso:
    // el índice de skin en el documento.
    let mut skins_ordered: Vec<(usize, usize, usize, Vec<usize>)> = skin_stats
        .into_iter()
        .map(|(idx, (verts, joints))| {
            let first_joint = joints.first().copied().unwrap_or(usize::MAX);
            (idx, verts, first_joint, joints)
        })
        .collect();
    // Dos skins que empatan también en el primer joint dejarían el orden ambiguo:
    // queda constancia y lo resuelve el índice de skin (estable, criterio final).
    let mut ambiguous: Vec<usize> = skins_ordered
        .iter()
        .filter(|a| {
            skins_ordered
                .iter()
                .any(|b| a.0 != b.0 && a.1 == b.1 && a.3.len() == b.3.len() && a.2 == b.2)
        })
        .map(|row| row.0)
        .collect();
    ambiguous.sort_unstable();
    ambiguous.dedup();
    if !ambiguous.is_empty() {
        log::warn!(
            "[model_asset] glTF: skins con el mismo recuento y el mismo primer joint como desempate ({ambiguous:?}); se ordenan por índice de skin"
        );
    }
    skins_ordered.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(b.3.len().cmp(&a.3.len()))
            .then(a.2.cmp(&b.2))
            .then(a.0.cmp(&b.0))
    });

    let mut ordered_unique: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for (_skin_idx, _verts, _first_joint, joint_nodes) in &skins_ordered {
        for &node_ix in joint_nodes {
            if seen.insert(node_ix) {
                ordered_unique.push(node_ix);
            }
        }
    }
    let raw_unique_joints = ordered_unique.len();
    let joints_truncated = raw_unique_joints.saturating_sub(MAX_JOINTS);

    let mut node_to_unified: HashMap<usize, usize> = HashMap::new();
    let mut joint_gltf_nodes: Vec<usize> = Vec::new();
    let mut joint_names: Vec<String> = Vec::new();
    let mut joint_origins: Vec<GltfJointOrigin> = Vec::new();

    for &node_ix in ordered_unique.iter().take(MAX_JOINTS) {
        let ui = joint_gltf_nodes.len();
        node_to_unified.insert(node_ix, ui);
        joint_gltf_nodes.push(node_ix);
        let name = doc
            .nodes()
            .nth(node_ix)
            .and_then(|n| n.name())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("joint_{ui}"));
        joint_names.push(name);
        joint_origins.push(GltfJointOrigin::SkinJoint);
    }

    if joint_gltf_nodes.is_empty() {
        return None;
    }
    if joints_truncated > 0 {
        log::warn!(
            "[model_asset] glTF: esqueleto truncado {raw_unique_joints} → {MAX_JOINTS} huesos ({joints_truncated} omitidos)"
        );
    }

    Some(GltfUnifiedSkeleton {
        node_to_unified,
        joint_gltf_nodes,
        joint_names,
        joint_origins,
    })
}

pub fn remap_gltf_vertex_joints_to_unified(
    mesh: &mut SkinnedMeshData,
    skin: &gltf::Skin,
    node_to_unified: &HashMap<usize, usize>,
    drops: &mut skin_diag::RemapDropCollector,
) {
    let skin_joint_nodes: Vec<usize> = gltf_skin_joint_node_indices(skin);
    for (vi, v) in mesh.vertices.iter_mut().enumerate() {
        let mut joints = v.joints;
        let mut weights = v.weights;
        for slot in 0..4 {
            if weights[slot] <= 1e-6 {
                continue;
            }
            let si = v.joints[slot] as usize;
            let Some(&node_ix) = skin_joint_nodes.get(si) else {
                drops.record(
                    vi,
                    slot,
                    v.joints[slot],
                    None,
                    weights[slot],
                    skin_diag::RemapDropReason::SkinJointIndexOob,
                );
                weights[slot] = 0.0;
                joints[slot] = 0;
                continue;
            };
            let Some(ui) = node_to_unified.get(&node_ix).copied() else {
                drops.record(
                    vi,
                    slot,
                    v.joints[slot],
                    Some(node_ix),
                    weights[slot],
                    skin_diag::RemapDropReason::NotInUnifiedSkeleton,
                );
                weights[slot] = 0.0;
                joints[slot] = 0;
                continue;
            };
            joints[slot] = ui as u32;
        }
        let sum: f32 = weights.iter().sum();
        if sum > 1e-6 {
            for w in weights.iter_mut() {
                *w /= sum;
            }
        } else {
            weights = [1.0, 0.0, 0.0, 0.0];
            joints = [0, 0, 0, 0];
        }
        v.joints = joints;
        v.weights = weights;
    }
}

/// Nodos que anima el GLB pero no están en `skin.joints` (p. ej. raíz Armature).
pub fn extend_gltf_unified_with_anim_nodes(
    doc: &gltf::Document,
    unified: &mut GltfUnifiedSkeleton,
) {
    for anim in doc.animations() {
        for channel in anim.channels() {
            let node_ix = channel.target().node().index();
            if unified.node_to_unified.contains_key(&node_ix) {
                continue;
            }
            if unified.joint_gltf_nodes.len() >= MAX_JOINTS {
                return;
            }
            let ui = unified.joint_gltf_nodes.len();
            unified.node_to_unified.insert(node_ix, ui);
            unified.joint_gltf_nodes.push(node_ix);
            let name = doc
                .nodes()
                .nth(node_ix)
                .and_then(|n| n.name())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("anim_node_{ui}"));
            unified.joint_names.push(name);
            unified.joint_origins.push(GltfJointOrigin::AnimNode);
        }
    }
}

pub fn extend_gltf_unified_with_scene_ancestors(
    doc: &gltf::Document,
    node_parents: &HashMap<usize, usize>,
    unified: &mut GltfUnifiedSkeleton,
) -> usize {
    let mut to_add: Vec<usize> = Vec::new();
    for &joint_node in &unified.joint_gltf_nodes {
        let mut cur = joint_node;
        for _ in 0..512 {
            let Some(&parent) = node_parents.get(&cur) else {
                break;
            };
            if !unified.node_to_unified.contains_key(&parent) {
                to_add.push(parent);
            }
            cur = parent;
        }
    }
    to_add.sort_unstable();
    to_add.dedup();
    let mut added = 0usize;
    for node_ix in to_add {
        if unified.joint_gltf_nodes.len() >= MAX_JOINTS {
            break;
        }
        if unified.node_to_unified.contains_key(&node_ix) {
            continue;
        }
        let ui = unified.joint_gltf_nodes.len();
        unified.node_to_unified.insert(node_ix, ui);
        unified.joint_gltf_nodes.push(node_ix);
        let name = doc
            .nodes()
            .nth(node_ix)
            .and_then(|n| n.name())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("ancestor_{ui}"));
        unified.joint_names.push(name);
        unified.joint_origins.push(GltfJointOrigin::SceneAncestor);
        added += 1;
    }
    added
}

pub fn extend_gltf_unified_with_skin_skeleton_roots(
    doc: &gltf::Document,
    unified: &mut GltfUnifiedSkeleton,
) -> usize {
    let mut added = 0usize;
    for skin in doc.skins() {
        let Some(skeleton) = skin.skeleton() else {
            continue;
        };
        let node_ix = skeleton.index();
        if unified.node_to_unified.contains_key(&node_ix) {
            continue;
        }
        if unified.joint_gltf_nodes.len() >= MAX_JOINTS {
            break;
        }
        let ui = unified.joint_gltf_nodes.len();
        unified.node_to_unified.insert(node_ix, ui);
        unified.joint_gltf_nodes.push(node_ix);
        let name = doc
            .nodes()
            .nth(node_ix)
            .and_then(|n| n.name())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("skeleton_root_{ui}"));
        unified.joint_names.push(name);
        unified.joint_origins.push(GltfJointOrigin::SkeletonRoot);
        added += 1;
    }
    added
}
