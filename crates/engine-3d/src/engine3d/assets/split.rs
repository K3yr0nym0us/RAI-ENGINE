//! Detección de variantes dentro de un modelo estático (GLB/GLTF).
//!
//! Un archivo puede traer varias variantes colocadas en la escena. No hay una
//! marca semántica de "variante" en glTF, así que se propone una agrupación:
//! se detectan piezas que apoyan en el suelo y parecen troncos/bases (anclas) y
//! cada pieza restante se asigna a la ancla más próxima. La modal del editor
//! permite confirmar o editar esa propuesta antes de hornear.

use std::path::Path;

use glam::{Mat4, Quat, Vec3};

use crate::engine3d::ipc::ModelSplitPart;

pub struct ModelSplitAnalysis {
    pub is_static: bool,
    pub parts: Vec<ModelSplitPart>,
    /// Grupos sugeridos; cada vector contiene índices de `parts`.
    pub groups: Vec<Vec<u32>>,
}

/// Analiza un GLB/GLTF sin decodificar texturas (solo nodos, mallas y AABBs).
/// FBX y otros formatos devuelven `is_static = false`: la modal no se abre y el
/// archivo se importa entero, como hasta ahora.
pub fn analyze_model_file(path: &Path) -> Result<ModelSplitAnalysis, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if extension != "glb" && extension != "gltf" {
        return Ok(ModelSplitAnalysis {
            is_static: false,
            parts: Vec::new(),
            groups: Vec::new(),
        });
    }

    let gltf = gltf::Gltf::open(path).map_err(|e| format!("gltf error: {e}"))?;
    let document = gltf.document;
    let is_static = document.skins().next().is_none() && document.animations().next().is_none();
    let Some(scene) = document
        .default_scene()
        .or_else(|| document.scenes().next())
    else {
        return Ok(ModelSplitAnalysis {
            is_static,
            parts: Vec::new(),
            groups: Vec::new(),
        });
    };

    let mut parts = Vec::new();
    for root in scene.nodes() {
        walk_node(root, Mat4::IDENTITY, &mut parts);
    }
    let groups = if is_static && parts.len() > 1 {
        suggest_groups(&parts)
    } else if parts.is_empty() {
        Vec::new()
    } else {
        vec![parts.iter().map(|part| part.index).collect()]
    };
    Ok(ModelSplitAnalysis {
        is_static,
        parts,
        groups,
    })
}

fn walk_node(node: gltf::Node, parent_world: Mat4, out: &mut Vec<ModelSplitPart>) {
    let world = parent_world * node_local_matrix(&node);
    if let Some(mesh) = node.mesh() {
        let node_name = node.name().unwrap_or_default().to_string();
        let mesh_name = mesh.name().unwrap_or_default().to_string();
        let primitive_count = mesh.primitives().len();
        for (primitive_index, primitive) in mesh.primitives().enumerate() {
            let position = primitive
                .attributes()
                .find(|(semantic, _)| *semantic == gltf::Semantic::Positions)
                .map(|(_, accessor)| accessor);
            let (local_min, local_max) = position
                .as_ref()
                .map(accessor_bounds)
                .unwrap_or(([0.0; 3], [0.0; 3]));
            let (min, max) = transformed_bounds(world, local_min, local_max);
            let vertex_count = position.map(|accessor| accessor.count()).unwrap_or(0) as u64;
            let triangles = primitive
                .indices()
                .map(|indices| indices.count() as u64 / 3)
                .unwrap_or(vertex_count / 3);
            let material = primitive.material().name().map(str::to_string);
            let base_name =
                if let Some(material) = material.as_deref().filter(|name| !name.is_empty()) {
                    material.to_string()
                } else if !mesh_name.is_empty() {
                    mesh_name.clone()
                } else if !node_name.is_empty() {
                    node_name.clone()
                } else {
                    format!("Part {}", out.len() + 1)
                };
            let name = if primitive_count > 1 {
                if node_name.is_empty() {
                    format!("{base_name} #{}", primitive_index + 1)
                } else {
                    format!("{node_name} · {base_name} #{}", primitive_index + 1)
                }
            } else if !node_name.is_empty() && node_name != base_name {
                format!("{node_name} · {base_name}")
            } else {
                base_name
            };
            out.push(ModelSplitPart {
                index: out.len() as u32,
                name,
                node: node_name.clone(),
                material,
                triangles,
                min,
                max,
            });
        }
    }
    for child in node.children() {
        walk_node(child, world, out);
    }
}

/// `Accessor::min/max` llegan como `serde_json::Value`; los accessors de
/// posición siempre son VEC3 flotantes.
fn accessor_bounds(accessor: &gltf::Accessor) -> ([f32; 3], [f32; 3]) {
    let min = accessor
        .min()
        .and_then(|value| serde_json::from_value::<[f32; 3]>(value).ok())
        .unwrap_or([0.0; 3]);
    let max = accessor
        .max()
        .and_then(|value| serde_json::from_value::<[f32; 3]>(value).ok())
        .unwrap_or([0.0; 3]);
    (min, max)
}

fn node_local_matrix(node: &gltf::Node) -> Mat4 {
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

fn transformed_bounds(world: Mat4, min: [f32; 3], max: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let mut out_min = [f32::MAX; 3];
    let mut out_max = [f32::MIN; 3];
    for x in [min[0], max[0]] {
        for y in [min[1], max[1]] {
            for z in [min[2], max[2]] {
                let point = world.transform_point3(Vec3::new(x, y, z));
                for axis in 0..3 {
                    out_min[axis] = out_min[axis].min(point[axis]);
                    out_max[axis] = out_max[axis].max(point[axis]);
                }
            }
        }
    }
    (out_min, out_max)
}

fn part_center(part: &ModelSplitPart) -> Vec3 {
    Vec3::new(
        (part.min[0] + part.max[0]) * 0.5,
        (part.min[1] + part.max[1]) * 0.5,
        (part.min[2] + part.max[2]) * 0.5,
    )
}

fn aabb_gap(a: &ModelSplitPart, b: &ModelSplitPart) -> f32 {
    let mut distance_sq = 0.0;
    for axis in 0..3 {
        if a.max[axis] < b.min[axis] {
            let d = b.min[axis] - a.max[axis];
            distance_sq += d * d;
        } else if b.max[axis] < a.min[axis] {
            let d = a.min[axis] - b.max[axis];
            distance_sq += d * d;
        }
    }
    distance_sq.sqrt()
}

fn bounds_of(parts: &[ModelSplitPart]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for part in parts {
        for axis in 0..3 {
            min[axis] = min[axis].min(part.min[axis]);
            max[axis] = max[axis].max(part.max[axis]);
        }
    }
    (min, max)
}

/// Piezas que parecen el "tronco/base" de una variante: apoyan en el suelo,
/// ocupan buena parte de la altura y son más estrechas que el conjunto.
fn is_anchor(part: &ModelSplitPart, model_min: [f32; 3], model_max: [f32; 3]) -> bool {
    let height = (model_max[1] - model_min[1]).max(1e-4);
    let width = (model_max[0] - model_min[0]).max(1e-4);
    let depth = (model_max[2] - model_min[2]).max(1e-4);
    let part_height = part.max[1] - part.min[1];
    let part_width = part.max[0] - part.min[0];
    let part_depth = part.max[2] - part.min[2];
    // Un tronco puede quedar unos metros por encima del mínimo global si otra
    // variante tiene raíces más bajas; el 12 % de la altura da margen suficiente
    // sin confundir copas/ramas (que empiezan mucho más arriba).
    part.min[1] <= model_min[1] + height * 0.12
        && part_height >= height * 0.45
        && part_width <= width * 0.6
        && part_depth <= depth * 0.6
}

fn suggest_groups(parts: &[ModelSplitPart]) -> Vec<Vec<u32>> {
    let (model_min, model_max) = bounds_of(parts);
    let anchors: Vec<&ModelSplitPart> = parts
        .iter()
        .filter(|part| is_anchor(part, model_min, model_max))
        .collect();
    // Varias paredes de una casa también "apoyan y son altas": solo se tratan
    // como variantes si sus bases están separadas (troncos/postes distintos).
    let max_dim = (model_max[0] - model_min[0])
        .max(model_max[1] - model_min[1])
        .max(model_max[2] - model_min[2])
        .max(0.01);
    let anchors_are_separate = anchors.iter().enumerate().all(|(index, a)| {
        anchors
            .iter()
            .skip(index + 1)
            .all(|b| aabb_gap(a, b) > max_dim * 0.03)
    });
    if (2..=8).contains(&anchors.len()) && anchors_are_separate {
        let mut groups: Vec<Vec<u32>> = anchors.iter().map(|anchor| vec![anchor.index]).collect();
        for part in parts {
            if anchors.iter().any(|anchor| anchor.index == part.index) {
                continue;
            }
            let best = anchors
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    // El centro agrupa copas/ramas con su tronco; el hueco de
                    // AABB solo desempata modelos muy próximos.
                    part_center(part)
                        .distance_squared(part_center(a))
                        .total_cmp(&part_center(part).distance_squared(part_center(b)))
                        .then_with(|| aabb_gap(part, a).total_cmp(&aabb_gap(part, b)))
                })
                .map(|(index, _)| index)
                .unwrap_or(0);
            groups[best].push(part.index);
        }
        groups.retain(|group| !group.is_empty());
        groups.sort_by(|a, b| {
            let anchor_a = parts.iter().find(|part| part.index == a[0]);
            let anchor_b = parts.iter().find(|part| part.index == b[0]);
            match (anchor_a, anchor_b) {
                (Some(a), Some(b)) => part_center(a)
                    .x
                    .total_cmp(&part_center(b).x)
                    .then_with(|| part_center(a).z.total_cmp(&part_center(b).z)),
                _ => std::cmp::Ordering::Equal,
            }
        });
        for group in &mut groups {
            group.sort_unstable();
        }
        return groups;
    }

    // Sin anclas claras: agrupa por proximidad de AABBs. Si todo está conectado
    // (una sola variante/escena) devuelve un único grupo y se importa entero.
    spatial_clusters(parts).unwrap_or_else(|| vec![parts.iter().map(|part| part.index).collect()])
}

fn spatial_clusters(parts: &[ModelSplitPart]) -> Option<Vec<Vec<u32>>> {
    let (model_min, model_max) = bounds_of(parts);
    let max_dim = (model_max[0] - model_min[0])
        .max(model_max[1] - model_min[1])
        .max(model_max[2] - model_min[2])
        .max(0.01);
    let gap_limit = max_dim * 0.04;
    let mut parent: Vec<usize> = (0..parts.len()).collect();
    fn find(parent: &mut [usize], mut index: usize) -> usize {
        while parent[index] != index {
            parent[index] = parent[parent[index]];
            index = parent[index];
        }
        index
    }
    for a in 0..parts.len() {
        for b in (a + 1)..parts.len() {
            if aabb_gap(&parts[a], &parts[b]) <= gap_limit {
                let root_a = find(&mut parent, a);
                let root_b = find(&mut parent, b);
                if root_a != root_b {
                    parent[root_b] = root_a;
                }
            }
        }
    }
    let mut groups: std::collections::HashMap<usize, Vec<u32>> = std::collections::HashMap::new();
    for (index, part) in parts.iter().enumerate() {
        let root = find(&mut parent, index);
        groups.entry(root).or_default().push(part.index);
    }
    if groups.len() <= 1 {
        return None;
    }
    let mut groups: Vec<Vec<u32>> = groups.into_values().collect();
    groups.sort_by_key(|group| group[0]);
    Some(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(index: u32, name: &str, min: [f32; 3], max: [f32; 3]) -> ModelSplitPart {
        ModelSplitPart {
            index,
            name: name.to_string(),
            node: name.to_string(),
            material: None,
            triangles: 100,
            min,
            max,
        }
    }

    #[test]
    fn grounded_trunks_split_asset_pack_variants() {
        // Tres troncos apoyados a distintas alturas + copas/ramas repartidas.
        let parts = vec![
            part(0, "branches_a", [28.0, 4.8, -11.0], [50.0, 25.0, 11.0]),
            part(1, "trunk_a", [35.0, -2.5, -5.0], [43.0, 15.0, 5.0]),
            part(2, "trunk_b", [-4.0, -1.8, -5.0], [2.0, 14.0, 5.0]),
            part(3, "trunk_c", [16.0, 0.0, -1.0], [25.0, 13.0, 9.0]),
            part(4, "branches_c", [-10.0, 4.2, -11.0], [32.0, 23.0, 19.0]),
        ];
        let groups = suggest_groups(&parts);
        // Ordenadas de izquierda a derecha por el centro del tronco.
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0], vec![2]);
        assert_eq!(groups[1], vec![3, 4]);
        assert_eq!(groups[2], vec![0, 1]);
    }

    #[test]
    fn touching_tall_parts_do_not_split_a_building_into_variants() {
        // Dos paredes altas que se tocan: no son variantes independientes.
        let parts = vec![
            part(0, "wall_left", [-2.0, 0.0, -2.0], [0.0, 6.0, 2.0]),
            part(1, "wall_right", [0.0, 0.0, -2.0], [2.0, 6.0, 2.0]),
            part(2, "roof", [-2.0, 6.0, -2.0], [2.0, 7.0, 2.0]),
        ];
        let groups = suggest_groups(&parts);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn a_single_connected_model_stays_one_group() {
        let parts = vec![
            part(0, "body", [-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]),
            part(1, "detail", [0.2, 0.2, 0.2], [0.8, 1.0, 0.8]),
        ];
        let groups = suggest_groups(&parts);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0], vec![0, 1]);
    }
}
