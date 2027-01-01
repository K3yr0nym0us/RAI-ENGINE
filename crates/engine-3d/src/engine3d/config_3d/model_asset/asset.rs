//! Construcción del `ModelAsset` glTF: mallas, piel, animaciones y normalización.
//!
//! El recorrido del glTF está separado en dos pasos:
//! 1. [`parse_gltf_model`]: doc glTF → estructuras internas (`ParsedGltfModel`), sin
//!    ninguna normalización de variante. Es la parte cara (lee accessors, remapea
//!    joints, genera tangentes).
//! 2. [`finish_gltf_model`]: `ParsedGltfModel` → `ModelAsset` con la normalización
//!    pedida (editor o `::play_character`). Se aplica sobre una copia, así que el
//!    glTF nunca se recorre dos veces.

use super::*;

/// Primitiva rígida (sin `JOINTS_0`) ya leída del glTF.
///
/// El joint ancla depende de la variante (`runtime_globals`), pero los accessors
/// se leen una sola vez aquí: [`finish_gltf_model`] copia los vértices y escribe el
/// joint. El clone resultante es memoria, no otro recorrido del glTF.
#[derive(Clone)]
struct ParsedRigidPrim {
    material_index: u32,
    name: String,
    data: SkinnedMeshData,
    alpha_mode: u8,
    alpha_cutoff: f32,
}

/// Nodo de malla rígida con sus primitivas y su colocación estática de escena.
#[derive(Clone)]
struct ParsedRigidNode {
    node_index: usize,
    node_name: String,
    mesh_bind_world: Mat4,
    mesh_world_ref: Vec3,
    prims: Vec<ParsedRigidPrim>,
}

/// glTF convertido a estructuras internas **sin normalizar**.
///
/// Es la entrada común de las dos variantes que construye
/// `preload_model_cpu_bundle`; se clona una vez y cada `finish` aplica su
/// normalización sobre su propia copia.
#[derive(Clone)]
pub struct ParsedGltfModel {
    path: String,
    label: String,
    joint_count: usize,
    joint_gltf_nodes: Vec<usize>,
    joint_names: Vec<String>,
    joint_origins: Vec<GltfJointOrigin>,
    skin_joint_set: HashSet<usize>,
    node_to_joint: HashMap<usize, usize>,
    scene_parents: HashMap<usize, usize>,
    all_node_parents: HashMap<usize, usize>,
    gltf_bind_node_local: HashMap<usize, Mat4>,
    bind_local: Vec<Mat4>,
    globals: Vec<Mat4>,
    default_ibm: Vec<[[f32; 4]; 4]>,
    bind_pose_from_ibm: bool,
    skinned_part_count: usize,
    rigid_nodes: Vec<ParsedRigidNode>,
    /// Mundo de cada nodo de `joint_gltf_nodes` (ancla de las mallas rígidas).
    joint_node_worlds: Vec<Mat4>,
    parts: Vec<SkinnedMeshPart>,
    clips: Vec<AnimationClip>,
    facing_forward_xz: glam::Vec2,
    joint_parents: Vec<Option<usize>>,
}

/// Paso 1: doc glTF → estructuras internas compartidas por todas las variantes.
pub fn parse_gltf_model(file: &GltfFile) -> Option<ParsedGltfModel> {
    let doc = &file.doc;
    let buffers = &file.buffers;
    let scene = doc.default_scene().or_else(|| doc.scenes().next())?;
    let scene_parents = build_gltf_node_parents(&scene);
    let all_node_parents = build_gltf_all_node_parents(doc);

    let mut skinned_nodes: Vec<SkinnedMeshNode> = Vec::new();
    for root in scene.nodes() {
        collect_gltf_skinned_mesh_nodes(root, None, &mut skinned_nodes);
    }
    if skinned_nodes.is_empty() {
        if doc.skins().next().is_some() {
            let label = std::path::Path::new(&file.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&file.path);
            skin_diag::log_skinned_unavailable(
                label,
                "glTF tiene skins pero ningún nodo mesh+skin reconocido",
            );
        }
        if doc.animations().next().is_some() {
            return parse_gltf_node_rig_model(file, &scene, &all_node_parents);
        }
        return None;
    }

    let model_label = file.path.clone();
    let label = std::path::Path::new(&model_label)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&model_label)
        .to_string();

    let mut unified = build_gltf_unified_skeleton(doc, buffers, &skinned_nodes)?;
    let skin_joint_set: HashSet<usize> = unified.joint_gltf_nodes.iter().copied().collect();
    extend_gltf_unified_with_skin_skeleton_roots(doc, &mut unified);
    extend_gltf_unified_with_scene_ancestors(doc, &all_node_parents, &mut unified);
    extend_gltf_unified_with_anim_nodes(doc, &mut unified);
    let joint_count = unified.joint_gltf_nodes.len();
    let node_to_joint = unified.node_to_unified.clone();
    let joint_gltf_nodes = unified.joint_gltf_nodes.clone();
    let joint_names = unified.joint_names.clone();
    let joint_origins = unified.joint_origins.clone();

    let chain_nodes = collect_gltf_scene_chain_nodes(&joint_gltf_nodes, &all_node_parents);
    let mut gltf_bind_node_local = HashMap::new();
    for &node_ix in &chain_nodes {
        if let Some(n) = doc.nodes().nth(node_ix) {
            gltf_bind_node_local.insert(node_ix, node_local_matrix(&n));
        }
    }

    let mut parts: Vec<SkinnedMeshPart> = Vec::new();
    let mut remap_drops = skin_diag::RemapDropCollector::with_max_samples(8);
    let mut v0_pre_remap: Option<SkinnedVertex> = None;
    for entry in &skinned_nodes {
        let node_index = entry.node_index;
        let node = match doc.nodes().nth(node_index) {
            Some(n) => n,
            None => continue,
        };
        let node_skin = node.skin().or_else(|| doc.skins().nth(entry.skin_index))?;
        let mesh = match node.mesh() {
            Some(m) => m,
            None => continue,
        };
        let mesh_bind_world = world_matrix_for_gltf_node_index(doc, &scene_parents, node_index);
        let (part_ibm, _ibm_fb) = part_inverse_bind_for_gltf_skin(
            &node_skin,
            buffers,
            &node_to_joint,
            joint_count,
            mesh_bind_world,
            doc,
            &all_node_parents,
        );
        let part_name = node
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("part_{}", parts.len()));
        let primitives: Vec<_> = mesh.primitives().collect();
        for (prim_i, primitive) in primitives.iter().enumerate() {
            let Some(mut data) =
                read_skinned_gltf_primitive(primitive, buffers, &file.material_smallest_albedos)
            else {
                log::warn!(
                    "[SKIN_ORDER] {label} primitiva {part_name} p{prim_i} omitida (sin POSITION/JOINTS_0/WEIGHTS_0)"
                );
                continue;
            };
            if v0_pre_remap.is_none() && !data.vertices.is_empty() {
                v0_pre_remap = Some(data.vertices[0]);
            }
            remap_gltf_vertex_joints_to_unified(
                &mut data,
                &node_skin,
                &node_to_joint,
                &mut remap_drops,
            );
            let material_index = primitive.material().index().unwrap_or(0) as u32;
            let name = if primitives.len() > 1 {
                format!("{part_name}_m{material_index}_p{prim_i}")
            } else {
                part_name.clone()
            };
            let (alpha_mode, alpha_cutoff) = gltf_material_alpha(primitive.material());
            let mut part = SkinnedMeshPart {
                name,
                material_index,
                mesh: data,
                mesh_bind_world,
                inverse_bind: part_ibm.clone(),
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                emissive_factor: [0.0, 0.0, 0.0],
                normal_scale: 1.0,
                alpha_mode,
                alpha_cutoff,
            };
            part.base_color_factor = primitive
                .material()
                .pbr_metallic_roughness()
                .base_color_factor();
            part.emissive_factor = primitive.material().emissive_factor();
            part.normal_scale = primitive
                .material()
                .normal_texture()
                .map_or(1.0, |info| info.scale());
            bake_gltf_mesh_bind_world(&mut part);
            parts.push(part);
        }
    }

    if parts.is_empty() {
        return None;
    }

    let bind_local: Vec<Mat4> = joint_gltf_nodes
        .iter()
        .map(|&node_ix| {
            doc.nodes()
                .nth(node_ix)
                .map(|n| node_local_matrix(&n))
                .unwrap_or(Mat4::IDENTITY)
        })
        .collect();

    let globals = compute_gltf_joint_worlds(
        &joint_gltf_nodes,
        &bind_local,
        &all_node_parents,
        &gltf_bind_node_local,
    );

    let (default_ibm, _ibm_gaps_filled) = merge_gltf_unified_inverse_bind(&parts, joint_count);
    fill_gltf_part_inverse_bind_gaps(&mut parts, &default_ibm);

    let bind_pose_from_ibm = parts.first().is_some_and(|first| {
        detect_bind_pose_from_ibm(&globals, &default_ibm, &first.mesh.vertices)
    });

    let skinned_part_count = parts.len();
    let loaded_skinned_nodes: HashSet<usize> = skinned_nodes.iter().map(|n| n.node_index).collect();
    let mut scene_mesh_nodes: Vec<(usize, String)> = Vec::new();
    for root in scene.nodes() {
        collect_gltf_scene_mesh_nodes(root, &mut scene_mesh_nodes);
    }
    let mut rigid_candidate_count = 0usize;
    for (node_index, _node_name) in &scene_mesh_nodes {
        if !loaded_skinned_nodes.contains(node_index) {
            rigid_candidate_count += 1;
        }
    }

    // Mallas rígidas: se leen aquí una sola vez. El joint ancla lo resuelve
    // `finish_gltf_model` por variante, porque depende de sus `runtime_globals`.
    let mut rigid_nodes: Vec<ParsedRigidNode> = Vec::new();
    for (node_index, node_name) in &scene_mesh_nodes {
        if loaded_skinned_nodes.contains(node_index) {
            continue;
        }
        if should_skip_gltf_rigid_mesh(node_name, skinned_part_count, rigid_candidate_count) {
            continue;
        }
        let (mesh_bind_world, mesh_world_ref) =
            gltf_rigid_mesh_spatial_reference(doc, buffers, &scene_parents, *node_index);
        let node = match doc.nodes().nth(*node_index) {
            Some(n) => n,
            None => continue,
        };
        let mesh = match node.mesh() {
            Some(m) => m,
            None => continue,
        };
        let primitives: Vec<_> = mesh.primitives().collect();
        let mut prims: Vec<ParsedRigidPrim> = Vec::new();
        for (prim_i, primitive) in primitives.iter().enumerate() {
            // El joint se escribe en `finish_gltf_model`; aquí basta un placeholder.
            let Some(data) =
                read_gltf_rigid_primitive(primitive, buffers, &file.material_smallest_albedos, 0)
            else {
                log::warn!(
                    "[model_asset] {label} primitiva rígida {node_name} p{prim_i} omitida (sin POSITION)"
                );
                continue;
            };
            let material_index = primitive.material().index().unwrap_or(0) as u32;
            let name = if primitives.len() > 1 {
                format!("{node_name}_rigid_m{material_index}_p{prim_i}")
            } else {
                format!("{node_name}_rigid")
            };
            let (alpha_mode, alpha_cutoff) = gltf_material_alpha(primitive.material());
            prims.push(ParsedRigidPrim {
                material_index,
                name,
                data,
                alpha_mode,
                alpha_cutoff,
            });
        }
        if prims.is_empty() {
            continue;
        }
        rigid_nodes.push(ParsedRigidNode {
            node_index: *node_index,
            node_name: node_name.clone(),
            mesh_bind_world,
            mesh_world_ref,
            prims,
        });
    }
    let joint_node_worlds: Vec<Mat4> = if rigid_nodes.is_empty() {
        Vec::new()
    } else {
        joint_gltf_nodes
            .iter()
            .map(|&node_ix| world_matrix_for_gltf_node_index(doc, &scene_parents, node_ix))
            .collect()
    };

    remap_drops.log_if_any(&label);

    let mut clips = Vec::new();
    for anim in doc.animations() {
        if let Some(clip) = parse_gltf_animation(&anim, buffers, &node_to_joint)
            && !clip.channels.is_empty()
        {
            clips.push(clip);
        }
    }

    let facing_forward_xz = {
        let node_ix = gltf_primary_mesh_node_index(file);
        node_ix
            .map(|ix| {
                crate::engine3d::config_3d::mesh_3d::forward_xz_from_node_world(
                    world_matrix_for_gltf_node_index(doc, &scene_parents, ix),
                )
            })
            .unwrap_or(glam::Vec2::new(0.0, 1.0))
    };

    Some(ParsedGltfModel {
        path: file.path.clone(),
        label,
        joint_count,
        joint_gltf_nodes,
        joint_names,
        joint_origins,
        skin_joint_set,
        node_to_joint,
        scene_parents,
        all_node_parents,
        gltf_bind_node_local,
        bind_local,
        globals,
        default_ibm,
        bind_pose_from_ibm,
        skinned_part_count,
        rigid_nodes,
        joint_node_worlds,
        parts,
        clips,
        facing_forward_xz,
        joint_parents: vec![None; joint_count],
    })
}

/// Unskinned glTF with node animations (e.g. a GLB exported by the piece
/// animation exporter): every scene node becomes a rigid joint so the existing
/// skinned runtime samples node TRS channels while preserving the hierarchy.
fn parse_gltf_node_rig_model(
    file: &GltfFile,
    scene: &gltf::Scene,
    all_node_parents: &HashMap<usize, usize>,
) -> Option<ParsedGltfModel> {
    let doc = &file.doc;
    let buffers = &file.buffers;
    let mut ordered: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    fn walk(node: gltf::Node, ordered: &mut Vec<usize>, seen: &mut HashSet<usize>) {
        let idx = node.index();
        if seen.insert(idx) {
            ordered.push(idx);
        }
        for child in node.children() {
            walk(child, ordered, seen);
        }
    }
    for root in scene.nodes() {
        walk(root, &mut ordered, &mut seen);
    }
    let mut extra: Vec<usize> = Vec::new();
    for anim in doc.animations() {
        for channel in anim.channels() {
            let mut cur = Some(channel.target().node().index());
            while let Some(node) = cur {
                if !seen.contains(&node) {
                    extra.push(node);
                }
                cur = all_node_parents.get(&node).copied();
            }
        }
    }
    extra.sort_unstable();
    extra.dedup();
    ordered.extend(extra);
    ordered.truncate(MAX_JOINTS);
    if ordered.is_empty() {
        return None;
    }
    let node_to_joint: HashMap<usize, usize> = ordered
        .iter()
        .enumerate()
        .map(|(ji, &node)| (node, ji))
        .collect();
    let joint_count = ordered.len();
    let joint_names: Vec<String> = ordered
        .iter()
        .enumerate()
        .map(|(ji, &node_ix)| {
            doc.nodes()
                .nth(node_ix)
                .and_then(|n| n.name())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("node_{ji}"))
        })
        .collect();
    let bind_local: Vec<Mat4> = ordered
        .iter()
        .map(|&node_ix| {
            doc.nodes()
                .nth(node_ix)
                .map(|n| node_local_matrix(&n))
                .unwrap_or(Mat4::IDENTITY)
        })
        .collect();
    let mut gltf_bind_node_local = HashMap::new();
    for node in doc.nodes() {
        gltf_bind_node_local.insert(node.index(), node_local_matrix(&node));
    }
    let joint_parents: Vec<Option<usize>> = ordered
        .iter()
        .map(|node_ix| {
            let mut cur = *node_ix;
            for _ in 0..512 {
                let parent = all_node_parents.get(&cur).copied()?;
                if let Some(&ji) = node_to_joint.get(&parent) {
                    return Some(ji);
                }
                cur = parent;
            }
            None
        })
        .collect();
    let identity = Mat4::IDENTITY.to_cols_array_2d();
    let mut parts: Vec<SkinnedMeshPart> = Vec::new();
    for (ji, &node_ix) in ordered.iter().enumerate() {
        let Some(node) = doc.nodes().nth(node_ix) else {
            continue;
        };
        let Some(mesh) = node.mesh() else {
            continue;
        };
        let node_name = node
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("node_{ji}"));
        let primitives: Vec<_> = mesh.primitives().collect();
        for (prim_i, primitive) in primitives.iter().enumerate() {
            let Some(data) = read_gltf_rigid_primitive(
                primitive,
                buffers,
                &file.material_smallest_albedos,
                ji as u32,
            ) else {
                continue;
            };
            let material_index = primitive.material().index().unwrap_or(0) as u32;
            let name = if primitives.len() > 1 {
                format!("{node_name}_m{material_index}_p{prim_i}")
            } else {
                node_name.clone()
            };
            let (alpha_mode, alpha_cutoff) = gltf_material_alpha(primitive.material());
            let mut part = SkinnedMeshPart {
                name,
                material_index,
                mesh: data,
                mesh_bind_world: Mat4::IDENTITY,
                inverse_bind: vec![identity; joint_count],
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                emissive_factor: [0.0, 0.0, 0.0],
                normal_scale: 1.0,
                alpha_mode,
                alpha_cutoff,
            };
            part.base_color_factor = primitive
                .material()
                .pbr_metallic_roughness()
                .base_color_factor();
            part.emissive_factor = primitive.material().emissive_factor();
            part.normal_scale = primitive
                .material()
                .normal_texture()
                .map_or(1.0, |info| info.scale());
            parts.push(part);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut clips = Vec::new();
    for anim in doc.animations() {
        if let Some(clip) = parse_gltf_animation(&anim, buffers, &node_to_joint)
            && !clip.channels.is_empty()
        {
            clips.push(clip);
        }
    }
    let label = std::path::Path::new(&file.path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&file.path)
        .to_string();
    let facing_forward_xz = gltf_primary_mesh_node_index(file)
        .map(|ix| {
            crate::engine3d::config_3d::mesh_3d::forward_xz_from_node_world(
                world_matrix_for_gltf_node_index(doc, all_node_parents, ix),
            )
        })
        .unwrap_or(glam::Vec2::new(0.0, 1.0));
    let default_ibm = vec![identity; joint_count];
    let globals = compute_gltf_joint_worlds(
        &ordered,
        &bind_local,
        all_node_parents,
        &gltf_bind_node_local,
    );
    Some(ParsedGltfModel {
        path: file.path.clone(),
        label,
        joint_count,
        joint_gltf_nodes: ordered.clone(),
        joint_names,
        joint_origins: vec![GltfJointOrigin::AnimNode; joint_count],
        skin_joint_set: HashSet::new(),
        node_to_joint,
        scene_parents: all_node_parents.clone(),
        all_node_parents: all_node_parents.clone(),
        gltf_bind_node_local,
        bind_local,
        globals,
        default_ibm,
        bind_pose_from_ibm: false,
        skinned_part_count: parts.len(),
        rigid_nodes: Vec::new(),
        joint_node_worlds: Vec::new(),
        parts,
        clips,
        facing_forward_xz,
        joint_parents,
    })
}

/// Paso 2: `ParsedGltfModel` → `ModelAsset` con la normalización de una variante.
///
/// Devuelve `None` si la variante pedida no puede normalizarse.
pub fn finish_gltf_model(
    parsed: ParsedGltfModel,
    normalize_to_extent: Option<f32>,
) -> Option<ModelAsset> {
    let ParsedGltfModel {
        path,
        label,
        joint_count,
        joint_gltf_nodes,
        joint_names,
        joint_origins,
        skin_joint_set,
        node_to_joint,
        scene_parents,
        all_node_parents,
        gltf_bind_node_local,
        bind_local,
        globals,
        mut default_ibm,
        bind_pose_from_ibm,
        skinned_part_count,
        rigid_nodes,
        joint_node_worlds,
        mut parts,
        clips,
        facing_forward_xz,
        joint_parents,
    } = parsed;

    let mut runtime_globals = if bind_pose_from_ibm {
        gltf_bind_globals_from_ibm(&default_ibm, &bind_local, &bind_local)
    } else {
        globals.clone()
    };

    if bind_pose_from_ibm
        && normalize_to_extent.is_none()
        && apply_editor_upright_ibm_skinned(&mut parts, &mut default_ibm, &bind_local, &joint_names)
    {
        fill_gltf_part_inverse_bind_gaps(&mut parts, &default_ibm);
        runtime_globals = gltf_bind_globals_from_ibm(&default_ibm, &bind_local, &bind_local);
    }

    for node in rigid_nodes {
        let Some(joint_ui) = resolve_rigid_joint_ui(
            node.node_index,
            node.mesh_world_ref,
            &all_node_parents,
            &node_to_joint,
            &skin_joint_set,
            &joint_origins,
            &runtime_globals,
        ) else {
            log::warn!(
                "[model_asset] {label} malla «{}» sin skin ni joint ancestro — omitida",
                node.node_name
            );
            continue;
        };
        for prim in node.prims {
            let mut data = prim.data;
            for vertex in data.vertices.iter_mut() {
                vertex.joints = [joint_ui as u32, 0, 0, 0];
            }
            let mut part = SkinnedMeshPart {
                name: prim.name,
                material_index: prim.material_index,
                mesh: data,
                mesh_bind_world: node.mesh_bind_world,
                inverse_bind: default_ibm.clone(),
                base_color_factor: [1.0, 1.0, 1.0, 1.0],
                emissive_factor: [0.0, 0.0, 0.0],
                normal_scale: 1.0,
                alpha_mode: prim.alpha_mode,
                alpha_cutoff: prim.alpha_cutoff,
            };
            // Ancla rígida sin IBM (nodo fuera de los skins): el joint elegido no
            // aporta `inverseBindMatrix` y la pieza colapsaba al origen. Se usa su
            // bind global para que quede en la transform de su nodo.
            if let Some(slot) = part.inverse_bind.get_mut(joint_ui)
                && !gltf_ibm_is_populated(slot)
                && let Some(joint_world) = joint_node_worlds.get(joint_ui)
            {
                *slot = (joint_world.inverse() * node.mesh_bind_world).to_cols_array_2d();
            }
            bake_gltf_mesh_bind_world(&mut part);
            parts.push(part);
        }
    }

    let mut mesh_normalize = if let Some(target_height) = normalize_to_extent {
        let upright = if bind_pose_from_ibm {
            let ibm_globals = gltf_bind_globals_from_ibm(&default_ibm, &bind_local, &bind_local);
            let joint_positions: Vec<Vec3> = ibm_globals
                .iter()
                .map(|m| m.transform_point3(Vec3::ZERO))
                .collect();
            upright_quat_from_bind_joints(&joint_names, &joint_positions).or_else(|| {
                let (min, max) = gltf_skinned_parts_bounds(&parts)?;
                let span = Vec3::from_array(max) - Vec3::from_array(min);
                let max_axis = span.x.max(span.y).max(span.z);
                if span.y < max_axis * 0.82 {
                    let points = gltf_skinned_sample_points(&parts);
                    Some(
                        crate::engine3d::config_3d::mesh_3d::upright_quat_from_vertices_bounds(
                            min, max, &points,
                        ),
                    )
                } else {
                    Some(Quat::IDENTITY)
                }
            })?
        } else {
            upright_quat_for_gltf_play_character(
                &parts,
                &joint_names,
                &joint_gltf_nodes,
                &bind_local,
                &all_node_parents,
                &gltf_bind_node_local,
            )?
        };
        let joint_positions = if bind_pose_from_ibm {
            let ibm_globals = gltf_bind_globals_from_ibm(&default_ibm, &bind_local, &bind_local);
            ibm_globals
                .iter()
                .map(|m| m.transform_point3(Vec3::ZERO))
                .collect()
        } else {
            bind_joint_world_positions(
                &joint_gltf_nodes,
                &bind_local,
                &all_node_parents,
                &gltf_bind_node_local,
            )
        };
        let (height, center) = gltf_play_bind_height_and_center(&parts, &joint_positions, upright)?;
        let scale = (target_height / height).clamp(0.001, 50.0);
        let mut norm = Mat4::from_scale(Vec3::splat(scale))
            * Mat4::from_translation(-center)
            * Mat4::from_quat(upright);
        let inv_norm = norm.inverse();
        for part in parts.iter_mut() {
            apply_normalize_to_skinned_vertices(&mut part.mesh.vertices, norm);
            if bind_pose_from_ibm {
                for ibm in part.inverse_bind.iter_mut() {
                    let m = Mat4::from_cols_array_2d(ibm);
                    *ibm = (m * inv_norm).to_cols_array_2d();
                }
            }
        }
        if bind_pose_from_ibm {
            for ibm in default_ibm.iter_mut() {
                if gltf_ibm_is_populated(ibm) {
                    let m = Mat4::from_cols_array_2d(ibm);
                    *ibm = (m * inv_norm).to_cols_array_2d();
                }
            }
            fill_gltf_part_inverse_bind_gaps(&mut parts, &default_ibm);
        }
        let bind_center = if bind_pose_from_ibm {
            gltf_skinned_parts_bounds(&parts)
                .map(|(min, max)| (Vec3::from_array(min) + Vec3::from_array(max)) * 0.5)
        } else {
            gltf_play_bind_pose_aabb_center(
                &parts,
                &joint_gltf_nodes,
                &bind_local,
                &scene_parents,
                &gltf_bind_node_local,
                norm,
            )
        };
        if let Some(bind_center) = bind_center
            && bind_center.length_squared() > 1e-10
        {
            let fix = Mat4::from_translation(-bind_center);
            let fix_inv = fix.inverse();
            for part in parts.iter_mut() {
                apply_normalize_to_skinned_vertices(&mut part.mesh.vertices, fix);
                if bind_pose_from_ibm {
                    for ibm in part.inverse_bind.iter_mut() {
                        let m = Mat4::from_cols_array_2d(ibm);
                        *ibm = (m * fix_inv).to_cols_array_2d();
                    }
                }
            }
            if bind_pose_from_ibm {
                for ibm in default_ibm.iter_mut() {
                    if gltf_ibm_is_populated(ibm) {
                        let m = Mat4::from_cols_array_2d(ibm);
                        *ibm = (m * fix_inv).to_cols_array_2d();
                    }
                }
            }
            norm = fix * norm;
        }
        if bind_pose_from_ibm {
            Mat4::IDENTITY
        } else {
            norm
        }
    } else if bind_pose_from_ibm {
        // Rigs con bind pose en IBM: `editor_normalize_oversized_ibm_skinned` escala después.
        Mat4::IDENTITY
    } else {
        // Sin `normalize_to_extent` la malla conserva las unidades del archivo. Algunos
        // GLB exportados llevan una cadena cm→m (p. ej. ×0.01 y ×100) que deja
        // personajes de ~16 unidades: se escala vía `mesh_normalize`, que la paleta
        // aplica al bind pose sin tocar IBM.
        let norm = editor_bind_pose_normalize(&parts, &globals);
        if norm != Mat4::IDENTITY {
            for part in parts.iter_mut() {
                apply_normalize_to_skinned_vertices(&mut part.mesh.vertices, norm);
            }
        }
        norm
    };

    if bind_pose_from_ibm
        && normalize_to_extent.is_none()
        && editor_normalize_oversized_ibm_skinned(&mut parts, skinned_part_count)
    {
        mesh_normalize = Mat4::IDENTITY;
        default_ibm = merge_gltf_unified_inverse_bind(&parts, joint_count).0;
        fill_gltf_part_inverse_bind_gaps(&mut parts, &default_ibm);
    }

    Some(ModelAsset {
        instance_id: super::next_model_asset_id(),
        path,
        joint_parents,
        inverse_bind: default_ibm,
        bind_local,
        joint_prefix_world: vec![Mat4::IDENTITY; joint_count],
        joint_names,
        parts,
        clips,
        mesh_normalize,
        facing_forward_xz,
        joint_gltf_nodes,
        gltf_scene_parents: all_node_parents,
        gltf_bind_node_local,
        bind_pose_from_ibm,
    })
}

pub fn load_gltf_asset_from_file(
    file: &GltfFile,
    normalize_to_extent: Option<f32>,
) -> Option<Arc<ModelAsset>> {
    let parsed = parse_gltf_model(file)?;
    finish_gltf_model(parsed, normalize_to_extent).map(Arc::new)
}
