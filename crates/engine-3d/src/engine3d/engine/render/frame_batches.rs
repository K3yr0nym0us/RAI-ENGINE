use super::*;
use crate::engine3d::config_3d::lod_transition::{fade_in_code, fade_out_code};
use crate::engine3d::config_3d::model_lod::{BILLBOARD_LEVEL, lod_distance};
use crate::engine3d::config_3d::runtime_lod::lod_indices;

pub(super) fn build_static_mesh_batches<'a>(
    meshes: &'a [crate::engine3d::mesh::Mesh],
    lods: &'a std::collections::HashMap<usize, crate::engine3d::config_3d::runtime_lod::RuntimeLod>,
    sources: [&'a PartitionedBatches; 2],
    ghost_instances: &'a [(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )],
) -> (Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>) {
    #[cfg(feature = "profiling")]
    puffin::profile_scope!("build_static_mesh_batches");
    let batch_of = |b: &'a SceneInstanceBatch, count: usize| -> Option<MeshBatch<'a>> {
        // Retained batches stay around while empty.
        if count == 0 {
            return None;
        }
        let mesh = meshes.get(b.mesh_idx)?;
        let (index, index_count) = lod_indices(lods, b.mesh_idx, mesh, b.lod);
        Some(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index,
            index_count,
            instances: bytemuck::cast_slice(&b.instances[..count]),
            instance_count: count as u32,
            albedo: b.albedo,
        })
    };
    let mut static_batches: Vec<MeshBatch> = Vec::new();
    let mut shadow_static_batches: Vec<MeshBatch> = Vec::new();
    for partitioned in sources {
        for b in &partitioned.opaque {
            static_batches.extend(batch_of(b, b.forward_count));
            shadow_static_batches.extend(batch_of(b, b.instances.len()));
        }
        for b in &partitioned.opaque_no_shadow {
            static_batches.extend(batch_of(b, b.instances.len()));
        }
    }
    let mut static_transparent_batches: Vec<MeshBatch> = Vec::new();
    for partitioned in sources {
        for b in &partitioned.transparent {
            static_transparent_batches.extend(batch_of(b, b.instances.len()));
        }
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
        let (thresholds, levels) = self.lod_thresholds();
        self.particles
            .set_distance_lod(&thresholds[..levels.min(2)]);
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
    ) -> std::collections::HashMap<
        crate::engine3d::ecs::EntityId,
        crate::engine3d::config_3d::lod_transition::LodChoice,
    > {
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
                (id, choice)
            })
            .collect()
    }

    /// Batches of the frame: the retained static ones, and those built now for
    /// what changes every frame (see `static_scene`). Put the first back into
    /// `static_scene.assembly` once they are recorded.
    pub(super) fn collect_scene_partitioned(
        &mut self,
        frustum_vp: &Mat4,
        eye: GlamVec3,
        light_dir: GlamVec3,
        caster_margin: f32,
        probe_fields: &[crate::engine3d::probe_registry::ProbeField],
    ) -> (static_scene::Assembly, PartitionedBatches) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("collect_scene_partitioned");
        let mut cache = std::mem::take(&mut self.static_scene);
        let shadow_grow = {
            let dir = light_dir.normalize_or_zero();
            caster_margin.max(0.0) * dir.abs()
        };
        self.lod_transitions.begin_frame();
        let now = std::time::Instant::now();
        self.sync_static_scene(&mut cache, probe_fields);
        self.cull_static_scene(&mut cache, frustum_vp, eye, shadow_grow, now);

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
        let hidden_storage = self.world.storage::<crate::engine3d::ecs::Hidden>();
        let names_storage = self.world.storage::<crate::engine3d::ecs::NameComponent>();
        let local_aabb_storage = self.world.storage::<crate::engine3d::ecs::MeshLocalAabb>();
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/stage");
            for id in cache.per_frame_ids() {
                let (Some(mc), Some(t)) = (
                    self.world.get::<crate::engine3d::ecs::MeshComponent>(id),
                    self.world.get::<crate::engine3d::ecs::Transform>(id),
                ) else {
                    continue;
                };
                if self.model_animation_bindings.contains_key(&id)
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

        let (thresholds, levels) = self.lod_thresholds();
        {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("scene/lod");
            for (id, mesh_idx, tex_idx, model, distance, strict) in staged.drain(..) {
                if strict {
                    forward_ids.insert(id);
                }
                let Some(distance) = distance else {
                    entities.push((id, mesh_idx, tex_idx, model, 0, 0.0));
                    continue;
                };
                // Only vegetation models have a billboard; the rest stop at LOD 2.
                let count = levels.min(if self.billboards.contains_key(&mesh_idx) {
                    3
                } else {
                    2
                });
                let choice = self
                    .lod_transitions
                    .update(id, distance, &thresholds[..count], now);
                let entry = |level, fade| self.lod_entry(id, mesh_idx, tex_idx, model, level, fade);
                match choice.fading {
                    Some((from, progress)) => {
                        let keeps_shadow = choice.level == BILLBOARD_LEVEL;
                        entities.push(entry(choice.level, fade_in_code(progress)));
                        entities.push(entry(from, fade_out_code(progress, keeps_shadow)));
                    }
                    None => entities.push(entry(choice.level, 0.0)),
                }
            }
            // Static entities in a cross-fade, whose codes change every frame.
            for fading in cache.fading() {
                let Some(t) = self.world.get::<crate::engine3d::ecs::Transform>(fading.id) else {
                    continue;
                };
                if fading.forward {
                    forward_ids.insert(fading.id);
                }
                let model = t.to_matrix();
                let entry = |level: u8, fade| {
                    self.lod_entry(
                        fading.id,
                        fading.mesh_idx,
                        fading.tex_idx,
                        model,
                        usize::from(level),
                        fade,
                    )
                };
                let keeps_shadow = usize::from(fading.level) == BILLBOARD_LEVEL;
                entities.push(entry(fading.level, fade_in_code(fading.progress)));
                entities.push(entry(
                    fading.from,
                    fade_out_code(fading.progress, keeps_shadow),
                ));
            }
            // Equal meshes together: instancing extends consecutive entries only.
            entities.sort_by_key(|a| (a.4, a.1, a.2));
            let simplified = |level: i32| level > 0 && level < BILLBOARD_LEVEL as i32;
            far.extend(entities.iter().filter(|a| simplified(a.4)).map(|a| a.1));
            let batches = &cache.assembly.batches;
            far.extend(
                batches
                    .opaque
                    .iter()
                    .chain(&batches.opaque_no_shadow)
                    .chain(&batches.transparent)
                    .filter(|b| !b.instances.is_empty() && simplified(i32::from(b.lod)))
                    .map(|b| b.mesh_idx),
            );
            far.sort_unstable();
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
        let assembly = std::mem::take(&mut cache.assembly);
        self.static_scene = cache;
        (assembly, partitioned)
    }

    /// Mesh and texture of an entity drawn at a LOD level.
    fn lod_entry(
        &self,
        id: crate::engine3d::ecs::EntityId,
        mesh_idx: usize,
        tex_idx: usize,
        model: Mat4,
        level: usize,
        fade: f32,
    ) -> SceneEntry {
        let simplified = (level > 0)
            .then(|| self.lod_mesh_idx_for(mesh_idx, level))
            .flatten()
            .unwrap_or(mesh_idx);
        let tex = self
            .billboards
            .get(&mesh_idx)
            .filter(|_| level == BILLBOARD_LEVEL)
            .map_or(tex_idx, |billboard| billboard.albedo_tex);
        (id, simplified, tex, model, level as i32, fade)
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
