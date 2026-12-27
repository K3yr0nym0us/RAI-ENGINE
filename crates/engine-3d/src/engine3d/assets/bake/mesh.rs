use rai_engine_core::assets::{BakeMeshPart, BakeSkinnedPart};

use crate::engine3d::config_3d::mesh_3d::CpuModelMeshPart;
use crate::engine3d::mesh::{SkinnedVertex, Vertex};

/// Cuánto puede degradar el overdraw optimizer la eficiencia de la caché de
/// vértices a cambio de reducir solapamiento (1.05 = hasta 5 %).
pub(super) const OVERDRAW_THRESHOLD: f32 = 1.05;

/// Reordena una parte para la GPU con meshoptimizer: fusión de duplicados →
/// caché de vértices → overdraw → fetch de vértices. No cambia topología,
/// posiciones ni material: solo el orden de los índices y el de los vértices.
/// Si la parte trae índices fuera de rango se omite la optimización: meshoptimizer
/// valida con `assert` y leería fuera del buffer.
pub(super) fn optimize_part_gpu_order<T: bytemuck::Pod>(
    vertices: &mut Vec<T>,
    indices: &mut [u32],
) {
    if vertices.is_empty() || indices.len() < 3 || !indices.len().is_multiple_of(3) {
        return;
    }
    if indices.iter().any(|&i| i as usize >= vertices.len()) {
        log::warn!(
            "[bake] meshopt omitido: índice fuera de rango ({} vértices)",
            vertices.len()
        );
        return;
    }

    // El FBX llega sin indexar (un vértice por esquina) y el glTF puede repetir
    // atributos idénticos: fusionarlos antes de optimizar deja el buffer del
    // tamaño real del modelo. `remap` vale `~0` en los vértices sin usar.
    let (unique, remap) = meshopt::generate_vertex_remap(vertices.as_slice(), Some(&*indices));
    if unique < vertices.len() {
        let remapped_indices = meshopt::remap_index_buffer(Some(&*indices), vertices.len(), &remap);
        let mut compacted: Vec<T> = Vec::with_capacity(unique);
        compacted.resize(unique, vertices[0]);
        for (index, vertex) in vertices.iter().enumerate() {
            let target = remap[index] as usize;
            if target < unique {
                compacted[target] = *vertex;
            }
        }
        *vertices = compacted;
        indices.copy_from_slice(&remapped_indices);
    }

    let vertex_count = vertices.len();
    meshopt::optimize_vertex_cache_in_place(indices, vertex_count);

    // Overdraw necesita el offset de `position`, que es el primer campo en
    // `StaticMeshVertex` y `SkinnedMeshVertex`.
    if let Ok(adapter) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(vertices.as_slice()),
        std::mem::size_of::<T>(),
        0,
    ) {
        meshopt::optimize_overdraw_in_place(indices, &adapter, OVERDRAW_THRESHOLD);
    }

    let unique = meshopt::optimize_vertex_fetch_in_place(indices, vertices);
    vertices.truncate(unique);
}

pub(super) fn part_to_bake(part: &CpuModelMeshPart, part_index: u16) -> BakeMeshPart {
    let mut vertices: Vec<rai_engine_core::assets::StaticMeshVertex> = part
        .vertices
        .iter()
        .map(|v| rai_engine_core::assets::StaticMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
        })
        .collect();
    let mut indices = part.indices.clone();
    optimize_part_gpu_order(&mut vertices, &mut indices);
    let lods = bake_static_lods(&vertices, &indices, part.alpha_mode != 0);
    BakeMeshPart {
        part_index,
        material_index: part.material_index,
        forward_xz: [part.forward_xz.x, part.forward_xz.y],
        local_bounds: part.local_bounds,
        vertices,
        indices,
        lods,
    }
}

/// Precooks LOD1/LOD2 with the runtime simplifier (`mesh_lod`).
pub(super) fn bake_static_lods(
    vertices: &[rai_engine_core::assets::StaticMeshVertex],
    indices: &[u32],
    cutout: bool,
) -> [Option<rai_engine_core::assets::BakeLod>; 2] {
    // `StaticMeshVertex` and `Vertex` share their Pod layout.
    let vertices: &[Vertex] = bytemuck::cast_slice(vertices);
    crate::engine3d::config_3d::mesh_lod::static_lods(vertices, indices, cutout).map(|lod| {
        lod.map(|(vertices, indices)| rai_engine_core::assets::BakeLod {
            vertices: bytemuck::cast_vec(vertices),
            indices,
        })
    })
}

pub(super) fn skinned_part_to_bake(
    name: &str,
    material_index: u32,
    part_index: u16,
    vertices: &[SkinnedVertex],
    indices: &[u32],
) -> BakeSkinnedPart {
    let mut verts: Vec<rai_engine_core::assets::SkinnedMeshVertex> = vertices
        .iter()
        .map(|v| rai_engine_core::assets::SkinnedMeshVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
            joints: v.joints,
            weights: v.weights,
        })
        .collect();
    let mut indices = indices.to_vec();
    optimize_part_gpu_order(&mut verts, &mut indices);
    BakeSkinnedPart {
        part_index,
        name: name.to_string(),
        material_index,
        vertices: verts,
        indices,
    }
}
