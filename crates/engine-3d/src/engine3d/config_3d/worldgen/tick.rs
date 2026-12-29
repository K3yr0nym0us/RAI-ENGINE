use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::engine3d::config_3d::WorldBounds3D;
use crate::engine3d::config_3d::worldgen::loader::WorldgenLibrary;
use crate::engine3d::config_3d::worldgen::types::{ChunkKey, WgWorldHandle, WorldgenStatus};
use crate::engine3d::config_3d::worldgen::worker::{
    WorldgenJob, WorldgenRunJob, WorldgenWorkerMsg, spawn_worldgen_worker,
};
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::{MAX_WORLD_HEIGHT_3D, MIN_WORLD_HEIGHT_3D};

use super::terrain_prep::terrain_prep_pending;
use super::types::{
    CHUNK_UPLOAD_BUDGET, CHUNKS_PER_FRAME, MAX_CHUNKS_PER_FRAME, frame_budget_allows,
};

impl crate::engine3d::engine::State {
    // -- Tick por frame -------------------------------------------------------

    /// Drena el worker y sube mallas a GPU con presupuesto por frame
    /// ([`CHUNKS_PER_FRAME`] como mínimo).
    /// Scan y `wg_mesh_chunk` corren en `rai-worldgen`, no en este hilo.
    /// El scatter se drena siempre (también tras Complete) para no congelar.
    pub fn worldgen_tick(&mut self) {
        self.worldgen_poll_terrain_prep();
        self.worldgen_poll_surface_prep();
        self.worldgen_tick_scatter_requests();
        self.worldgen_tick_scatter_timed();
        self.worldgen_tick_placements();
        self.worldgen_tick_ground_blend();
        if self.worldgen.status != WorldgenStatus::Generating {
            return;
        }
        if self.worldgen.inflight.is_none()
            && (self.worldgen.scan.is_some() || !self.worldgen.pending.is_empty())
        {
            self.worldgen_dispatch_generation();
        }
        // Mientras el hilo de texturas trabaja, los chunks no se suben (sin
        // base de terreno saldrían con el sombreado de modelo) y el drenaje
        // se acota para que el worker no acumule mallas en RAM: se bloquea
        // en su canal acotado, en fondo, y sigue al llegar la base.
        let materials_pending = terrain_prep_pending(
            self.worldgen.material_base,
            self.worldgen.terrain_prep_rx.is_some(),
        );
        if materials_pending {
            const PREP_QUEUE_CAP: usize = 16;
            while self.worldgen.gpu_queue.len() < PREP_QUEUE_CAP && self.worldgen_try_recv_worker()
            {
            }
        } else {
            self.worldgen_drain_worker();
        }
        let started = Instant::now();
        let mut processed = 0usize;
        // Los chunks sin geometría no suben nada: no gastan cupo.
        let mut uploaded = 0usize;
        while !materials_pending
            && frame_budget_allows(
                uploaded,
                CHUNKS_PER_FRAME,
                MAX_CHUNKS_PER_FRAME,
                started.elapsed(),
                CHUNK_UPLOAD_BUDGET,
            )
        {
            let Some(chunk) = self.worldgen.gpu_queue.pop_front() else {
                break;
            };
            match self.worldgen_upload_cpu_chunk(chunk) {
                Ok(has_mesh) => uploaded += usize::from(has_mesh),
                Err(()) => return,
            }
            processed += 1;
        }
        if processed > 0 {
            send_event(&EngineEvent::WorldGenProgress {
                completed: self.worldgen.completed_chunks,
                total: self.worldgen.total_chunks,
                phase: Some("mesh".into()),
            });
        }
        if self.worldgen.status == WorldgenStatus::Generating
            && self.worldgen.inflight.is_none()
            && self.worldgen.gpu_queue.is_empty()
            && self.worldgen.scan.is_none()
            && self.worldgen.pending.is_empty()
        {
            self.worldgen_finish_generation();
        }
    }

    fn worldgen_ensure_worker(&mut self) {
        let worker_finished = self
            .worldgen
            .worker
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished);
        if self.worldgen.job_tx.is_some() && !worker_finished {
            return;
        }
        if self.worldgen.job_tx.is_some() || self.worldgen.worker.is_some() {
            self.worldgen_reap_dead_worker();
            self.worldgen.inflight = None;
            self.worldgen_free_retired_worlds();
        }
        let live = Arc::clone(&self.worldgen.live_generation);
        let (job_tx, result_rx, join) = spawn_worldgen_worker(live);
        self.worldgen.job_tx = Some(job_tx);
        self.worldgen.result_rx = Some(result_rx);
        self.worldgen.worker = Some(join);
    }

    /// Drops the worker channels and joins a thread that has already ended (or
    /// whose result channel is disconnected). Never call while the thread may
    /// still execute plugin FFI unless the join is the intended wait.
    fn worldgen_reap_dead_worker(&mut self) {
        self.worldgen.job_tx = None;
        if let Some(worker) = self.worldgen.worker.take() {
            let _ = worker.join();
        }
        if let Some(rx) = self.worldgen.result_rx.take() {
            while let Ok(msg) = rx.try_recv() {
                if let WorldgenWorkerMsg::WorldCreated { handle, .. } = msg {
                    let ptr = handle as *mut std::ffi::c_void;
                    if !ptr.is_null() {
                        self.worldgen.retired_worlds.push(WgWorldHandle(ptr));
                    }
                }
            }
        }
    }

    /// Frees retired handles. The worker must already be quiescent (terminal
    /// message received, dead/joined, or idle with no inflight job).
    fn worldgen_free_retired_worlds(&mut self) {
        let retired = std::mem::take(&mut self.worldgen.retired_worlds);
        let Some(library) = self.worldgen.library.as_ref() else {
            return;
        };
        for handle in retired {
            if !handle.0.is_null() {
                // # Seguridad: handle de esta biblioteca; worker ya en reposo.
                unsafe { (library.world_free)(handle.0) };
            }
        }
    }

    pub(super) fn worldgen_cancel_worker(&mut self) {
        let Some(old) = self.worldgen.inflight else {
            self.worldgen.gpu_queue.clear();
            self.worldgen_free_retired_worlds();
            return;
        };
        self.worldgen.generation_id = self.worldgen.generation_id.wrapping_add(1);
        self.worldgen
            .live_generation
            .store(self.worldgen.generation_id, Ordering::Release);
        self.worldgen.gpu_queue.clear();
        // Wait for the worker's terminal message (`Cancelled`/`Finished`/
        // `Failed`) before the caller frees the world or unloads the DLL. A
        // plugin that hangs forever blocks here safely instead of causing a
        // use-after-free; draining the bounded result channel unblocks the
        // worker's progress/chunk sends.
        while self.worldgen.inflight == Some(old) {
            let received = match self.worldgen.result_rx.as_ref() {
                Some(rx) => rx.recv(),
                None => {
                    self.worldgen_reap_dead_worker();
                    self.worldgen.inflight = None;
                    break;
                }
            };
            match received {
                Ok(msg) => self.worldgen_handle_worker_msg(msg),
                Err(_) => {
                    // Disconnected: the worker thread has exited (or panicked);
                    // joining it guarantees no plugin call can still run.
                    self.worldgen_reap_dead_worker();
                    self.worldgen.inflight = None;
                    break;
                }
            }
        }
        self.worldgen.gpu_queue.clear();
        self.worldgen_free_retired_worlds();
    }

    fn worldgen_dispatch_generation(&mut self) {
        self.worldgen_ensure_worker();
        let Some(ffi) = self.worldgen.library.as_ref().map(WorldgenLibrary::ffi) else {
            return;
        };
        let handle = self
            .worldgen
            .world
            .as_ref()
            .map(|world| world.0 as usize)
            .unwrap_or(0);
        let create_json = if handle == 0 {
            self.worldgen.config_json.clone()
        } else {
            None
        };
        if create_json.is_none() && handle == 0 {
            return;
        }
        self.worldgen.generation_id = self.worldgen.generation_id.wrapping_add(1);
        let generation = self.worldgen.generation_id;
        self.worldgen
            .live_generation
            .store(generation, Ordering::Release);
        self.worldgen.gpu_queue.clear();
        // A world computes its water once; a job cut short asks again.
        if create_json.is_some() {
            self.worldgen.water_done = false;
        }
        let water = self
            .worldgen
            .config_json
            .as_deref()
            .filter(|json| !self.worldgen.water_done && super::commands::fills_water(json))
            .and(self.worldgen.library.as_ref())
            .and_then(WorldgenLibrary::water);
        let job = WorldgenJob::Run(Box::new(WorldgenRunJob {
            generation,
            handle,
            create_json,
            ffi,
            water,
            scan: self.worldgen.scan.take(),
            pending: std::mem::take(&mut self.worldgen.pending),
            origin: self.worldgen.scene_offset.to_array(),
        }));
        self.worldgen.inflight = Some(generation);
        if let Some(tx) = self.worldgen.job_tx.as_ref()
            && tx.send(job).is_err()
        {
            self.worldgen.inflight = None;
            self.worldgen_reap_dead_worker();
            self.worldgen_free_retired_worlds();
            self.worldgen_set_status(WorldgenStatus::LibraryError);
            send_event(&EngineEvent::WorldGenError {
                message: "hilo rai-worldgen cerrado".into(),
            });
        }
    }

    fn worldgen_drain_worker(&mut self) {
        while self.worldgen_try_recv_worker() {}
    }

    fn worldgen_try_recv_worker(&mut self) -> bool {
        let msg = match self.worldgen.result_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(msg)) => msg,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => return false,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.worldgen_handle_worker_disconnected();
                return false;
            }
        };
        self.worldgen_handle_worker_msg(msg);
        true
    }

    fn worldgen_handle_worker_disconnected(&mut self) {
        let had_inflight = self.worldgen.inflight.take();
        self.worldgen_reap_dead_worker();
        if let Some(generation) = had_inflight
            && generation == self.worldgen.generation_id
        {
            self.worldgen.gpu_queue.clear();
            self.worldgen.replace_ground = false;
            let message = "el hilo rai-worldgen terminó inesperadamente".to_string();
            self.worldgen.last_error = Some(message.clone());
            self.worldgen_set_status(WorldgenStatus::LibraryError);
            send_event(&EngineEvent::WorldGenError { message });
        }
        // Worker joined: it can no longer use any handle.
        self.worldgen_free_retired_worlds();
    }

    fn worldgen_handle_worker_msg(&mut self, msg: WorldgenWorkerMsg) {
        let live = self.worldgen.generation_id;
        match msg {
            WorldgenWorkerMsg::WorldCreated { generation, handle } => {
                let ptr = handle as *mut std::ffi::c_void;
                if ptr.is_null() {
                    return;
                }
                if generation == live {
                    if let Some(old) = self.worldgen.world.replace(WgWorldHandle(ptr)) {
                        // Free the replaced handle only after the worker is
                        // quiescent; the current job does not use it, but this
                        // keeps every `world_free` behind a terminal message.
                        self.worldgen.retired_worlds.push(old);
                    }
                } else {
                    // Stale generation: the worker may still be using this
                    // handle until it sends its terminal message.
                    self.worldgen.retired_worlds.push(WgWorldHandle(ptr));
                }
            }
            WorldgenWorkerMsg::ScanProgress {
                generation,
                completed,
                total,
            } if generation == live => {
                send_event(&EngineEvent::WorldGenProgress {
                    completed,
                    total,
                    phase: Some("scan".into()),
                });
            }
            WorldgenWorkerMsg::MeshPhase { generation, total } if generation == live => {
                self.worldgen.total_chunks = total;
                self.worldgen.completed_chunks = 0;
                send_event(&EngineEvent::WorldGenProgress {
                    completed: 0,
                    total,
                    phase: Some("mesh".into()),
                });
            }
            WorldgenWorkerMsg::ChunkReady { generation, chunk } if generation == live => {
                self.worldgen.gpu_queue.push_back(chunk);
            }
            WorldgenWorkerMsg::Water {
                generation,
                columns,
                cell,
            } if generation == live => {
                self.worldgen.water = Some((columns, cell));
                self.worldgen.water_done = true;
            }
            WorldgenWorkerMsg::Failed {
                generation,
                message,
            } => {
                if self.worldgen.inflight == Some(generation) {
                    self.worldgen.inflight = None;
                }
                if generation == live {
                    self.worldgen.gpu_queue.clear();
                    self.worldgen.replace_ground = false;
                    self.worldgen.last_error = Some(message.clone());
                    self.worldgen_set_status(WorldgenStatus::LibraryError);
                    send_event(&EngineEvent::WorldGenError { message });
                }
            }
            WorldgenWorkerMsg::Cancelled { generation }
            | WorldgenWorkerMsg::Finished { generation }
                if self.worldgen.inflight == Some(generation) =>
            {
                self.worldgen.inflight = None;
            }
            _ => {}
        }
    }

    /// Tras meshear: si una cueva queda bajo y = 0, baja el piso de la caja;
    /// si un pico supera la altura, sube el techo.
    fn worldgen_expand_bounds_to_terrain(&mut self) {
        const PAD: f32 = 2.0;
        let mut changed = false;
        if self.worldgen.lowest_mesh_y.is_finite() {
            let floor = (self.worldgen.lowest_mesh_y - PAD).min(0.0);
            if floor < self.world_bounds_3d.floor - 1.0e-3 {
                self.world_bounds_3d.floor = floor;
                changed = true;
            }
        }
        if self.worldgen.highest_mesh_y.is_finite() {
            let top = (self.worldgen.highest_mesh_y + PAD)
                .clamp(MIN_WORLD_HEIGHT_3D, MAX_WORLD_HEIGHT_3D);
            if top > self.world_bounds_3d.height + 1.0e-3 {
                self.world_bounds_3d.height = top;
                changed = true;
            }
        }
        if changed {
            self.sync_world_bounds_3d_runtime();
        }
    }

    fn worldgen_finish_generation(&mut self) {
        self.worldgen_expand_bounds_to_terrain();
        let replace_ground = self.worldgen.replace_ground;
        self.worldgen.replace_ground = false;
        if self.worldgen.total_chunks > 0 {
            send_event(&EngineEvent::WorldGenProgress {
                completed: self.worldgen.completed_chunks,
                total: self.worldgen.total_chunks,
                phase: Some("mesh".into()),
            });
        }
        self.worldgen_set_status(WorldgenStatus::Complete);
        // "Replace current world": the demo props belong to the world being
        // replaced. What the user placed stays; the removal can be undone.
        if replace_ground {
            self.remove_default_ground();
            self.clear_template_content();
        }
        self.water_resettle();
        if let Some((columns, cell)) = self.worldgen.water.take() {
            self.mass_water_set_generated(&columns, cell);
        }
        self.rescue_from_terrain();
        if std::mem::take(&mut self.worldgen.leave_water) {
            self.rescue_from_water();
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        send_event(&EngineEvent::WorldGenCompleted {
            chunks: self.worldgen.completed_chunks,
        });
    }

    // -- Internos -------------------------------------------------------------

    pub(super) fn worldgen_set_status(&mut self, status: WorldgenStatus) {
        self.worldgen.status = status;
    }

    /// Libera el handle con la biblioteca que lo creó. No suelta la DLL.
    pub(super) fn worldgen_release_world(&mut self) {
        // Cancel and wait for the worker's terminal message first: this is the
        // only point where the engine may call `world_free` safely.
        self.worldgen_cancel_worker();
        self.worldgen_free_retired_worlds();
        if let Some(handle) = self.worldgen.world.take()
            && !handle.0.is_null()
            && let Some(library) = self.worldgen.library.as_ref()
        {
            // # Seguridad: handle creado por esta DLL; worker en reposo y se libera una vez.
            unsafe { (library.world_free)(handle.0) };
        }
    }

    /// Quita de la escena los chunks y las instancias de scatter, y suelta
    /// las mallas GPU de los chunks sin desplazar el resto de `self.meshes`.
    pub(super) fn worldgen_despawn_scene(&mut self) {
        let keys: Vec<ChunkKey> = self.worldgen.spawned.keys().copied().collect();
        for key in keys {
            self.worldgen_remove_spawned_chunk(key);
        }
        self.mass_water_clear_generated();
        let placements = std::mem::take(&mut self.worldgen.placements);
        for placement in placements {
            if placement.entity_id != 0 {
                self.world.despawn(placement.entity_id);
            }
        }
    }

    /// Quita un chunk de la escena: collider, malla y entidad, sin tocar el
    /// resto de índices de `self.meshes`.
    pub(super) fn worldgen_remove_spawned_chunk(&mut self, key: ChunkKey) {
        let Some(chunk) = self.worldgen.spawned.remove(&key) else {
            return;
        };
        self.physics.remove_entity_body(chunk.entity_id);
        self.entity_colision.remove(&chunk.entity_id);
        self.worldgen.entity_splat_tile.remove(&chunk.entity_id);
        self.worldgen.ground_contacts.terrain_changed();
        if let Some(aabb) = self
            .world
            .get::<crate::engine3d::ecs::MeshLocalAabb>(chunk.entity_id)
        {
            let offset = self.worldgen.scene_offset;
            let (min, max) = (aabb.min + offset, aabb.max + offset);
            self.worldgen.ground_cover.invalidate(min, max);
        }
        self.worldgen_retire_mesh(chunk.mesh_idx);
        self.world.despawn(chunk.entity_id);
    }

    /// Despacha las instancias de scatter fuera del mundo visible (p. ej. tras
    /// encoger una cara) y deja solo las que siguen dentro.
    pub(super) fn worldgen_drop_placements_outside(&mut self, bounds: &WorldBounds3D) {
        let placements = std::mem::take(&mut self.worldgen.placements);
        for placement in placements {
            if bounds.contains_xz(placement.position[0], placement.position[2]) {
                self.worldgen.placements.push(placement);
            } else if placement.entity_id != 0 {
                self.world.despawn(placement.entity_id);
            }
        }
    }

    /// Sustituye la malla del chunk por un triángulo degenerado para que
    /// `Drop` de `GpuBuffer` libere la VRAM y el índice no se mueva.
    fn worldgen_retire_mesh(&mut self, mesh_idx: Option<usize>) {
        let Some(mesh_idx) = mesh_idx else {
            return;
        };
        if mesh_idx >= self.meshes.len() {
            return;
        }
        let placeholder = crate::engine3d::mesh::upload(
            &self.vulkan,
            &[crate::engine3d::mesh::Vertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
            }; 3],
            &[0, 0, 0],
            "worldgen-freed",
            None,
        );
        let _old = std::mem::replace(&mut self.meshes[mesh_idx], placeholder);
    }

    /// Colisión estática con la misma malla que se dibuja. El winding se alinea
    /// con la normal visual para que el personaje se apoye en la cara exterior.
    pub(super) fn attach_terrain_collider(
        &mut self,
        entity_id: crate::engine3d::ecs::EntityId,
        vertices: &[crate::engine3d::mesh::Vertex],
        indices: &[u32],
    ) {
        if vertices.len() < 3 || indices.len() < 3 {
            return;
        }
        let points: Vec<rapier3d::prelude::Vector> = vertices
            .iter()
            .map(|vertex| {
                rapier3d::prelude::Vector::new(
                    vertex.position[0],
                    vertex.position[1],
                    vertex.position[2],
                )
            })
            .collect();
        let mut tris = Vec::with_capacity(indices.len() / 3);
        for triangle in indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (
                triangle[0] as usize,
                triangle[1] as usize,
                triangle[2] as usize,
            );
            if i0 >= vertices.len() || i1 >= vertices.len() || i2 >= vertices.len() {
                continue;
            }
            let p0 = glam::Vec3::from_array(vertices[i0].position);
            let p1 = glam::Vec3::from_array(vertices[i1].position);
            let p2 = glam::Vec3::from_array(vertices[i2].position);
            let outward = glam::Vec3::from_array(vertices[i0].normal)
                + glam::Vec3::from_array(vertices[i1].normal)
                + glam::Vec3::from_array(vertices[i2].normal);
            let face = (p1 - p0).cross(p2 - p0);
            if face.dot(outward) < 0.0 {
                tris.push([triangle[0], triangle[2], triangle[1]]);
            } else {
                tris.push([triangle[0], triangle[1], triangle[2]]);
            }
        }
        if tris.is_empty() {
            return;
        }
        let position = self.worldgen.scene_offset.to_array();
        self.physics
            .set_entity_static_trimesh(entity_id, position, points, tris);
        self.worldgen.ground_contacts.terrain_changed();
        self.entity_colision.insert(entity_id, true);
    }

    /// Quita escena y handle previos. `wg_world_create` corre en el worker.
    pub(super) fn worldgen_reset_generation_state(&mut self) {
        self.worldgen_cancel_worker();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen.scatter_jobs.clear();
        self.worldgen.scatter_requests.clear();
        self.worldgen.scatter_stats = Default::default();
        self.worldgen.water = None;
        self.worldgen.pending.clear();
        self.worldgen.scan = None;
        self.worldgen.column_epoch = self.worldgen.column_epoch.wrapping_add(1);
        self.worldgen.columns.clear();
        self.worldgen.biome_columns.clear();
        self.worldgen.surface_columns.clear();
        self.worldgen.ground_contacts.clear();
        self.worldgen.ground_cover.clear();
        self.worldgen.entity_splat_tile.clear();
        self.worldgen.splat_atlas.next_tile = 0;
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;
        self.worldgen.lowest_mesh_y = f32::MAX;
        self.worldgen.highest_mesh_y = f32::MIN;
        // A fresh generation is pristine terrain: recorded sculpting and
        // any stroke in progress no longer apply.
        self.worldgen.terrain_edits.clear();
        self.worldgen.terraform_stroke = None;
        self.clear_worldgen_blueprints();
    }
}
