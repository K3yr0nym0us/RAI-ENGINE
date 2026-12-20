use super::*;

pub(super) fn build_static_mesh_batches<'a>(
    meshes: &'a [crate::engine3d::mesh::Mesh],
    partitioned: &'a PartitionedBatches,
    ghost_instances: &'a [(
        usize,
        crate::engine3d::mesh::InstanceData,
        crate::engine3d::texture::AlbedoArray,
    )],
) -> (Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>, Vec<MeshBatch<'a>>) {
    let mut static_batches: Vec<MeshBatch> = Vec::new();
    let mut shadow_static_batches: Vec<MeshBatch> = Vec::new();
    for b in &partitioned.opaque {
        let Some(mesh) = meshes.get(b.mesh_idx) else {
            continue;
        };
        if b.forward_count > 0 {
            let instances = &b.instances[..b.forward_count];
            static_batches.push(MeshBatch {
                vertex: &mesh.vertex_buffer,
                index: &mesh.index_buffer,
                index_count: mesh.index_count,
                instances: bytemuck::cast_slice(instances),
                instance_count: instances.len() as u32,
                albedo: b.albedo,
            });
        }
        shadow_static_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index: &mesh.index_buffer,
            index_count: mesh.index_count,
            instances: bytemuck::cast_slice(&b.instances),
            instance_count: b.instances.len() as u32,
            albedo: b.albedo,
        });
    }
    for b in &partitioned.opaque_no_shadow {
        let Some(mesh) = meshes.get(b.mesh_idx) else {
            continue;
        };
        static_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index: &mesh.index_buffer,
            index_count: mesh.index_count,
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
        let instances_bytes = bytemuck::cast_slice(&b.instances);
        static_transparent_batches.push(MeshBatch {
            vertex: &mesh.vertex_buffer,
            index: &mesh.index_buffer,
            index_count: mesh.index_count,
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

    pub(super) fn collect_scene_partitioned(
        &mut self,
        frustum_vp: &Mat4,
        eye: GlamVec3,
        light_dir: GlamVec3,
        caster_margin: f32,
        probe_fields: &[crate::engine3d::probe_registry::ProbeField],
    ) -> (PartitionedBatches, HashSet<crate::engine3d::ecs::EntityId>) {
        let staged: Vec<StagedEntity> = self
            .world
            .query2::<crate::engine3d::ecs::MeshComponent, crate::engine3d::ecs::Transform>()
            .filter_map(|(id, mc, t)| {
                if self.model_animation_bindings.contains_key(&id) {
                    return None;
                }
                // Los fantasmas de colocación los dibuja su overlay translúcido: si
                // entraran aquí saldrían también opacos (sólido + semitransparente).
                if self.quick_build_ghost_id == Some(id) || self.plane_tool_ghost_id == Some(id) {
                    return None;
                }
                let is_ground = self
                    .world
                    .get::<crate::engine3d::ecs::NameComponent>(id)
                    .is_some_and(|n| n.name.eq_ignore_ascii_case("ground"));
                let (mesh_center, mesh_half) = if is_ground {
                    (t.position, t.scale.abs() * 0.5)
                } else {
                    self.entity_world_pick_aabb(id, t)
                };
                if !is_ground
                    && !self
                        .world_bounds_3d
                        .intersects_world_aabb(mesh_center, mesh_half)
                {
                    return None;
                }
                let strict = is_ground || is_aabb_visible_3d(&frustum_vp, mesh_center, mesh_half);
                let caster = is_ground
                    || is_shadow_caster_visible(
                        &frustum_vp,
                        mesh_center,
                        mesh_half,
                        light_dir,
                        caster_margin,
                    );
                if !strict && !caster {
                    return None;
                }
                // LOD por distancia: solo entidades con variantes registradas
                // (`mesh_lod_variants`); el culling usa el AABB LOD0 sin cambios.
                let mut mesh_idx = mc.mesh_idx;
                if self.model_lod_enabled {
                    let level = crate::engine3d::config_3d::model_lod::select_lod_level(
                        mesh_center.distance(eye),
                        self.model_lod1_distance_m,
                        self.model_lod2_distance_m,
                    );
                    if level > 0
                        && let Some(lod_idx) = self.lod_mesh_idx_for(mc.mesh_idx, level)
                    {
                        mesh_idx = lod_idx;
                    }
                }
                Some(((id, mesh_idx, mc.tex_idx, t.to_matrix(), 0), strict))
            })
            .collect();

        let mut entities = Vec::with_capacity(staged.len());
        let mut forward_ids: HashSet<crate::engine3d::ecs::EntityId> =
            HashSet::with_capacity(staged.len());
        for (entry, strict) in staged {
            if strict {
                forward_ids.insert(entry.0);
            }
            entities.push(entry);
        }
        entities.sort_by_key(|a| a.4);

        // Los lotes se construyen una sola vez con el conjunto ampliado. La
        // partición deja el forward como prefijo del vec de casters.
        let mut batches = build_scene_instance_batches(self, &entities, probe_fields);
        append_static_model_part_batches(self, &entities, probe_fields, &mut batches);
        let partitioned = partition_scene_batches(batches, &forward_ids, |id| {
            entity_skips_shadow_cast(self, id)
        });

        (partitioned, forward_ids)
    }

    pub(super) fn collect_probe_captures(
        &mut self,
        probe_list: &[(crate::engine3d::ecs::EntityId, GlamVec3, usize)],
        probes_active: bool,
    ) -> Vec<crate::engine3d::vulkan::ProbeCapture> {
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
