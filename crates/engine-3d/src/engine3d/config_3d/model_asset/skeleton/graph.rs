use super::super::*;
use super::unified::SkinnedMeshNode;

/// Global de un joint glTF recorriendo la escena (`globalTransform(joint)`).
pub fn gltf_scene_global_for_joint(
    joint_node: usize,
    joint_locals: &[Mat4],
    joint_gltf_nodes: &[usize],
    scene_parents: &HashMap<usize, usize>,
    bind_node_local: &HashMap<usize, Mat4>,
) -> Mat4 {
    let node_to_joint: HashMap<usize, usize> = joint_gltf_nodes
        .iter()
        .enumerate()
        .map(|(ji, &ni)| (ni, ji))
        .collect();
    let mut chain = vec![joint_node];
    let mut cur = joint_node;
    let mut guard = 0usize;
    while let Some(&parent) = scene_parents.get(&cur) {
        guard += 1;
        if guard > 512 {
            break;
        }
        chain.push(parent);
        cur = parent;
    }
    chain.reverse();
    let mut world = Mat4::IDENTITY;
    for idx in chain {
        let local = if let Some(&ji) = node_to_joint.get(&idx) {
            joint_locals.get(ji).copied().unwrap_or(Mat4::IDENTITY)
        } else {
            bind_node_local.get(&idx).copied().unwrap_or(Mat4::IDENTITY)
        };
        world *= local;
    }
    world
}

/// World matrix of every joint in `joint_gltf_nodes`. Builds the
/// node→joint index once and memoizes node world matrices, avoiding the old
/// O(J²) repeated chain walks.
pub fn compute_gltf_joint_worlds(
    joint_gltf_nodes: &[usize],
    joint_locals: &[Mat4],
    scene_parents: &HashMap<usize, usize>,
    bind_node_local: &HashMap<usize, Mat4>,
) -> Vec<Mat4> {
    if joint_gltf_nodes.is_empty() {
        return Vec::new();
    }
    let node_to_joint: HashMap<usize, usize> = joint_gltf_nodes
        .iter()
        .enumerate()
        .map(|(ji, &node)| (node, ji))
        .collect();
    let mut world_cache: HashMap<usize, Mat4> = HashMap::with_capacity(joint_gltf_nodes.len());
    let mut result = Vec::with_capacity(joint_gltf_nodes.len());
    for &node_ix in joint_gltf_nodes {
        if let Some(&world) = world_cache.get(&node_ix) {
            result.push(world);
            continue;
        }
        let mut chain: Vec<usize> = Vec::new();
        let mut cur = node_ix;
        let mut guard = 0usize;
        while !world_cache.contains_key(&cur) {
            guard += 1;
            if guard > 512 {
                break;
            }
            chain.push(cur);
            let Some(&parent) = scene_parents.get(&cur) else {
                break;
            };
            if chain.contains(&parent) {
                break;
            }
            cur = parent;
        }
        let mut world = world_cache.get(&cur).copied().unwrap_or(Mat4::IDENTITY);
        for &idx in chain.iter().rev() {
            let local = if let Some(&ji) = node_to_joint.get(&idx) {
                joint_locals.get(ji).copied().unwrap_or(Mat4::IDENTITY)
            } else {
                bind_node_local.get(&idx).copied().unwrap_or(Mat4::IDENTITY)
            };
            world *= local;
            world_cache.insert(idx, world);
        }
        result.push(world_cache.get(&node_ix).copied().unwrap_or(Mat4::IDENTITY));
    }
    result
}

pub fn gltf_skin_joint_node_indices(skin: &gltf::Skin) -> Vec<usize> {
    skin.joints().map(|n| n.index()).collect()
}

pub fn collect_gltf_scene_chain_nodes(
    joint_gltf_nodes: &[usize],
    scene_parents: &HashMap<usize, usize>,
) -> HashSet<usize> {
    let mut nodes = HashSet::new();
    for &joint_node in joint_gltf_nodes {
        let mut cur = joint_node;
        let mut guard = 0usize;
        nodes.insert(cur);
        while let Some(&parent) = scene_parents.get(&cur) {
            guard += 1;
            if guard > 512 {
                break;
            }
            nodes.insert(parent);
            cur = parent;
        }
    }
    nodes
}

/// Índice del nodo con mesh más grande (preview / sustituto de malla estática).
pub fn gltf_primary_mesh_node_index(file: &GltfFile) -> Option<usize> {
    let scene = file
        .doc
        .default_scene()
        .or_else(|| file.doc.scenes().next())?;
    let mut mesh_nodes: Vec<usize> = Vec::new();
    for root in scene.nodes() {
        collect_gltf_mesh_node_indices(root, &mut mesh_nodes);
    }
    mesh_nodes
        .into_iter()
        .max_by_key(|&idx| gltf_mesh_vertex_count(&file.doc, &file.buffers, idx))
        .filter(|&idx| gltf_mesh_vertex_count(&file.doc, &file.buffers, idx) > 0)
}

pub fn collect_gltf_mesh_node_indices(node: gltf::Node, out: &mut Vec<usize>) {
    if node.mesh().is_some() {
        out.push(node.index());
    }
    for child in node.children() {
        collect_gltf_mesh_node_indices(child, out);
    }
}

pub fn gltf_mesh_vertex_count(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    node_index: usize,
) -> usize {
    let node = match doc.nodes().nth(node_index) {
        Some(n) => n,
        None => return 0,
    };
    let mesh = match node.mesh() {
        Some(m) => m,
        None => return 0,
    };
    mesh.primitives()
        .filter_map(|prim| {
            prim.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()))
                .read_positions()
                .map(|p| p.count())
        })
        .sum()
}

pub fn build_gltf_node_parents(scene: &gltf::Scene) -> HashMap<usize, usize> {
    let mut parents = HashMap::new();
    fn walk(node: gltf::Node, parent: Option<usize>, out: &mut HashMap<usize, usize>) {
        let idx = node.index();
        if let Some(p) = parent {
            out.insert(idx, p);
        }
        for child in node.children() {
            walk(child, Some(idx), out);
        }
    }
    for root in scene.nodes() {
        walk(root, None, &mut parents);
    }
    parents
}

/// Padres de **todos** los nodos del GLB (no solo los alcanzables desde `scene`).
/// Los `skin.joints` pueden colgar fuera del árbol de la escena por defecto.
pub fn build_gltf_all_node_parents(doc: &gltf::Document) -> HashMap<usize, usize> {
    let mut parents = HashMap::new();
    for node in doc.nodes() {
        let idx = node.index();
        for child in node.children() {
            parents.insert(child.index(), idx);
        }
    }
    parents
}

pub fn world_matrix_for_gltf_node_index(
    doc: &gltf::Document,
    node_parents: &HashMap<usize, usize>,
    target: usize,
) -> Mat4 {
    let mut chain = vec![target];
    let mut cur = target;
    let mut guard = 0usize;
    while let Some(&parent) = node_parents.get(&cur) {
        guard += 1;
        if guard > 512 {
            break;
        }
        chain.push(parent);
        cur = parent;
    }
    chain.reverse();
    let mut world = Mat4::IDENTITY;
    for idx in chain {
        if let Some(n) = doc.nodes().nth(idx) {
            world *= node_local_matrix(&n);
        }
    }
    world
}

pub fn node_local_matrix(node: &gltf::Node) -> Mat4 {
    match node.transform() {
        gltf::scene::Transform::Matrix { matrix } => Mat4::from_cols_array_2d(&matrix),
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => Mat4::from_scale_rotation_translation(
            Vec3::from(scale),
            Quat::from_array(rotation),
            Vec3::from(translation),
        ),
    }
}

pub fn collect_gltf_skinned_mesh_nodes(
    node: gltf::Node,
    inherited_skin: Option<usize>,
    out: &mut Vec<SkinnedMeshNode>,
) {
    let skin_ix = node.skin().map(|s| s.index()).or(inherited_skin);
    if let Some(skin_index) = skin_ix
        && node.mesh().is_some()
    {
        out.push(SkinnedMeshNode {
            node_index: node.index(),
            skin_index,
        });
    }
    let child_inherit = node.skin().map(|s| s.index()).or(inherited_skin);
    for child in node.children() {
        collect_gltf_skinned_mesh_nodes(child, child_inherit, out);
    }
}

pub fn collect_gltf_scene_mesh_nodes(node: gltf::Node, out: &mut Vec<(usize, String)>) {
    if node.mesh().is_some() {
        let name = node
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("mesh_node_{}", node.index()));
        out.push((node.index(), name));
    }
    for child in node.children() {
        collect_gltf_scene_mesh_nodes(child, out);
    }
}

pub fn gltf_skinned_vertex_count(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    node_index: usize,
) -> usize {
    let node = match doc.nodes().nth(node_index) {
        Some(n) => n,
        None => return 0,
    };
    let mesh = match node.mesh() {
        Some(m) => m,
        None => return 0,
    };
    mesh.primitives()
        .filter_map(|prim| {
            prim.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()))
                .read_positions()
                .map(|p| p.count())
        })
        .sum()
}
