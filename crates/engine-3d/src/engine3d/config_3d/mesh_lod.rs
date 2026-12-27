//! Pure CPU mesh simplification used by the bake (precook), the preload
//! workers and the runtime LODs.
//!
//! Solid geometry goes through `meshopt`. Alpha cutout foliage (many small
//! disconnected cards) cannot be edge-collapsed without destroying the leaves,
//! so it is *thinned* instead: a subset of the cards is kept untouched (same
//! UVs) and grown so the crown keeps roughly the same covered area.

use std::collections::HashMap;

use crate::engine3d::mesh::Vertex;

/// Parts below this triangle count are cheap enough to draw as they are.
pub const LOD_MIN_TRIANGLES: usize = 500;
/// `(fraction of LOD0, absolute triangle cap)` for LOD1 and LOD2.
pub const LOD_TARGETS: [(f32, usize); 2] = [(0.4, 80_000), (0.12, 20_000)];
/// Largest island still treated as a foliage card.
const CARD_MAX_TRIANGLES: usize = 64;
const FOLIAGE_MIN_CARDS: usize = 32;
/// Growth limit of the kept cards.
const CARD_MAX_SCALE: f32 = 4.0;

pub type LodMesh = (Vec<Vertex>, Vec<u32>);

pub fn target_triangles(source_triangles: usize, level: usize) -> usize {
    let (ratio, cap) = LOD_TARGETS[level.clamp(1, 2) - 1];
    ((source_triangles as f32 * ratio) as usize).min(cap).max(1)
}

fn valid(vertex_count: usize, indices: &[u32]) -> bool {
    indices.len() >= LOD_MIN_TRIANGLES * 3
        && indices.len().is_multiple_of(3)
        && indices.iter().all(|&i| (i as usize) < vertex_count)
}

fn simplify_indices(
    vertices: &[Vertex],
    indices: &[u32],
    target: usize,
    error: f32,
    options: meshopt::SimplifyOptions,
) -> Vec<u32> {
    let Ok(adapter) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(vertices),
        std::mem::size_of::<Vertex>(),
        0,
    ) else {
        return indices.to_vec();
    };
    meshopt::simplify(indices, &adapter, target * 3, error, options, None)
}

/// Solid geometry: border preserving first, then progressively more aggressive
/// while the result stays far from the target.
fn simplify_solid(vertices: &[Vertex], indices: &[u32], level: usize, target: usize) -> Vec<u32> {
    let mut out = simplify_indices(
        vertices,
        indices,
        target,
        0.02,
        meshopt::SimplifyOptions::LockBorder,
    );
    if out.len() / 3 > target * 3 / 2 {
        let error = if level == 1 { 0.05 } else { 0.15 };
        out = simplify_indices(
            vertices,
            indices,
            target,
            error,
            meshopt::SimplifyOptions::empty(),
        );
    }
    if level > 1
        && out.len() / 3 > target * 2
        && let Ok(adapter) = meshopt::VertexDataAdapter::new(
            bytemuck::cast_slice(vertices),
            std::mem::size_of::<Vertex>(),
            0,
        )
    {
        let sloppy = meshopt::simplify_sloppy(indices, &adapter, target * 3, 0.2, None);
        if !sloppy.is_empty() {
            out = sloppy;
        }
    }
    out
}

/// Index-only LODs over the same vertex buffer (terrain, primitives, merged and
/// sculpted meshes, skinned characters). Borders stay locked: no cracks
/// between neighbouring terrain chunks.
pub fn index_lods(positions: &[[f32; 3]], indices: &[u32]) -> [Option<Vec<u32>>; 2] {
    if !valid(positions.len(), indices) {
        return [None, None];
    }
    let Ok(adapter) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(positions),
        std::mem::size_of::<[f32; 3]>(),
        0,
    ) else {
        return [None, None];
    };
    let triangles = indices.len() / 3;
    [1, 2].map(|level| {
        let error = if level == 1 { 0.02 } else { 0.05 };
        let out = meshopt::simplify(
            indices,
            &adapter,
            target_triangles(triangles, level) * 3,
            error,
            meshopt::SimplifyOptions::LockBorder,
            None,
        );
        (!out.is_empty() && out.len() / 3 < triangles * 9 / 10).then_some(out)
    })
}

/// Connected components of a part, welding vertices that share a position.
struct Islands {
    cards: Vec<Vec<u32>>,
    solid: Vec<u32>,
    card_triangles: usize,
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

fn islands(vertices: &[Vertex], indices: &[u32]) -> Islands {
    let mut welded: HashMap<[u32; 3], u32> = HashMap::new();
    let ids: Vec<u32> = vertices
        .iter()
        .map(|v| {
            let next = welded.len() as u32;
            *welded.entry(v.position.map(f32::to_bits)).or_insert(next)
        })
        .collect();
    let mut parent: Vec<u32> = (0..welded.len() as u32).collect();
    for tri in indices.as_chunks::<3>().0 {
        let a = find(&mut parent, ids[tri[0] as usize]);
        for &other in &tri[1..] {
            let b = find(&mut parent, ids[other as usize]);
            parent[b as usize] = a;
        }
    }
    let mut slot: HashMap<u32, usize> = HashMap::new();
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for tri in indices.as_chunks::<3>().0 {
        let root = find(&mut parent, ids[tri[0] as usize]);
        let index = *slot.entry(root).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[index].extend_from_slice(tri);
    }
    let mut out = Islands {
        cards: Vec::new(),
        solid: Vec::new(),
        card_triangles: 0,
    };
    for group in groups {
        if group.len() / 3 <= CARD_MAX_TRIANGLES {
            out.card_triangles += group.len() / 3;
            out.cards.push(group);
        } else {
            out.solid.extend(group);
        }
    }
    out
}

fn is_foliage_islands(islands: &Islands, triangles: usize) -> bool {
    islands.cards.len() >= FOLIAGE_MIN_CARDS && islands.card_triangles * 4 >= triangles
}

/// Alpha tested part made of many small cards (leaves, grass, needles).
pub fn is_foliage(vertices: &[Vertex], indices: &[u32], cutout: bool) -> bool {
    cutout && valid(vertices.len(), indices) && {
        let found = islands(vertices, indices);
        is_foliage_islands(&found, indices.len() / 3)
    }
}

fn triangle_area(vertices: &[Vertex], tri: &[u32; 3]) -> f32 {
    let [a, b, c] = tri.map(|i| glam::Vec3::from_array(vertices[i as usize].position));
    (b - a).cross(c - a).length() * 0.5
}

/// Appends the vertices referenced by `indices`, scaled around `pivot`.
fn append(
    out: &mut LodMesh,
    vertices: &[Vertex],
    indices: &[u32],
    remap: &mut HashMap<u32, u32>,
    pivot: glam::Vec3,
    scale: f32,
) {
    remap.clear();
    for &index in indices {
        let next = out.0.len() as u32;
        let slot = *remap.entry(index).or_insert_with(|| {
            let mut vertex = vertices[index as usize];
            let position = glam::Vec3::from_array(vertex.position);
            vertex.position = (pivot + (position - pivot) * scale).to_array();
            out.0.push(vertex);
            next
        });
        out.1.push(slot);
    }
}

fn thin_foliage(vertices: &[Vertex], found: &Islands, level: usize, target: usize) -> LodMesh {
    let total = found.card_triangles + found.solid.len() / 3;
    let card_target = (target * found.card_triangles / total.max(1)).max(1);
    let mut order: Vec<usize> = (0..found.cards.len()).collect();
    // Deterministic shuffle so the kept cards spread over the whole crown.
    order.sort_by_key(|&i| (i as u32).wrapping_mul(0x9E37_79B1));
    let area = |island: &[u32]| -> f32 {
        island
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| triangle_area(vertices, tri))
            .sum()
    };
    let total_area: f32 = found.cards.iter().map(|island| area(island)).sum();
    let mut kept = Vec::new();
    let mut kept_triangles = 0;
    let mut kept_area = 0.0;
    for index in order {
        if kept_triangles >= card_target {
            break;
        }
        kept_triangles += found.cards[index].len() / 3;
        kept_area += area(&found.cards[index]);
        kept.push(index);
    }
    let scale = if kept_area > 0.0 {
        (total_area / kept_area).sqrt().clamp(1.0, CARD_MAX_SCALE)
    } else {
        1.0
    };
    let mut out: LodMesh = (Vec::new(), Vec::new());
    let mut remap = HashMap::new();
    for index in kept {
        let island = &found.cards[index];
        let pivot = island
            .iter()
            .map(|&i| glam::Vec3::from_array(vertices[i as usize].position))
            .sum::<glam::Vec3>()
            / island.len() as f32;
        append(&mut out, vertices, island, &mut remap, pivot, scale);
    }
    if !found.solid.is_empty() {
        let solid_target = target.saturating_sub(card_target).max(1);
        let solid = simplify_solid(vertices, &found.solid, level, solid_target);
        append(
            &mut out,
            vertices,
            &solid,
            &mut remap,
            glam::Vec3::ZERO,
            1.0,
        );
    }
    out
}

/// LOD1 and LOD2 of a static model part, each with its own compact vertices.
/// `cutout` is true for glTF MASK/BLEND materials.
pub fn static_lods(vertices: &[Vertex], indices: &[u32], cutout: bool) -> [Option<LodMesh>; 2] {
    if !valid(vertices.len(), indices) {
        return [None, None];
    }
    let triangles = indices.len() / 3;
    let foliage = cutout
        .then(|| islands(vertices, indices))
        .filter(|found| is_foliage_islands(found, triangles));
    [1, 2].map(|level| {
        let target = target_triangles(triangles, level);
        let mesh = match &foliage {
            Some(found) => thin_foliage(vertices, found, level, target),
            None => {
                let simplified = simplify_solid(vertices, indices, level, target);
                let mut mesh: LodMesh = (Vec::new(), Vec::new());
                append(
                    &mut mesh,
                    vertices,
                    &simplified,
                    &mut HashMap::new(),
                    glam::Vec3::ZERO,
                    1.0,
                );
                mesh
            }
        };
        (!mesh.1.is_empty() && mesh.1.len() / 3 < triangles * 9 / 10).then_some(mesh)
    })
}

#[cfg(test)]
mod tests;
