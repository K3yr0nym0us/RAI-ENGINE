//! Recolección de instancias RT, hash de escena y construcción del TLAS.

use super::*;

/// Instancia trazable (una entidad), compartida por el BVH software y el TLAS hardware.
#[derive(Clone, Copy)]
pub struct RtInstanceRecord {
    pub mesh_idx: usize,
    pub entity_id: crate::engine3d::ecs::EntityId,
    pub transform: Mat4,
    pub probe_layer: i32,
    /// Per-instance linear albedo factor; used for flat-coloured figures that
    /// share the white layer.
    pub base_color: [f32; 3],
}

fn push_rt_records(
    state: &State,
    batch: &SceneInstanceBatch,
    instance_count: usize,
    out: &mut Vec<RtInstanceRecord>,
) {
    let Some(mesh) = state.meshes.get(batch.mesh_idx) else {
        return;
    };
    if mesh.rt_indices.len() < 3 {
        return;
    }
    let count = instance_count
        .min(batch.instances.len())
        .min(batch.entity_ids.len());
    for (inst, entity_id) in batch.instances[..count]
        .iter()
        .zip(batch.entity_ids[..count].iter())
    {
        out.push(RtInstanceRecord {
            mesh_idx: batch.mesh_idx,
            entity_id: *entity_id,
            transform: Mat4::from_cols_array_2d(&inst.model),
            probe_layer: inst.tex_layer_pad[2] as i32,
            base_color: [
                inst.base_color_factor[0],
                inst.base_color_factor[1],
                inst.base_color_factor[2],
            ],
        });
    }
}

/// Textura de la pieza trazada: la entidad puede tener varias mallas
/// (`StaticModelParts`) y cada una usa su propio material.
fn rt_instance_tex_idx(state: &State, rec: &RtInstanceRecord) -> usize {
    let primary = state.world.get::<MeshComponent>(rec.entity_id);
    if let Some(mesh) = primary
        && mesh.mesh_idx == rec.mesh_idx
    {
        return mesh.tex_idx;
    }
    if let Some(parts) = state
        .world
        .get::<crate::engine3d::ecs::StaticModelParts>(rec.entity_id)
        && let Some(part) = parts.parts.iter().find(|part| {
            part.mesh_idx == rec.mesh_idx
                || (1..=2)
                    .any(|level| state.lod_mesh_idx_for(part.mesh_idx, level) == Some(rec.mesh_idx))
        })
    {
        return part.tex_idx;
    }
    primary.map(|mesh| mesh.tex_idx).unwrap_or(0)
}

pub fn collect_rt_instances(
    state: &State,
    opaque: &[SceneInstanceBatch],
    opaque_no_shadow: &[SceneInstanceBatch],
) -> Vec<RtInstanceRecord> {
    let mut out = Vec::new();
    for batch in opaque {
        push_rt_records(state, batch, batch.forward_count, &mut out);
    }
    for batch in opaque_no_shadow {
        push_rt_records(state, batch, batch.instances.len(), &mut out);
    }
    out
}

pub fn rt_scene_hash(state: &State, records: &[RtInstanceRecord]) -> u64 {
    let mut hasher = DefaultHasher::new();
    // La calidad de BVH forma parte del blob: al cambiar de tier hay que reconstruirlo.
    state.rt_tier.wire().hash(&mut hasher);
    records.len().hash(&mut hasher);
    for rec in records {
        rec.entity_id.hash(&mut hasher);
        rec.mesh_idx.hash(&mut hasher);
        rec.probe_layer.hash(&mut hasher);
        for column in rec.transform.to_cols_array() {
            column.to_bits().hash(&mut hasher);
        }
        rt_instance_tex_idx(state, rec).hash(&mut hasher);
        for value in rec.base_color {
            value.to_bits().hash(&mut hasher);
        }
        if let Some(pbr) = state.world.get::<SurfacePbr>(rec.entity_id) {
            pbr.roughness.to_bits().hash(&mut hasher);
            pbr.metallic.to_bits().hash(&mut hasher);
            pbr.ior.to_bits().hash(&mut hasher);
            pbr.opacity.to_bits().hash(&mut hasher);
        }
    }
    // La geometría skinned no está en `records` (se deforma en CPU y se cachea), así que su
    // refresco entra en el hash por tick: el BVH se reconstruye cuando cambia la pose cacheada y
    // no en los frames intermedios.
    if !state.rt_skinned_triangles.is_empty() {
        (state.rt_skinned_tick / SKINNED_TRACE_REFRESH_FRAMES.max(1)).hash(&mut hasher);
    }
    hasher.finish()
}

pub fn rt_material(state: &State, rec: &RtInstanceRecord) -> RtMaterialGpu {
    let tex_idx = rt_instance_tex_idx(state, rec);
    let albedo = if state.figure_tex_uses_flat_color(tex_idx) {
        rec.base_color
    } else {
        state
            .tex_layer_albedo
            .get(tex_idx)
            .copied()
            .unwrap_or([0.75, 0.75, 0.75])
    };
    let (roughness, metallic, ior, dielectric) =
        if let Some(pbr) = state.world.get::<SurfacePbr>(rec.entity_id) {
            (pbr.roughness, pbr.metallic, pbr.ior.max(0.0), pbr.ior > 1.0)
        } else {
            (0.5, 0.0, 1.5, false)
        };
    RtMaterialGpu {
        albedo: [
            albedo[0],
            albedo[1],
            albedo[2],
            f32::from_bits(u32::from(dielectric)),
        ],
        pbr: [roughness, metallic, ior, tex_idx as f32],
        probe: [rec.probe_layer as f32, 0.0, 0.0, 0.0],
    }
}

/// Triángulos en espacio mundo + materiales por instancia → BVH y buffers GPU.
pub fn build_rt_scene(state: &State, records: &[RtInstanceRecord]) -> RtSceneBlob {
    let mut triangles: Vec<RtTriangle> = Vec::new();
    let mut materials: Vec<RtMaterialGpu> = Vec::with_capacity(records.len());
    for (slot, rec) in records.iter().enumerate() {
        let slot = slot as u32;
        materials.push(rt_material(state, rec));
        let Some(mesh) = state.meshes.get(rec.mesh_idx) else {
            continue;
        };
        let positions = &mesh.rt_positions;
        let uvs = &mesh.rt_uvs;
        for chunk in mesh.rt_indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (chunk[0] as usize, chunk[1] as usize, chunk[2] as usize);
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                continue;
            }
            let v0 = rec
                .transform
                .transform_point3(GlamVec3::from_array(positions[i0]));
            let v1 = rec
                .transform
                .transform_point3(GlamVec3::from_array(positions[i1]));
            let v2 = rec
                .transform
                .transform_point3(GlamVec3::from_array(positions[i2]));
            triangles.push(RtTriangle {
                v0,
                v1,
                v2,
                uv0: uvs.get(i0).copied().unwrap_or([0.0, 0.0]),
                uv1: uvs.get(i1).copied().unwrap_or([0.0, 0.0]),
                uv2: uvs.get(i2).copied().unwrap_or([0.0, 0.0]),
                material_slot: slot,
            });
        }
    }
    // Geometría skinned ya deformada (pose del personaje en el último refresco). Sus materiales se
    // añadieron después de los de los lotes estáticos, así que se les corre el índice.
    let skinned_base = materials.len() as u32;
    for triangle in &state.rt_skinned_triangles {
        let mut triangle = *triangle;
        triangle.material_slot += skinned_base;
        triangles.push(triangle);
    }
    materials.extend(state.rt_skinned_materials.iter().copied());
    let leaf = crate::engine3d::bvh::bvh_leaf_for_rt_tier(state.rt_tier);
    let (nodes, gpu_triangles) = crate::engine3d::bvh::build_bvh_with_quality(triangles, leaf);
    RtSceneBlob::from_parts(&nodes, &gpu_triangles, &materials)
}

/// Materiales HW RT en el mismo orden que `build_rt_scene`, sin deformar triángulos ni BVH.
/// `prefix` son los de los primeros registros, ya empaquetados.
pub fn pack_rt_materials(
    state: &State,
    prefix: &[RtMaterialGpu],
    records: &[RtInstanceRecord],
) -> Vec<RtMaterialGpu> {
    let mut materials = prefix.to_vec();
    materials.extend(records.iter().map(|rec| rt_material(state, rec)));
    materials.extend(state.rt_skinned_materials.iter().copied());
    materials
}

/// Trazable data of the static batches, redone only when they are reassembled.
#[derive(Default)]
pub(crate) struct RtStaticCache {
    stamp: Option<(Option<(u64, u64)>, bool)>,
    pub records: Vec<RtInstanceRecord>,
    /// Filled for hardware ray tracing.
    pub materials: Vec<RtMaterialGpu>,
    /// Filled for the software BVH.
    pub hash: u64,
}

impl RtStaticCache {
    pub fn refresh(
        &mut self,
        state: &State,
        assembly: Option<(u64, u64)>,
        batches: &PartitionedBatches,
        hw_rt: bool,
    ) {
        let stamp = Some((assembly, hw_rt));
        if self.stamp == stamp {
            return;
        }
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("scene/rt_static");
        self.stamp = stamp;
        self.records = collect_rt_instances(state, &batches.opaque, &batches.opaque_no_shadow);
        self.materials.clear();
        self.hash = 0;
        if hw_rt {
            let records = &self.records;
            self.materials
                .extend(records.iter().map(|rec| rt_material(state, rec)));
        } else {
            self.hash = rt_scene_hash(state, &self.records);
        }
    }
}

/// Mat4 (column-major) → transform 3×4 row-major que espera el TLAS.
pub fn mat4_to_tlas_transform(matrix: Mat4) -> [f32; 12] {
    let c = matrix.to_cols_array();
    [
        c[0], c[4], c[8], c[12], c[1], c[5], c[9], c[13], c[2], c[6], c[10], c[14],
    ]
}
