//! Model insertion of `world_gen_scatter` without blocking the engine thread.
//!
//! A command only queues its request. Each model is read in the background and
//! uploaded within the per frame budget; once it is in the GPU cache the plugin
//! places it (one blueprint per frame) and the tick spawns its instances.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::engine3d::engine::scene_stream::DECODES_IN_FLIGHT;
use crate::engine3d::ipc::{EngineEvent, send_event, send_load_progress};

/// One accepted `world_gen_scatter` command waiting for its model.
pub struct ScatterRequest {
    pub blueprint_id: String,
    pub model_path: String,
    pub rules_json: String,
    /// The load of the model was started and has not been seen to finish.
    pub loading: bool,
}

/// Timings of one insertion, from the first request to the last instance.
#[derive(Default)]
pub struct ScatterStats {
    started: Option<Instant>,
    requested: usize,
    scattered: usize,
    instances: usize,
    plugin: Duration,
    spawn: Duration,
    worst_spawn: Duration,
    upload: Duration,
    worst_upload: Duration,
}

impl ScatterStats {
    pub(super) fn request(&mut self) {
        self.started.get_or_insert_with(Instant::now);
        self.requested += 1;
    }

    /// Time of one model GPU upload step, counted only while inserting.
    pub(crate) fn upload_step(&mut self, elapsed: Duration) {
        if self.started.is_some() {
            self.upload += elapsed;
            self.worst_upload = self.worst_upload.max(elapsed);
        }
    }
}

impl crate::engine3d::engine::State {
    /// Keeps the next models loading and lets the plugin place one blueprint
    /// whose model is ready.
    pub(super) fn worldgen_tick_scatter_requests(&mut self) {
        if self.worldgen.scatter_requests.is_empty() || self.worldgen.inflight.is_some() {
            return;
        }
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("worldgen/scatter_requests");
        let mut models = HashSet::new();
        let mut ready = None;
        let mut index = 0;
        while index < self.worldgen.scatter_requests.len() {
            let request = &self.worldgen.scatter_requests[index];
            let path = request.model_path.clone();
            let loading = request.loading;
            if self.cached_static_model_parts(&path).is_some() {
                ready = ready.or(Some(index));
                index += 1;
                continue;
            }
            if !models.contains(&path) && models.len() >= DECODES_IN_FLIGHT {
                index += 1;
                continue;
            }
            models.insert(path.clone());
            let outcome = if loading {
                let key = self.model_cache_key(&path);
                let identity = self.model_queue_identity(&path);
                let working = self.model_preload_inflight.contains(&key)
                    || self.model_preload_inflight.contains(&identity)
                    || self
                        .model_preload_gpu_queue
                        .iter()
                        .any(|pending| pending.path == key || pending.path == identity);
                if working {
                    Ok(())
                } else {
                    Err(format!("no se pudo cargar el modelo {path}"))
                }
            } else {
                self.try_ensure_static_model_cached(&path).map(|_| ())
            };
            match outcome {
                Ok(()) => {
                    self.worldgen.scatter_requests[index].loading = true;
                    index += 1;
                }
                Err(error) => {
                    self.worldgen.scatter_requests.remove(index);
                    send_event(&EngineEvent::WorldGenError {
                        message: format!("world_gen_scatter: {error}"),
                    });
                }
            }
        }
        let Some(request) = ready.and_then(|i| self.worldgen.scatter_requests.remove(i)) else {
            return;
        };
        let started = Instant::now();
        self.worldgen_run_scatter(request);
        let elapsed = started.elapsed();
        let stats = &mut self.worldgen.scatter_stats;
        stats.plugin += elapsed;
        stats.scattered += 1;
        log::debug!(
            "[worldgen] reparto {}/{} en {} ms",
            stats.scattered,
            stats.requested,
            elapsed.as_millis()
        );
        send_load_progress(
            &format!(
                "Insertando modelos del mundo: {}/{}",
                stats.scattered, stats.requested
            ),
            None,
            None,
        );
    }

    /// [`Self::worldgen_tick_scatter`] with its timings, and the summary once
    /// nothing is left to insert.
    pub(super) fn worldgen_tick_scatter_timed(&mut self) {
        if !self.worldgen.scatter_jobs.is_empty() {
            #[cfg(feature = "profiling")]
            puffin::profile_scope!("worldgen/scatter_spawn");
            let placed = self.worldgen.placements.len();
            let started = Instant::now();
            self.worldgen_tick_scatter();
            let elapsed = started.elapsed();
            let stats = &mut self.worldgen.scatter_stats;
            stats.spawn += elapsed;
            stats.worst_spawn = stats.worst_spawn.max(elapsed);
            stats.instances += self.worldgen.placements.len().saturating_sub(placed);
        }
        if !self.worldgen.scatter_requests.is_empty() || !self.worldgen.scatter_jobs.is_empty() {
            return;
        }
        let stats = std::mem::take(&mut self.worldgen.scatter_stats);
        if let Some(started) = stats.started {
            log::info!(
                "[worldgen] inserción de modelos: {} instancias de {} grupos en {} ms \
                 (reparto {} ms; subida GPU {} ms, peor paso {} ms; \
                 creación {} ms, peor frame {} ms)",
                stats.instances,
                stats.requested,
                started.elapsed().as_millis(),
                stats.plugin.as_millis(),
                stats.upload.as_millis(),
                stats.worst_upload.as_millis(),
                stats.spawn.as_millis(),
                stats.worst_spawn.as_millis(),
            );
        }
    }
}
