use std::time::Instant;

use glam::Vec3;

use crate::engine3d::config_3d::worldgen::types::{
    MAX_PLACEMENTS_PER_FRAME, PLACEMENT_BUDGET, PLACEMENTS_PER_FRAME, WorldgenChunk,
    WorldgenPlacement, frame_budget_allows,
};
use crate::engine3d::config_3d::worldgen::worker::PendingCpuChunk;
use crate::engine3d::ecs::{MeshComponent, MeshLocalAabb, NonSelectable, SurfacePbr, Transform};
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::bounds::clip_chunk_to_world_bounds;
use super::lod::chunk_vertex_aabb;
use super::splat::{clamp_chunk_uvs, worldgen_stamp_column_splat};

impl crate::engine3d::engine::State {
    /// Coloca instancias de scatter con presupuesto por frame
    /// ([`PLACEMENTS_PER_FRAME`] como mínimo).
    pub(super) fn worldgen_tick_scatter(&mut self) {
        let started = Instant::now();
        let mut spawned = 0usize;
        while frame_budget_allows(
            spawned,
            PLACEMENTS_PER_FRAME,
            MAX_PLACEMENTS_PER_FRAME,
            started.elapsed(),
            PLACEMENT_BUDGET,
        ) {
            if self
                .worldgen
                .scatter_jobs
                .front()
                .is_some_and(|job| job.remaining.is_empty())
            {
                if let Some(done) = self.worldgen.scatter_jobs.pop_front() {
                    send_event(&EngineEvent::WorldGenScatterDone {
                        blueprint_id: done.blueprint_id,
                        count: done.placed,
                    });
                }
                continue;
            }
            let Some(front) = self.worldgen.scatter_jobs.front() else {
                break;
            };
            let model_path = front.model_path.clone();
            let display = front.display.clone();
            let blueprint_id = front.blueprint_id.clone();
            let category = front.category.clone();
            let physics_enabled = front.physics_enabled;
            let physics_type = front.physics_type.clone();
            let ground_blend = front.ground_blend;
            let Some(pose) = self
                .worldgen
                .scatter_jobs
                .front_mut()
                .and_then(|job| job.remaining.pop_front())
            else {
                break;
            };
            let name = format!("{} #{}", display, pose.index);
            let spawn_position = self.scatter_spawn_position(
                &model_path,
                pose.position,
                pose.scale,
                &blueprint_id,
                &name,
                physics_enabled && physics_type != "static",
            );
            let Some(entity_id) = self.spawn_cached_model_entity_at(
                &model_path,
                spawn_position,
                pose.rotation,
                pose.scale,
                &name,
                "model",
                Some(blueprint_id.clone()),
                category,
                physics_enabled,
                &physics_type,
                None,
                false,
            ) else {
                continue;
            };
            self.set_entity_ground_blend(entity_id, ground_blend);
            self.world.watch_removal(entity_id);
            self.worldgen.snap_pending = true;
            self.worldgen.placements.push(WorldgenPlacement {
                blueprint_id,
                position: pose.position,
                rotation: pose.rotation,
                scale: pose.scale,
                entity_id,
                snap: true,
                restore: None,
            });
            if let Some(job) = self.worldgen.scatter_jobs.front_mut() {
                job.placed += 1;
            }
            spawned += 1;
        }
    }

    /// Sube a GPU un chunk ya mesheado en el worker. Recorta al mundo visible.
    /// `true` si subió geometría.
    pub(super) fn worldgen_upload_cpu_chunk(&mut self, chunk: PendingCpuChunk) -> Result<bool, ()> {
        let key = chunk.key;
        let (cx, cy, cz) = key;
        self.worldgen_remove_spawned_chunk(key);

        let (mut vertices, indices) = clip_chunk_to_world_bounds(
            &chunk.vertices,
            &chunk.indices,
            self.worldgen.scene_offset,
            self.world_bounds_3d.center().x,
            self.world_bounds_3d.center().z,
            self.world_bounds_3d.width() * 0.5,
            self.world_bounds_3d.depth() * 0.5,
        );
        clamp_chunk_uvs(&mut vertices);

        // Terraforming edits recorded before this chunk existed (scene load
        // or a bounds retrim) replay onto its pristine DLL geometry; UVs
        // and splat stay untouched, only Y and normals change.
        if !self.worldgen.terrain_edits.is_empty() {
            let mut positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
            self.apply_terrain_edits_to_positions(&mut positions, self.worldgen.scene_offset);
            let normals =
                crate::engine3d::config_3d::terraform::smooth_normals(&positions, &indices);
            for (i, vertex) in vertices.iter_mut().enumerate() {
                if let Some(p) = positions.get(i) {
                    vertex.position = *p;
                }
                if let Some(n) = normals.get(i) {
                    vertex.normal = *n;
                }
            }
        }

        let origin_y = self.worldgen.scene_offset.y;
        for vertex in &vertices {
            let world_y = vertex.position[1] + origin_y;
            self.worldgen.lowest_mesh_y = self.worldgen.lowest_mesh_y.min(world_y);
            self.worldgen.highest_mesh_y = self.worldgen.highest_mesh_y.max(world_y);
        }

        self.worldgen.completed_chunks += 1;
        if vertices.is_empty() || indices.is_empty() {
            send_event(&EngineEvent::WorldGenChunkReady {
                cx,
                cy,
                cz,
                entity_id: 0,
            });
            return Ok(false);
        }

        let column_epoch = self.worldgen.column_epoch;
        let stamped = worldgen_stamp_column_splat(
            &mut self.texture_array,
            &self.vulkan,
            &mut self.worldgen.columns,
            &mut self.worldgen.splat_atlas,
            &mut self.tex_layers,
            column_epoch,
            cx,
            cz,
            chunk
                .splat
                .as_ref()
                .map(|(pixels, dim)| (pixels.as_slice(), *dim)),
            chunk
                .forest_splat
                .as_ref()
                .map(|(pixels, dim)| (pixels.as_slice(), *dim)),
        );
        if let Some((pixels, dim)) = &chunk.splat {
            let forest = chunk.forest_splat.as_ref().map(|(p, _)| p.as_slice());
            self.worldgen
                .ground_cover
                .store_column((cx, cz), pixels, forest, *dim);
            if let Some(column) = super::surface::SurfaceColumn::from_splat(pixels, forest, *dim) {
                // Un LOD más basto no pisa la columna fina.
                let slot = self.worldgen.surface_columns.entry((cx, cz));
                let kept = slot.or_insert_with(|| column.clone());
                if column.dim() >= kept.dim() {
                    *kept = column;
                }
            }
            if let Some(biome) = chunk.biome {
                self.worldgen.biome_columns.entry((cx, cz)).or_insert(biome);
            }
        }
        let tex_idx = stamped
            .map(|(tex_idx, _, _)| tex_idx)
            .unwrap_or_else(|| self.worldgen_ensure_fallback_texture());
        let label = format!("terrain-{cx}-{cy}-{cz}");
        let mesh = crate::engine3d::mesh::upload(&self.vulkan, &vertices, &indices, &label, None);
        let mesh_idx = self.meshes.len();
        self.meshes.push(mesh);

        let entity_id = self.world.spawn(Some("TerrainChunk"));
        self.world
            .insert(entity_id, MeshComponent { mesh_idx, tex_idx });
        if let Some(&(_, tile, forest_tile, _)) = self.worldgen.columns.get(&(cx, cz)) {
            self.worldgen
                .entity_splat_tile
                .insert(entity_id, (tile, forest_tile));
        }
        self.world.insert(
            entity_id,
            Transform {
                position: self.worldgen.scene_offset,
                rotation: glam::Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let (min, max) = chunk_vertex_aabb(&vertices);
        self.world.insert(entity_id, MeshLocalAabb { min, max });
        let offset = self.worldgen.scene_offset;
        self.worldgen
            .ground_cover
            .invalidate(min + offset, max + offset);
        // Terreno: no seleccionable. Los vértices vienen en el espacio de la DLL;
        // la traslación centra la huella y apoya el suelo del terreno en y = 0.
        // La AABB local evita que el culling use un cubo de 1 m en esa esquina.
        self.world.insert(entity_id, NonSelectable);
        self.attach_terrain_collider(entity_id, &vertices, &indices);
        self.world.insert(
            entity_id,
            SurfacePbr {
                roughness: 0.95,
                metallic: 0.0,
                ior: 0.0,
                opacity: 1.0,
            },
        );
        // Sin registro en save_registry: los chunks se regeneran desde seed+config
        // (F8); persistirlos duplicaría la geometría en el manifest.
        self.worldgen.spawned.insert(
            key,
            WorldgenChunk {
                entity_id,
                mesh_idx: Some(mesh_idx),
            },
        );
        send_event(&EngineEvent::WorldGenChunkReady {
            cx,
            cy,
            cz,
            entity_id,
        });
        Ok(true)
    }
}
