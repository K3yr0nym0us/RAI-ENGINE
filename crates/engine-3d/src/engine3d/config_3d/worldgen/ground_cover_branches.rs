//! Ramas secas de la cobertura del suelo: el modelo `dry_branches_medium_01`
//! de la librería de modelos del motor trae tres ramas sueltas, y cada una es
//! una forma.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use glam::Vec3;

use crate::engine3d::config_3d::mesh_lod::static_lods;
use crate::engine3d::config_3d::model_asset::{MaterialTextureCpu, import_gltf_uncached};
use crate::engine3d::mesh::Vertex;

/// Ramas sueltas del modelo.
pub(super) const BRANCH_SHAPES: usize = 3;
/// Ruta del modelo dentro de `assets/models-library/`.
pub(super) const BRANCH_MODEL: &str =
    "environment/dry_branches_medium_01/dry_branches_medium_01.gltf";

pub(super) type Geometry = (Vec<Vertex>, Vec<u32>);

pub(super) struct Branches {
    /// Malla de cerca y de lejos de cada rama, de largo 1 y apoyada en `y = 0`.
    pub shapes: [[Geometry; 2]; BRANCH_SHAPES],
    pub albedo: Arc<MaterialTextureCpu>,
    pub normal: Arc<MaterialTextureCpu>,
}

/// Lee el modelo y simplifica cada rama con los LOD del engine.
pub(super) fn load(path: &Path) -> Result<Branches, String> {
    let file = import_gltf_uncached(path)?;
    let part = crate::engine3d::config_3d::mesh_3d::load_gltf_cpu_from_file(&file, None)?
        .into_iter()
        .next()
        .ok_or("el modelo no tiene mallas")?;
    let normal = part.normal_texture.ok_or("el modelo no tiene normales")?;
    let mut islands = islands(&part.vertices, &part.indices);
    if islands.len() < BRANCH_SHAPES {
        return Err(format!("se esperaban {BRANCH_SHAPES} ramas"));
    }
    islands.sort_by_key(|(_, indices)| std::cmp::Reverse(indices.len()));
    let mut shapes: [[Geometry; 2]; BRANCH_SHAPES] = Default::default();
    for (shape, mut island) in shapes.iter_mut().zip(islands) {
        unit_size(&mut island.0);
        let [near, far] = static_lods(&island.0, &island.1, false);
        let near = near.unwrap_or(island);
        let far = far.unwrap_or_else(|| near.clone());
        *shape = [near, far];
    }
    Ok(Branches {
        shapes,
        albedo: part.texture,
        normal,
    })
}

/// Trozos conectados de una malla, cada uno con sus vértices. Las costuras de
/// UV (posiciones repetidas) no separan.
pub(super) fn islands(vertices: &[Vertex], indices: &[u32]) -> Vec<Geometry> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..vertices.len()).collect();
    let mut welded = HashMap::new();
    for (i, vertex) in vertices.iter().enumerate() {
        let same = *welded.entry(vertex.position.map(f32::to_bits)).or_insert(i);
        let (a, b) = (root(&mut parent, i), root(&mut parent, same));
        parent[a] = b;
    }
    let triangles: Vec<&[u32; 3]> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().all(|&i| (i as usize) < vertices.len()))
        .collect();
    for triangle in &triangles {
        for &other in &triangle[1..] {
            let a = root(&mut parent, triangle[0] as usize);
            let b = root(&mut parent, other as usize);
            parent[a] = b;
        }
    }
    let mut found: Vec<Geometry> = Vec::new();
    let mut island_of = HashMap::new();
    let mut moved = HashMap::new();
    for triangle in triangles {
        let key = root(&mut parent, triangle[0] as usize);
        let island = *island_of.entry(key).or_insert_with(|| {
            found.push(Geometry::default());
            found.len() - 1
        });
        let (out_vertices, out_indices) = &mut found[island];
        for &index in triangle {
            let new = *moved.entry(index).or_insert_with(|| {
                out_vertices.push(vertices[index as usize]);
                out_vertices.len() as u32 - 1
            });
            out_indices.push(new);
        }
    }
    found
}

/// Centra la pieza, la apoya en `y = 0` y deja su mayor lado horizontal en 1.
pub(super) fn unit_size(vertices: &mut [Vertex]) {
    let (min, max) = vertices.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(min, max), v| {
            let p = Vec3::from_array(v.position);
            (min.min(p), max.max(p))
        },
    );
    let scale = 1.0 / (max.x - min.x).max(max.z - min.z).max(1.0e-4);
    let base = Vec3::new((min.x + max.x) * 0.5, min.y, (min.z + max.z) * 0.5);
    for vertex in vertices {
        vertex.position = ((Vec3::from_array(vertex.position) - base) * scale).to_array();
    }
}
