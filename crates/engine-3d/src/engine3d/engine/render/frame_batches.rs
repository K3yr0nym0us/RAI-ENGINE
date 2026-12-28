use super::*;
use crate::engine3d::config_3d::lod_transition::{fade_in_code, fade_out_code};
use crate::engine3d::config_3d::model_lod::{BILLBOARD_LEVEL, lod_distance};
use crate::engine3d::config_3d::runtime_lod::lod_indices;

pub(super) fn build_static_mesh_batches<'a>(
    meshes: &'a [crate::engine3d::mesh::Mesh],
    lods: &'a std::collections::HashMap<usize, crate::engine3d::config_3d::runtime_lod::RuntimeLod>,
    partitioned: &'a PartitionedBatches,
    ghost_instances: &'a [(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )],
) -> (Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>) {
    #[cfg(feature = "profiling")]
    puffin::profile_scope!("build_static_mesh_batches");
    let mut static_batches: Vec<MeshBatch> = Vec::new();
    let mut shadow_static_batches: Vec<MeshBatch> = Vec::new();
    for b in &partitioned.opaque {
        let Some(mesh) = meshes.get(b.mesh_idx) else {
            continue;
        };
        let (index, index_count) = lod_indices(lods, b.mesh_idx, mesh, b.lod);
        if b.forward_count > 0 {
            let instances = &b.instances[..b.forward_count];
            static_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index,
                index_count,
                instances: bytemuck::cast_slice(instances),
                instance_count: instances.len() as u32,
                albedo: b.albedo,
            });
        }
        shadow_static_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index,
            index_count,
            instances: bytemuck::cast_slice(&b.instances),
            instance_count: b.instances.len() as u32,
            albedo: b.albedo,
        });
    }
    for b in &partitioned.opaque_no_shadow {
        let Some(mesh) = meshes.get(b.mesh_idx) else {
            continue;
        };
        let (index, index_count) = lod_indices(lods, b.mesh_idx, mesh, b.lod);
        static_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index,
            index_count,
            instances: bytemuck::cast_slice(&b.instances),
            instance_count: b.instances.len() as u32,
            albedo: b.albedo,
        });
    }
    let mut static_transparent_batches: Vec<MeshBatch> = Vec::new();
    for b in &partitioned.transparent {
        let Some(mesh) = meshes.get(b.mesh_idx) else {
            continue;
        };
        let (index, index_count) = lod_indices(lods, b.mesh_idx, mesh, b.lod);
        let instances_bytes = bytemuck::cast_slice(&b.instances);
        static_transparent_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index,
            index_count,
            instances: instances_bytes,
            instance_count: b.instances.len() as u32,
            albedo: b.albedo,
        });
    }
    // Fantasma de colocación (quick build / plano): entra por el pase blend.
    // Los instancias deben vivir hasta que se consuman los lotes.
    for (mesh_idx, ghost, albedo) in ghost_instances {
        let Some(mesh) = meshes.get(*mesh_idx) else {
            continue;
        };
        static_transparent_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index: &mesh.index_buffer,
            index_count: mesh.index_count,
            instances: bytemuck::cast_slice(std::slice::from_ref(ghost)),
            instance_count: 1,
            albedo: *albedo,
        });
    }

    (
        static_batches,
        shadow_static_batches,
        static_transparent_batches,
    )
}

impl State {
    pub(super) fn collect_particle_batches(
        &mut self,
        eye: [f32; 3],
    ) -> Vec<crate::engine3d::vulkan::ParticleBatch> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("collect_particle_batches");
        self.sync_sun_particles();
        self.particles
            .batches(self.delta_time, eye)
            .into_iter()
            .map(|batch| crate::engine3d::vulkan::ParticleBatch {
                id: batch.id,
                max_particles: batch.max_particles,
                spawn: batch.spawn,
                reset: batch.reset,
                next_spawn: batch.next_spawn,
                dt: batch.dt,
                seed: batch.seed,
                read_is_a: batch.read_is_a,
                blend_alpha: batch.blend_alpha,
                wboit: batch.wboit,
                soft: batch.soft,
                softness: batch.softness,
                params: batch.params,
            })
            .collect()
    }

    /// Level of every animated model, with the same hysteresis as the static
    /// ones; index-only LODs switch without a cross-fade. Call it after
    /// collect_scene_partitioned, which starts the LOD frame.
    pub(super) fn skinned_lod_levels(
        &mut self,
        eye: GlamVec3,
    ) -> std::collections::HashMap<crate::engine3d::ecs::EntityId, u8> {
        let distances: Vec<_> = self
            .model_animation_bindings
            .keys()
            .filter_map(|&id| {
                let transform = self.world.get::<crate::engine3d::ecs::Transform>(id)?;
                let (center, half) = self.entity_world_pick_aabb(id, transform);
                Some((id, lod_distance(center, half, eye)))
            })
            .collect();
        let (thresholds, levels) = self.lod_thresholds();
        let now = std::time::Instant::now();
        distances
            .into_iter()
            .map(|(id, distance)| {
                let thresholds = &thresholds[..levels.min(2)];
                let choice = self.lod_transitions.update(id, distance, thresholds, now);
                (id, choice.level as u8)
            })
            .collect()
    }

    pub(super) fn collect_scene_partitioned(
        &mut self,
        frustum_vp: &Mat4,
        eye: GlamVec3,
        light_dir: GlamVec3,
        caster_margin: f32,
        probe_fields: &[crate::engine3d::probe_registry::ProbeField],
    ) -> PartitionedBatches {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("collect_scene_partitioned");
        let mut scratch = std::mem::take(&mut self.scene_batch_scratch);
        let mut staged = std::mem::take(&mut scratch.staged);
        let mut entities = std::mem::take(&mut scratch.entities);
        let mut far = std::mem::take(&mut scratch.far);
        let mut forward_ids = std::mem::take(&mut scratch.forward_ids);
        staged.clear();
        entities.clear();
        far.clear();
        forward_ids.clear();
        let mut bounds = Default::default();
        // Frustum planes, typed storages and the light margin are frame
        // invariants: resolve them once instead of per entity.
        let frustum = FrustumPlanes::from_view_proj(frustum_vp);
        let shadow_grow = {
            let dir = light_dir.normalize_or_zero();
            caster_margin.max(0.0) * dir.abs()
        };
        let hidden_storage = self.world.storage::<crate::engine3d::ecs::Hidden>();
        let names_storage = self.world.storage::<crate::engine3d::ecs::NameComponent>();
        let local_aabb_storage = self.world.storage::<crate::engine3d::ecs::MeshLocalAabb>();
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/stage");
            for (id, mc, t) in self
                .world
                .query2::<crate::engine3d::ecs::MeshComponent, crate::engine3d::ecs::Transform>()
            {
                if (!self.model_animation_bindings.is_empty()
                    && self.model_animation_bindings.contains_key(&id))
                    || hidden_storage.is_some_and(|storage| storage.get(id).is_some())
                {
                    continue;
                }
                // Los fantasmas de colocación los dibuja su overlay translúcido: si
                // entraran aquí saldrían también opacos (sólido + semitransparente).
                if self.quick_build_ghost_id == Some(id) || self.plane_tool_ghost_id == Some(id) {
                    continue;
                }
                let is_ground = names_storage
                    .and_then(|storage| storage.get(id))
                    .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
                let (mesh_center, mesh_half) = if is_ground {
                    (t.position, t.scale.abs() * 0.5)
                } else {
                    self.entity_world_pick_aabb_with_storage(id, t, &mut bounds, local_aabb_storage)
                };
                if !is_ground
                    && !self
                        .world_bounds_3d
                        .intersects_world_aabb(mesh_center, mesh_half)
                {
                    continue;
                }
                let strict = is_ground || frustum.intersects_aabb(mesh_center, mesh_half);
                let caster =
                    is_ground || frustum.intersects_aabb(mesh_center, mesh_half + shadow_grow);
                if !strict && !caster {
                    continue;
                }
                let distance = (!is_ground).then(|| lod_distance(mesh_center, mesh_half, eye));
                staged.push((id, mc.mesh_idx, mc.tex_idx, t.to_matrix(), distance, strict));
            }
        }

        self.lod_transitions.begin_frame();
        let now = std::time::Instant::now();
        let (thresholds, levels) = self.lod_thresholds();
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/lod");
            if forward_ids.capacity() < staged.len() {
                forward_ids.reserve(staged.len());
            }
            for (id, mesh_idx, tex_idx, model, distance, strict) in staged.drain(..) {
                if strict {
                    forward_ids.insert(id);
                }
                let Some(distance) = distance else {
                    entities.push((id, mesh_idx, tex_idx, model, 0, 0.0));
                    continue;
                };
                // Only vegetation models have a billboard; the rest stop at LOD 2.
                let billboard = self.billboards.get(&mesh_idx).map(|b| b.albedo_tex);
                let count = levels.min(if billboard.is_some() { 3 } else { 2 });
                let choice = self
                    .lod_transitions
                    .update(id, distance, &thresholds[..count], now);
                let entry = |level: usize, fade: f32| {
                    let simplified = (level > 0)
                        .then(|| self.lod_mesh_idx_for(mesh_idx, level))
                        .flatten()
                        .unwrap_or(mesh_idx);
                    let tex = match billboard {
                        Some(billboard) if level == BILLBOARD_LEVEL => billboard,
                        _ => tex_idx,
                    };
                    (id, simplified, tex, model, level as i32, fade)
                };
                match choice.fading {
                    Some((from, progress)) => {
                        let keeps_shadow = choice.level == BILLBOARD_LEVEL;
                        entities.push(entry(choice.level, fade_in_code(progress)));
                        entities.push(entry(from, fade_out_code(progress, keeps_shadow)));
                    }
                    None => entities.push(entry(choice.level, 0.0)),
                }
            }
            // Equal meshes together: instancing extends consecutive entries only.
            entities.sort_by_key(|a| (a.4, a.1, a.2));
            far.extend(
                entities
                    .iter()
                    .filter(|a| a.4 > 0 && a.4 < BILLBOARD_LEVEL as i32)
                    .map(|a| a.1),
            );
            far.dedup();
        }
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/runtime_lods");
            self.ensure_runtime_lods(&far);
        }

        // Los lotes se construyen una sola vez con el conjunto ampliado. La
        // partición deja el forward como prefijo del vec de casters.
        let mut batches = build_scene_instance_batches(self, &entities, probe_fields);
        append_static_model_part_batches(self, &entities, probe_fields, &mut batches);
        let names_for_shadow = self.world.storage::<crate::engine3d::ecs::NameComponent>();
        let partitioned = partition_scene_batches(batches, &forward_ids, |id| {
            entity_skips_shadow_cast_with(self, id, names_for_shadow)
        });

        scratch.staged = staged;
        scratch.entities = entities;
        scratch.far = far;
        scratch.forward_ids = forward_ids;
        self.scene_batch_scratch = scratch;
        partitioned
    }

    pub(super) fn collect_probe_captures(
        &mut self,
        probe_list: &[(crate::engine3d::ecs::EntityId, GlamVec3, usize)],
        probes_active: bool,
    ) -> Vec<crate::engine3d::vulkan::ProbeCapture> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("collect_probe_captures");
        if probes_active {
            let ids: Vec<crate::engine3d::ecs::EntityId> =
                probe_list.iter().map(|(id, _, _)| *id).collect();
            self.sync_probe_capture_burst_for_entity_set(&ids);
            let burst = self.probe_capture_burst_all;
            self.probe_capture_burst_all = false;
            match crate::engine3d::probe_registry::next_probe_capture(
                burst,
                probe_list.len(),
                &mut self.probe_capture_cursor,
                &mut self.probe_capture_cooldown,
                &mut self.probe_capture_catchup,
            ) {
                Some(index) => {
                    let (_, position, slot) = probe_list[index];
                    vec![crate::engine3d::vulkan::ProbeCapture {
                        origin: position.to_array(),
                        slot,
                    }]
                }
                None => Vec::new(),
            }
        } else {
            self.probe_capture_catchup = 0;
            Vec::new()
        }
    }
}

pub(super) fn resolve_rt_scene_data<'a>(
    rt_blob: Option<&'a Arc<RtSceneBlob>>,
    hw_rt: bool,
    packed_material_bytes: &'a [u8],
    packed_material_count: u32,
) -> (&'a [u8], u32, &'a [u8], u32, &'a [u8], u32) {
    let empty: &[u8] = &[];
    match rt_blob {
        Some(blob) => (
            blob.nodes.as_slice(),
            blob.node_count,
            blob.tris.as_slice(),
            blob.tri_count,
            blob.materials.as_slice(),
            blob.material_count,
        ),
        None if hw_rt => (
            empty,
            0,
            empty,
            0,
            packed_material_bytes,
            packed_material_count,
        ),
        None => (empty, 0, empty, 0, empty, 0),
    }
}
