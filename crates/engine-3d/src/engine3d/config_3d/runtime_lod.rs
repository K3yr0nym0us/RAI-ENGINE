//! LODs made after loading: the worker side step that completes model parts,
//! and lazy index-only LODs for every other mesh (terrain chunks, primitives,
//! figures, merged and sculpted geometry).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ash::vk;

use crate::engine3d::config_3d::mesh_3d::{CpuModelLod, CpuModelMeshPart};
use crate::engine3d::config_3d::{lod_policy, mesh_impostor, mesh_lod};
use crate::engine3d::mesh::Mesh;
use crate::engine3d::vulkan::GpuBuffer;

/// Main thread time spent per frame generating missing LODs.
const FRAME_BUDGET: Duration = Duration::from_millis(3);

/// Fills the LODs the asset lacks (or baked too weakly) and the vegetation
/// billboard. Heavy: call it from the loading threads.
pub fn prepare_model_lods(parts: &mut [CpuModelMeshPart]) {
    for part in parts.iter_mut() {
        let target = mesh_lod::target_triangles(part.indices.len() / 3, 2);
        if part.lods[1]
            .as_ref()
            .is_some_and(|lod| lod.indices.len() / 3 <= target * 2)
        {
            continue;
        }
        let lods = mesh_lod::static_lods(&part.vertices, &part.indices, part.alpha_mode != 0);
        for (slot, lod) in part.lods.iter_mut().zip(lods) {
            if let Some((vertices, indices)) = lod {
                *slot = Some(CpuModelLod { vertices, indices });
            }
        }
    }
    let impostor = mesh_impostor::for_model(parts).map(Arc::new);
    log_model_lods(parts, impostor.is_some());
    if let Some(first) = parts.first_mut() {
        first.impostor = impostor;
    }
}

/// What the simplification of a model achieved, to verify it.
fn log_model_lods(parts: &[CpuModelMeshPart], billboard: bool) {
    let mut triangles = [0usize; 3];
    for part in parts {
        let mut drawn = part.indices.len() / 3;
        triangles[0] += drawn;
        for (total, lod) in triangles[1..].iter_mut().zip(&part.lods) {
            drawn = lod.as_ref().map_or(drawn, |lod| lod.indices.len() / 3);
            *total += drawn;
        }
    }
    if triangles[0] < lod_policy::BILLBOARD_MIN_TRIANGLES {
        return;
    }
    let radius = mesh_impostor::model_extent(parts).max_element() * 0.5;
    let bucket = lod_policy::bucket(radius, triangles[0], lod_policy::STATIC_MIN_SCALE);
    log::info!(
        "[lod] modelo de {} partes y {radius:.2} m de radio: {} / {} / {} triángulos, \
         billboard: {}, distancias x{:.2}",
        parts.len(),
        triangles[0],
        triangles[1],
        triangles[2],
        if billboard { "sí" } else { "no" },
        lod_policy::scaled([1.0; 3], bucket)[0],
    );
}

pub struct RuntimeLod {
    /// Vertex buffer the indices belong to; a replaced mesh invalidates them.
    source: vk::Buffer,
    levels: [Option<(GpuBuffer, u32)>; 2],
}

/// Index buffer and count to draw `mesh` at `level`.
pub fn lod_indices<'a>(
    lods: &'a HashMap<usize, RuntimeLod>,
    mesh_idx: usize,
    mesh: &'a Mesh,
    level: u8,
) -> (&'a GpuBuffer, u32) {
    if level > 0
        && let Some(lod) = lods.get(&mesh_idx)
        && lod.source == mesh.vertex_buffer.buffer
    {
        let wanted = usize::from(level.min(2));
        if let Some((buffer, count)) = lod.levels[..wanted].iter().rev().flatten().next() {
            return (buffer, *count);
        }
    }
    (&mesh.index_buffer, mesh.index_count)
}

impl crate::engine3d::engine::State {
    /// Generates the missing LODs of meshes being drawn far away, within a
    /// per frame time budget.
    pub(crate) fn ensure_runtime_lods(&mut self, wanted: &[usize]) {
        let meshes = &self.meshes;
        self.runtime_lods.retain(|&idx, lod| {
            meshes
                .get(idx)
                .is_some_and(|mesh| mesh.vertex_buffer.buffer == lod.source)
        });
        let water = self
            .water
            .entity()
            .and_then(|id| self.world.get::<crate::engine3d::ecs::MeshComponent>(id))
            .map(|component| component.mesh_idx);
        let started = Instant::now();
        for &idx in wanted {
            if started.elapsed() >= FRAME_BUDGET {
                break;
            }
            if Some(idx) == water
                || self.water.mass.is_surface_mesh(idx)
                || self.runtime_lods.contains_key(&idx)
                || self.mesh_lod_variants.contains_key(&idx)
            {
                continue;
            }
            let Some(mesh) = self.meshes.get(idx) else {
                continue;
            };
            // Meshes with their own RT indices (ground) keep a fixed topology.
            let levels = if mesh.rt_index_buffer.is_some() {
                [None, None]
            } else {
                mesh_lod::index_lods(&mesh.rt_positions, &mesh.rt_indices).map(|indices| {
                    let indices = indices?;
                    let buffer = self
                        .vulkan
                        .create_buffers_with_data_device_local(&[(
                            bytemuck::cast_slice(&indices),
                            vk::BufferUsageFlags::INDEX_BUFFER,
                            "runtime-lod",
                        )])
                        .ok()?
                        .pop()?;
                    Some((buffer, indices.len() as u32))
                })
            };
            let source = mesh.vertex_buffer.buffer;
            self.runtime_lods.insert(idx, RuntimeLod { source, levels });
        }
    }
}
