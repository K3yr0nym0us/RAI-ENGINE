//! Consumidor del plugin de generación de terreno en el `State` del engine.
//!
//! División de responsabilidades (contrato del plan):
//! - **La DLL (`rai-worldgen`) produce**: densidad, Marching Cubes, chunks,
//!   splats. No hay ninguna lógica de generación en el engine.
//! - **El engine consume**: subida a GPU con presupuesto por frame (el scan y
//!   el mesh CPU van en el hilo `rai-worldgen`), entidades ECS, eventos de
//!   progreso y limpieza.
//!
//! El flujo es: `world_gen_set_library_path` (ruta de la DLL instalada por el
//! editor) → `world_gen_set_config` (JSON camelCase, sin crear el mundo) →
//! `world_gen_start` → el hilo `rai-worldgen` crea el handle (`wg_world_create`),
//! barre columnas y meshea; `worldgen_tick` drena CPU, sube GPU
//! (`CHUNKS_PER_FRAME`) y coloca scatter (`PLACEMENTS_PER_FRAME`) → eventos
//! `world_gen_*` hacia el editor. Las fotos de terreno las decodifica el hilo
//! `rai-terrain-prep` en paralelo; el tick las sube a GPU en cuanto están
//! listas, sin bloquear nunca el hilo principal al arrancar la generación.

pub mod abi;
pub mod loader;
pub mod types;
pub mod worker;

pub use types::CHUNKS_PER_FRAME;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use glam::Vec3;
use serde::Deserialize;

use crate::engine3d::config_3d::WorldBounds3D;
use crate::engine3d::config_3d::worldgen::abi::CHUNK_SIZE;
use crate::engine3d::config_3d::worldgen::loader::WorldgenLibrary;
use crate::engine3d::config_3d::worldgen::types::{
    ChunkColumns, ChunkKey, GenerationArea, PLACEMENTS_PER_FRAME, PendingChunk, PendingScatterJob,
    PendingScatterPose, SPLAT_ATLAS_TILES, SPLAT_ATLAS_TILES_PER_PAGE, SPLAT_SOURCE_TILE_PX,
    ScanCursor, SplatAtlas, WgWorldHandle, WorldgenChunk, WorldgenPlacement, WorldgenStatus,
};
use crate::engine3d::config_3d::worldgen::worker::{
    PendingCpuChunk, WorldgenJob, WorldgenRunJob, WorldgenWorkerMsg, spawn_worldgen_worker,
};
use crate::engine3d::ecs::{MeshComponent, MeshLocalAabb, NonSelectable, SurfacePbr, Transform};
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::{MAX_WORLD_HEIGHT_3D, MIN_WORLD_HEIGHT_3D};

/// Hard cap for scatter placements accepted from the plugin. The plugin itself
/// clamps `max_instances` to `MAX_SCATTER_INSTANCES = 200_000`.
const MAX_SCATTER_PLACEMENTS: usize = 200_000;

/// Frees the scatter output exactly once when the call scope ends, including
/// error and validation-failure paths.
struct ScatterBufferGuard {
    free_scatter:
        unsafe extern "C" fn(*const crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements),
    out: crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements,
}

impl Drop for ScatterBufferGuard {
    fn drop(&mut self) {
        // # Seguridad: `out` proviene de esta biblioteca; se libera una sola vez.
        unsafe { (self.free_scatter)(&self.out) };
    }
}

/// Campos mínimos de `WorldGenConfig` que el engine necesita para planificar la
/// rejilla de chunks (el resto de la config solo lo interpreta la DLL).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WgConfigLite {
    bounds: WgBoundsLite,
    resolution: WgResolutionLite,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WgBoundsLite {
    /// El engine sustituye ancho/largo por el área generada; se conservan para
    /// documentar el contrato JSON y para los tests.
    #[allow(dead_code)]
    width: f32,
    #[allow(dead_code)]
    length: f32,
    height: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WgResolutionLite {
    voxel_size: f32,
    /// `resolution.lodEnabled` del plugin. Sin el campo, `false` (como el
    /// default del plugin): el editor lo envía siempre.
    #[serde(default)]
    lod_enabled: bool,
}

impl super::super::engine::State {
    // -- Comandos IPC ---------------------------------------------------------

    /// `world_gen_set_library_path`: carga la DLL del plugin y aplica la config
    /// pendiente si ya se envió. Nunca degrada el motor: los fallos van a eventos.
    ///
    /// Si la ruta ya está cargada no se recarga (el handle seguiría vivo en la
    /// DLL anterior). Si cambia, se libera el mundo con la biblioteca vieja
    /// antes de soltarla.
    pub fn worldgen_set_library_path(&mut self, path: String) {
        self.worldgen_cancel_worker();
        if self.worldgen.library.is_some()
            && self.worldgen.library_path.as_deref() == Some(path.as_str())
        {
            return;
        }
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen.library = None;
        self.worldgen_invalidate_terrain_prep();
        self.worldgen.pending.clear();
        self.worldgen.scan = None;
        self.worldgen.generation = None;
        self.worldgen.generated = false;
        self.worldgen.library_path = Some(path.clone());
        let result = WorldgenLibrary::load(std::path::Path::new(&path));
        match result {
            Ok(library) => {
                self.worldgen.library = Some(library);
                self.worldgen_set_status(WorldgenStatus::Idle);
                send_event(&EngineEvent::WorldGenStatus {
                    state: self.worldgen.status.as_str().to_string(),
                });
                if self.worldgen.config_json.is_some() {
                    self.worldgen_set_status(WorldgenStatus::Ready);
                    send_event(&EngineEvent::WorldGenStatus {
                        state: self.worldgen.status.as_str().to_string(),
                    });
                }
                // Decodificar las fotos de terreno en fondo desde ya: cuando
                // el usuario le dé a generar, el tick solo tendrá que subirlas.
                self.worldgen_launch_terrain_prep();
            }
            Err(message) => {
                let message = format!("«{path}»: {message}");
                self.worldgen.library = None;
                self.worldgen.last_error = Some(message.clone());
                self.worldgen_set_status(WorldgenStatus::LibraryError);
                send_event(&EngineEvent::WorldGenError { message });
            }
        }
    }

    /// `world_gen_set_config`: guarda el JSON camelCase. El handle se crea en
    /// el worker al generar; no bloquear el editor aquí.
    pub fn worldgen_set_config(&mut self, config_json: String) {
        // Nueva configuración: el área generada y el terreno anterior dejan de
        // ser válidos hasta el próximo `world_gen_start`.
        self.worldgen.generation = None;
        self.worldgen.generated = false;
        self.worldgen.config_json = Some(config_json);
        if self.worldgen.library.is_none() {
            self.worldgen_set_status(WorldgenStatus::MissingLibrary);
            return;
        }
        self.worldgen_set_status(WorldgenStatus::Ready);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    /// `world_gen_start`: genera el mundo desde cero con la config actual.
    ///
    /// El área que entrega el plugin es mayor que los límites visibles (margen
    /// de crecimiento); solo se meshean las columnas que solapan el mundo. Al
    /// mover una cara dentro del área, `worldgen_retrim` añade o recorta solo
    /// lo afectado.
    pub fn worldgen_start(&mut self, replace_ground: bool, resize_world: bool) {
        self.worldgen_cancel_worker();
        if self.worldgen.library.is_none() {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_start sin plugin cargado".to_string(),
            });
            return;
        }

        let Some(config_json) = self.worldgen.config_json.clone() else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_start sin config aplicada".to_string(),
            });
            return;
        };
        let Some(config) = serde_json::from_str::<WgConfigLite>(&config_json).ok() else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_start: config ilegible".to_string(),
            });
            return;
        };

        // Generar desde el modal fija el mundo al tamaño pedido (el plugin es
        // la fuente del tamaño al crear el mundo). En restauraciones o
        // crecimientos automáticos se conservan las caras actuales.
        if resize_world {
            self.set_world_bounds_3d_faces(
                config.bounds.length * 0.5,
                config.bounds.length * 0.5,
                config.bounds.width * 0.5,
                config.bounds.width * 0.5,
            );
            self.clamp_play_character_camera_to_bounds();
        }

        // El mundo conserva sus caras: el plugin cubre un rectángulo con margen
        // y el terreno se apoya en y = 0 desde la esquina de ese rectángulo.
        let area = generation_area(&self.world_bounds_3d);
        self.worldgen.replace_ground = replace_ground;
        self.worldgen.generation = Some(area);
        self.worldgen.scene_offset = scene_offset(area.min_x, area.min_z);

        let config_json = config_with_bounds(&config_json, &area, &self.world_bounds_3d);
        self.worldgen.config_json = Some(config_json);
        self.worldgen_reset_generation_state();
        self.worldgen.generated = true;

        let voxel = config.resolution.voxel_size.max(0.001);
        let cell = CHUNK_SIZE as f32 * voxel;
        let (chunks_x, chunks_z, _) =
            chunk_grid_size(area.width, area.depth, config.bounds.height, voxel);
        let (min_y, max_y) = scan_y_span(cell);
        let Some(columns) =
            chunk_columns_for_bounds(&self.world_bounds_3d, &area, cell, chunks_x, chunks_z)
        else {
            // Mundo sin superficie visible: no hay chunks que generar.
            self.worldgen.pending.clear();
            self.worldgen.total_chunks = 0;
            self.worldgen.completed_chunks = 0;
            self.worldgen_set_status(WorldgenStatus::Complete);
            send_event(&EngineEvent::WorldGenStatus {
                state: self.worldgen.status.as_str().to_string(),
            });
            send_event(&EngineEvent::WorldGenCompleted { chunks: 0 });
            return;
        };
        let camera_pos = self.camera_world_position();

        self.worldgen.pending.clear();
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;
        self.worldgen.lowest_mesh_y = f32::MAX;
        self.worldgen.highest_mesh_y = f32::MIN;
        self.worldgen.scan = Some(ScanCursor {
            cx: columns.cx_min,
            cz: columns.cz_min,
            cx_min: columns.cx_min,
            cx_max: columns.cx_max + 1,
            cz_min: columns.cz_min,
            cz_max: columns.cz_max + 1,
            min_y,
            max_y,
            cell,
            camera: camera_pos.to_array(),
            lod_enabled: config.resolution.lod_enabled,
            collected: Vec::new(),
            columns: None,
            column_index: 0,
        });
        self.worldgen_set_status(WorldgenStatus::Generating);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        let total_columns = (columns.cx_max - columns.cx_min + 1).max(0) as u32
            * (columns.cz_max - columns.cz_min + 1).max(0) as u32;
        send_event(&EngineEvent::WorldGenProgress {
            completed: 0,
            total: total_columns,
            phase: Some("scan".into()),
        });
        // Las fotos de terreno se decodifican en fondo: el primer progreso ya
        // salió y el motor no se congela esperando las fotos 4K.
        self.worldgen_launch_terrain_prep();
    }

    /// Reacciona a un cambio de las caras del mundo cuando el plugin ya generó
    /// terreno: crece solo el área nueva (dentro del margen generado) o recorta
    /// la zona que quedó fuera. Sin DLL/mundo generado no hace nada: el motor
    /// normal nunca usa esta ruta.
    pub fn worldgen_world_bounds_changed(&mut self, old: WorldBounds3D) {
        if !self.worldgen.generated
            || self.worldgen.library.is_none()
            || self.worldgen.world.is_none()
        {
            return;
        }
        let new = self.world_bounds_3d;
        if same_world_xz(&old, &new) {
            return;
        }
        let Some(area) = self.worldgen.generation else {
            return;
        };
        // Una generación interrumpida (o parada a medias) no tiene garantías de
        // cubrir el mundo: se reconstruye entera. Mientras genera, también se
        // reinicia para no dejar huecos interiores en la cola cancelada.
        if self.worldgen.status != WorldgenStatus::Complete {
            let replace_ground = self.worldgen.replace_ground;
            self.worldgen_start(replace_ground, false);
            return;
        }
        if !area.contains(&new) {
            log::info!(
                "[worldgen] el mundo creció fuera del área generada ({:.0}×{:.0} m): regenerando",
                area.width,
                area.depth
            );
            self.worldgen_start(false, false);
            return;
        }
        self.worldgen_retrim(old);
    }

    /// Ajusta el terreno ya generado a los límites nuevos sin reconstruirlo:
    /// conserva los chunks interiores, re-meshea los que tocan un borde y
    /// elimina los que quedaron fuera.
    fn worldgen_retrim(&mut self, old: WorldBounds3D) {
        let Some(config) = self
            .worldgen
            .config_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<WgConfigLite>(json).ok())
        else {
            return;
        };
        let Some(area) = self.worldgen.generation else {
            return;
        };

        let voxel = config.resolution.voxel_size.max(0.001);
        let cell = CHUNK_SIZE as f32 * voxel;
        let (chunks_x, chunks_z, _) =
            chunk_grid_size(area.width, area.depth, config.bounds.height, voxel);
        let (min_y, max_y) = scan_y_span(cell);
        let new = self.world_bounds_3d;
        let old_columns = chunk_columns_for_bounds(&old, &area, cell, chunks_x, chunks_z);
        let Some(new_columns) = chunk_columns_for_bounds(&new, &area, cell, chunks_x, chunks_z)
        else {
            for key in self.worldgen.spawned.keys().copied().collect::<Vec<_>>() {
                self.worldgen_remove_spawned_chunk(key);
            }
            self.worldgen.pending.clear();
            self.worldgen.scan = None;
            self.worldgen.total_chunks = 0;
            self.worldgen.completed_chunks = 0;
            self.worldgen.replace_ground = false;
            self.worldgen_set_status(WorldgenStatus::Complete);
            send_event(&EngineEvent::WorldGenStatus {
                state: self.worldgen.status.as_str().to_string(),
            });
            send_event(&EngineEvent::WorldGenCompleted { chunks: 0 });
            return;
        };

        // 1) Chunks fuera del nuevo rectángulo: se borran con su collider y malla.
        let outside: Vec<ChunkKey> = self
            .worldgen
            .spawned
            .keys()
            .filter(|(cx, _, cz)| !new_columns.contains(*cx, *cz))
            .copied()
            .collect();
        for key in outside {
            self.worldgen_remove_spawned_chunk(key);
        }

        // 2) Chunks cortados por un borde que se movió: hay que re-meshearlos
        //    para que el recorte coincida con el rectángulo actual.
        let mut remesh = std::collections::HashSet::new();
        for key in self.worldgen.spawned.keys().copied() {
            if chunk_touches_changed_bounds(key, &old, &new, &area, cell) {
                remesh.insert(key);
            }
        }

        // 3) Columnas nuevas (zona añadida) y columnas del borde movido, donde
        //    un chunk pudo quedar vacío al recortarse y ahora vuelve a ser
        //    visible (o al revés).
        let mut columns = std::collections::HashSet::new();
        for cz in new_columns.cz_min..=new_columns.cz_max {
            for cx in new_columns.cx_min..=new_columns.cx_max {
                let newly_exposed = old_columns.is_none_or(|old| !old.contains(cx, cz));
                let boundary = column_touches_changed_bounds(cx, cz, &old, &new, &area, cell);
                if newly_exposed || boundary {
                    columns.insert((cx, cz));
                }
            }
        }

        // 4) Scatter: las instancias que quedaron fuera del mundo desaparecen.
        self.worldgen_drop_placements_outside(&new);

        let cell_camera = self.camera_world_position();
        let mut collected: Vec<PendingChunk> = remesh
            .into_iter()
            .map(|key| PendingChunk { key, lod: 0 })
            .collect();
        let mut columns: Vec<(i32, i32)> = columns.into_iter().collect();
        columns.sort_unstable();

        self.worldgen.pending.clear();
        self.worldgen.replace_ground = false;
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;

        if columns.is_empty() {
            if collected.is_empty() {
                self.worldgen_set_status(WorldgenStatus::Complete);
                send_event(&EngineEvent::WorldGenStatus {
                    state: self.worldgen.status.as_str().to_string(),
                });
                send_event(&EngineEvent::WorldGenCompleted { chunks: 0 });
                return;
            }
            dedupe_pending(&mut collected);
            let origin = self.worldgen.scene_offset;
            finalize_pending(
                &mut collected,
                cell,
                cell_camera,
                origin,
                config.resolution.lod_enabled,
            );
            self.worldgen.total_chunks = collected.len() as u32;
            self.worldgen.pending = collected;
            self.worldgen.scan = None;
            self.worldgen_set_status(WorldgenStatus::Generating);
            send_event(&EngineEvent::WorldGenStatus {
                state: self.worldgen.status.as_str().to_string(),
            });
            send_event(&EngineEvent::WorldGenProgress {
                completed: 0,
                total: self.worldgen.total_chunks,
                phase: Some("mesh".into()),
            });
            return;
        }

        let total_columns = columns.len() as u32;
        self.worldgen.scan = Some(ScanCursor {
            cx: 0,
            cz: 0,
            cx_min: 0,
            cx_max: 0,
            cz_min: 0,
            cz_max: 0,
            min_y,
            max_y,
            cell,
            camera: cell_camera.to_array(),
            lod_enabled: config.resolution.lod_enabled,
            collected,
            columns: Some(columns),
            column_index: 0,
        });
        self.worldgen_set_status(WorldgenStatus::Generating);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        send_event(&EngineEvent::WorldGenProgress {
            completed: 0,
            total: total_columns,
            phase: Some("scan".into()),
        });
    }

    /// `world_gen_stop`: vacía la cola de chunks. El handle de la DLL sigue
    /// vivo hasta `world_gen_reset` o `world_gen_unload`. Los chunks ya en
    /// escena se mantienen hasta el reset.
    pub fn worldgen_stop(&mut self) {
        self.worldgen_cancel_worker();
        self.worldgen.replace_ground = false;
        self.worldgen.scatter_jobs.clear();
        self.worldgen.pending.clear();
        self.worldgen.scan = None;
        self.worldgen.total_chunks = 0;
        self.worldgen.completed_chunks = 0;
        if self.worldgen.library.is_some() && self.worldgen.config_json.is_some() {
            self.worldgen_set_status(WorldgenStatus::Ready);
        } else if self.worldgen.library.is_some() {
            self.worldgen_set_status(WorldgenStatus::Idle);
        } else {
            self.worldgen_set_status(WorldgenStatus::MissingLibrary);
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    /// `world_gen_reset`: elimina terreno y scatter de la escena y libera el
    /// handle de la DLL. La biblioteca sigue cargada.
    pub fn worldgen_reset(&mut self) {
        self.worldgen_stop();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen.generation = None;
        self.worldgen.generated = false;
    }

    /// `world_gen_unload`: suelta escena, handle y DLL para poder borrar el
    /// archivo (desactivar o desinstalar el plugin).
    pub fn worldgen_unload(&mut self) {
        self.worldgen_stop();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen_invalidate_terrain_prep();
        self.worldgen.library = None;
        self.worldgen.library_path = None;
        self.worldgen.generation = None;
        self.worldgen.generated = false;
        self.worldgen_set_status(WorldgenStatus::MissingLibrary);
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    /// `world_gen_scatter`: distribuye un blueprint según las reglas y coloca las
    /// instancias por la vía existente (`spawn_cached_model_part_at` con
    /// `blueprint_id`), compartiendo los recursos GPU del blueprint.
    pub fn worldgen_scatter(&mut self, rules_json: &str) {
        if self.worldgen.inflight.is_some() {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter: la generación sigue en curso".to_string(),
            });
            return;
        }
        // 1) Validaciones previas (sin llamar a la DLL todavía).
        let blueprint_id = serde_json::from_str::<serde_json::Value>(rules_json)
            .ok()
            .and_then(|v| {
                v.get("blueprintId")
                    .and_then(|b| b.as_str())
                    .map(String::from)
            });
        let Some(blueprint_id) = blueprint_id else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter: falta blueprintId en las reglas".to_string(),
            });
            return;
        };
        let Some(meta) = self.blueprint_registry.get(&blueprint_id).cloned() else {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: blueprint «{blueprint_id}» no registrado"),
            });
            return;
        };
        let Some(model_path) = meta.model.clone() else {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: blueprint «{blueprint_id}» sin modelo"),
            });
            return;
        };
        // Los recursos del blueprint se comparten: 1 caché → N instancias.
        if let Err(error) = self.ensure_static_model_cached(&model_path) {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: {error}"),
            });
            return;
        }
        if self
            .cached_static_model_parts(&model_path)
            .is_none_or(|parts| parts.is_empty())
        {
            send_event(&EngineEvent::WorldGenError {
                message: format!("world_gen_scatter: modelo vacío: {model_path}"),
            });
            return;
        };

        // 2) Llamada a la DLL con préstamo de solo lectura (termina aquí).
        let Some(library) = self.worldgen.library.as_ref() else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter sin plugin cargado".to_string(),
            });
            return;
        };
        let Some(world_ptr) = self.worldgen.world.as_ref().map(|handle| handle.0) else {
            send_event(&EngineEvent::WorldGenError {
                message: "world_gen_scatter sin config aplicada".to_string(),
            });
            return;
        };
        let mut guard = ScatterBufferGuard {
            free_scatter: library.free_scatter,
            out: crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements::empty(),
        };
        // # Seguridad: handle válido y buffers del contrato ABI.
        let status = unsafe {
            (library.scatter)(
                world_ptr,
                rules_json.as_ptr(),
                rules_json.len(),
                &mut guard.out,
            )
        };
        if status != crate::engine3d::config_3d::worldgen::abi::Status::Ok as i32 {
            let message = format!(
                "wg_scatter({blueprint_id}) = {status:?}: {}",
                library.last_error_text(world_ptr)
            );
            // `guard` frees any non-null data allocated before the error.
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        }
        let len = guard.out.len;
        let bytes_ok = len
            .checked_mul(std::mem::size_of::<
                crate::engine3d::config_3d::worldgen::abi::WgPlacement,
            >())
            .is_some();
        if len > MAX_SCATTER_PLACEMENTS || (len > 0 && guard.out.data.is_null()) || !bytes_ok {
            let message = format!(
                "wg_scatter({blueprint_id}): buffer inválido (len={len}, data nulo={})",
                guard.out.data.is_null()
            );
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        }
        // # Seguridad: puntero no nulo, alineado y len acotado/comprobado; se copia antes de liberar.
        let placements: Vec<crate::engine3d::config_3d::worldgen::abi::WgPlacement> = if len == 0 {
            Vec::new()
        } else if !(guard.out.data as usize).is_multiple_of(std::mem::align_of::<
            crate::engine3d::config_3d::worldgen::abi::WgPlacement,
        >()) {
            let message =
                format!("wg_scatter({blueprint_id}): buffer con alineación inválida (len={len})");
            self.worldgen.last_error = Some(message.clone());
            send_event(&EngineEvent::WorldGenError { message });
            return;
        } else {
            unsafe { std::slice::from_raw_parts(guard.out.data, len) }.to_vec()
        };
        // Free exactly once before mutating engine state.
        drop(guard);
        // El préstamo de `library` termina aquí; a partir de este punto se
        // puede mutar `self` para colocar las entidades.

        // 3) Encola las colocaciones; el tick las spawnea con presupuesto.
        let display = meta
            .template_name
            .clone()
            .unwrap_or_else(|| blueprint_id.clone());
        // Registrar las reglas para la persistencia (F8): misma regla por id se
        // sustituye.
        if let Some(slot) = self
            .worldgen
            .scatter_rules
            .iter_mut()
            .find(|(id, _)| *id == blueprint_id)
        {
            slot.1 = rules_json.to_string();
        } else {
            self.worldgen
                .scatter_rules
                .push((blueprint_id.clone(), rules_json.to_string()));
        }
        let origin = self.worldgen.scene_offset;
        let remaining: VecDeque<PendingScatterPose> = placements
            .iter()
            .enumerate()
            .filter_map(|(index, placement)| {
                let position = [
                    placement.position[0] + origin.x,
                    placement.position[1] + origin.y,
                    placement.position[2] + origin.z,
                ];
                if !self.world_bounds_3d.contains_xz(position[0], position[2]) {
                    return None;
                }
                Some(PendingScatterPose {
                    position,
                    rotation: glam::Quat::from_rotation_y(placement.yaw).to_array(),
                    scale: placement.scale,
                    index,
                })
            })
            .collect();
        if remaining.is_empty() {
            send_event(&EngineEvent::WorldGenScatterDone {
                blueprint_id,
                count: 0,
            });
            return;
        }
        self.worldgen.scatter_jobs.push_back(PendingScatterJob {
            blueprint_id,
            model_path,
            display,
            category: meta.category.clone(),
            physics_enabled: meta
                .physics_enabled
                .unwrap_or(meta.colision.unwrap_or(false)),
            physics_type: meta
                .physics_type
                .clone()
                .unwrap_or_else(|| "dynamic".to_string()),
            remaining,
            placed: 0,
        });
    }

    /// Restaura la sección `worldGen3d` del `.save` (F8): config + colocaciones.
    ///
    /// La geometría NO se persiste: se regenera desde seed+config si el plugin
    /// está cargado (arranque automático de la cola con presupuesto por frame).
    /// Las colocaciones de blueprints se recolocan por el registro existente,
    /// sin depender de la DLL.
    pub fn restore_worldgen_3d(
        &mut self,
        project: &crate::engine3d::engine::load_proyect::ProjectSaveData,
    ) {
        let Some(section) = &project.worldGen3d else {
            return;
        };

        // 1) Config (se aplica si la DLL está cargada; si no, queda pendiente).
        if let Some(config) = section.get("config") {
            self.worldgen_set_config(config.to_string());
        }

        // 2) Reglas de scatter guardadas (para re-scatters futuros).
        if let Some(rules) = section.get("scatterRules").and_then(|r| r.as_array()) {
            for rule in rules {
                let Some(id) = rule.get("blueprintId").and_then(|v| v.as_str()) else {
                    continue;
                };
                self.worldgen
                    .scatter_rules
                    .push((id.to_string(), rule.to_string()));
            }
        }

        // 3) Colocaciones guardadas: recolocación por el registro de blueprints.
        let placements = section
            .get("placements")
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        for placement in &placements {
            let (Some(blueprint_id), Some(position)) = (
                placement.get("blueprintId").and_then(|v| v.as_str()),
                placement
                    .get("position")
                    .and_then(|v| serde_json::from_value::<[f32; 3]>(v.clone()).ok()),
            ) else {
                continue;
            };
            let rotation = placement
                .get("rotation")
                .and_then(|v| serde_json::from_value::<[f32; 4]>(v.clone()).ok())
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let scale = placement
                .get("scale")
                .and_then(|v| serde_json::from_value::<[f32; 3]>(v.clone()).ok())
                .unwrap_or([1.0, 1.0, 1.0]);

            let Some(meta) = self.blueprint_registry.get(blueprint_id).cloned() else {
                log::warn!(
                    "[worldgen] colocación omitida: blueprint «{blueprint_id}» no registrado"
                );
                continue;
            };
            let Some(model_path) = meta.model.clone() else {
                continue;
            };
            if let Err(error) = self.ensure_static_model_cached(&model_path) {
                log::warn!("[worldgen] colocación sin modelo («{blueprint_id}»): {error}");
                continue;
            }
            let display = meta
                .template_name
                .clone()
                .unwrap_or_else(|| blueprint_id.to_string());
            let Some(entity_id) = self.spawn_cached_model_entity_at(
                &model_path,
                position,
                rotation,
                scale,
                &format!("{display} (restaurado)"),
                "model",
                Some(blueprint_id.to_string()),
                meta.category.clone(),
                meta.physics_enabled
                    .unwrap_or(meta.colision.unwrap_or(false)),
                meta.physics_type.as_deref().unwrap_or("dynamic"),
                None,
                false,
            ) else {
                continue;
            };
            self.worldgen.placements.push(WorldgenPlacement {
                blueprint_id: blueprint_id.to_string(),
                position,
                rotation,
                scale,
                entity_id,
            });
        }

        // 4) Generación del terreno: automática si el plugin está cargado.
        // Restaurar no quita el suelo: ese check solo viaja con Generar mundo.
        if self.worldgen.library.is_some() && self.worldgen.config_json.is_some() {
            self.worldgen_start(false, false);
        }

        // 5) Terraforming edits: se parsean tras `worldgen_start` (que limpia
        // el estado al regenerar) para reaplicarlos al subir cada chunk, o
        // de inmediato sobre el suelo checker si no hay chunks.
        if let Some(edits) = section.get("terraformEdits").and_then(|e| e.as_array()) {
            let mut strokes: Vec<Vec<rai_engine_core::terraform::TerraformSegment>> = Vec::new();
            for stroke in edits {
                let segments: Vec<rai_engine_core::terraform::TerraformSegment> = stroke
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                serde_json::from_value::<
                                    rai_engine_core::terraform::TerraformSegment,
                                >(item.clone())
                                .ok()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !segments.is_empty() {
                    strokes.push(segments);
                }
            }
            if !strokes.is_empty() {
                self.worldgen.terrain_edits = strokes;
                self.reapply_terrain_edits_to_ground();
            }
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
    }

    // -- Tick por frame -------------------------------------------------------

    /// Drena el worker y sube como máximo [`CHUNKS_PER_FRAME`] mallas a GPU.
    /// Scan y `wg_mesh_chunk` corren en `rai-worldgen`, no en este hilo.
    /// El scatter se drena siempre (también tras Complete) para no congelar.
    pub fn worldgen_tick(&mut self) {
        self.worldgen_poll_terrain_prep();
        self.worldgen_tick_scatter();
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
        let mut uploaded = 0usize;
        while !materials_pending && uploaded < CHUNKS_PER_FRAME {
            let Some(chunk) = self.worldgen.gpu_queue.pop_front() else {
                break;
            };
            if self.worldgen_upload_cpu_chunk(chunk).is_err() {
                return;
            }
            uploaded += 1;
        }
        if uploaded > 0 {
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

    fn worldgen_cancel_worker(&mut self) {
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
        let job = WorldgenJob::Run(Box::new(WorldgenRunJob {
            generation,
            handle,
            create_json,
            ffi,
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
        if replace_ground {
            self.remove_default_ground();
        }
        send_event(&EngineEvent::WorldGenStatus {
            state: self.worldgen.status.as_str().to_string(),
        });
        send_event(&EngineEvent::WorldGenCompleted {
            chunks: self.worldgen.completed_chunks,
        });
    }

    // -- Internos -------------------------------------------------------------

    fn worldgen_set_status(&mut self, status: WorldgenStatus) {
        self.worldgen.status = status;
    }

    /// Libera el handle con la biblioteca que lo creó. No suelta la DLL.
    fn worldgen_release_world(&mut self) {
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
    fn worldgen_despawn_scene(&mut self) {
        let keys: Vec<ChunkKey> = self.worldgen.spawned.keys().copied().collect();
        for key in keys {
            self.worldgen_remove_spawned_chunk(key);
        }
        let placements = std::mem::take(&mut self.worldgen.placements);
        for placement in placements {
            if placement.entity_id != 0 {
                self.world.despawn(placement.entity_id);
            }
        }
    }

    /// Quita un chunk de la escena: collider, malla y entidad, sin tocar el
    /// resto de índices de `self.meshes`.
    fn worldgen_remove_spawned_chunk(&mut self, key: ChunkKey) {
        let Some(chunk) = self.worldgen.spawned.remove(&key) else {
            return;
        };
        self.physics.remove_entity_body(chunk.entity_id);
        self.entity_colision.remove(&chunk.entity_id);
        self.worldgen.entity_splat_tile.remove(&chunk.entity_id);
        self.worldgen_retire_mesh(chunk.mesh_idx);
        self.world.despawn(chunk.entity_id);
    }

    /// Despacha las instancias de scatter fuera del mundo visible (p. ej. tras
    /// encoger una cara) y deja solo las que siguen dentro.
    fn worldgen_drop_placements_outside(&mut self, bounds: &WorldBounds3D) {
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
    fn attach_terrain_collider(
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
        self.entity_colision.insert(entity_id, true);
    }

    /// Quita escena y handle previos. `wg_world_create` corre en el worker.
    fn worldgen_reset_generation_state(&mut self) {
        self.worldgen_cancel_worker();
        self.worldgen_despawn_scene();
        self.worldgen_release_world();
        self.worldgen.scatter_jobs.clear();
        self.worldgen.pending.clear();
        self.worldgen.scan = None;
        self.worldgen.column_epoch = self.worldgen.column_epoch.wrapping_add(1);
        self.worldgen.columns.clear();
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
    }

    /// Coloca como máximo [`PLACEMENTS_PER_FRAME`] instancias de scatter.
    fn worldgen_tick_scatter(&mut self) {
        let mut spawned = 0usize;
        while spawned < PLACEMENTS_PER_FRAME {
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
            let Some(pose) = self
                .worldgen
                .scatter_jobs
                .front_mut()
                .and_then(|job| job.remaining.pop_front())
            else {
                break;
            };
            let name = format!("{} #{}", display, pose.index);
            let Some(entity_id) = self.spawn_cached_model_entity_at(
                &model_path,
                pose.position,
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
            self.worldgen.placements.push(WorldgenPlacement {
                blueprint_id,
                position: pose.position,
                rotation: pose.rotation,
                scale: pose.scale,
                entity_id,
            });
            if let Some(job) = self.worldgen.scatter_jobs.front_mut() {
                job.placed += 1;
            }
            spawned += 1;
        }
    }

    /// Sube a GPU un chunk ya mesheado en el worker. Recorta al mundo visible.
    fn worldgen_upload_cpu_chunk(&mut self, chunk: PendingCpuChunk) -> Result<(), ()> {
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
            return Ok(());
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
        Ok(())
    }

    /// Lanza (si no corre ya) el hilo `rai-terrain-prep`: decodifica las 7
    /// fotos 4K y las reduce al lado del array fuera del hilo principal.
    /// Con la base ya empaquetada en GPU (o el hilo en curso) no hace nada,
    /// así que generar dos veces en la sesión no repite el trabajo.
    fn worldgen_launch_terrain_prep(&mut self) {
        if !terrain_prep_should_launch(
            self.worldgen.material_base,
            self.worldgen.terrain_prep_rx.is_some(),
        ) {
            return;
        }
        let Some(dir) = terrain_material_dir(self.worldgen.library_path.as_deref()) else {
            log::warn!("[worldgen] no están las texturas de terreno junto al plugin");
            return;
        };
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        self.worldgen.terrain_prep_token = self.worldgen.terrain_prep_token.wrapping_add(1);
        let token = self.worldgen.terrain_prep_token;
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-prep".into())
            .spawn(move || {
                let result = decode_terrain_layers(&dir, cap, side);
                let _ = tx.send((token, result));
            });
        match spawned {
            Ok(_) => {
                self.worldgen.terrain_prep_rx = Some(rx);
            }
            Err(error) => {
                log::warn!("[worldgen] no se pudo lanzar el hilo de texturas de terreno: {error}");
            }
        }
    }

    /// Descarta una preparación de texturas en curso: se suelta el receptor
    /// (el hilo de fondo termina al intentar enviar) y el token deja de
    /// coincidir con cualquier resultado aún en vuelo.
    fn worldgen_invalidate_terrain_prep(&mut self) {
        self.worldgen.terrain_prep_token = self.worldgen.terrain_prep_token.wrapping_add(1);
        self.worldgen.terrain_prep_rx = None;
    }

    /// Recoge el resultado del hilo de texturas si ya está y lo sube a GPU.
    /// Sin resultado todavía no hace nada: nunca espera al hilo de fondo.
    fn worldgen_poll_terrain_prep(&mut self) {
        let received = {
            let Some(rx) = self.worldgen.terrain_prep_rx.as_ref() else {
                return;
            };
            rx.try_recv()
        };
        match received {
            Ok((token, result)) => {
                self.worldgen.terrain_prep_rx = None;
                if token != self.worldgen.terrain_prep_token {
                    return;
                }
                match result {
                    Ok(layers) => self.pack_terrain_material_layers(layers),
                    Err(message) => log::warn!("[worldgen] {message}"),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.worldgen.terrain_prep_rx = None;
                log::warn!("[worldgen] el hilo de texturas de terreno terminó sin resultado");
            }
        }
    }

    /// Sube a GPU Grass, Dirt, Clay, Sand, Stone, Snow y Mud ya preparados
    /// en fondo, en ese orden y en un solo tick (las capas deben quedar
    /// seguidas: entre la de aislamiento y Forest no puede empaquetar nada más).
    /// El 4K ya se descartó al preparar: de lejos el GPU usa un mip pequeño.
    fn pack_terrain_material_layers(&mut self, layers: Vec<Vec<Vec<u8>>>) {
        if self.worldgen.material_base.is_some() || layers.len() != TERRAIN_MATERIAL_FILES.len() {
            return;
        }
        // Capa 0 = checker del editor. Grass es la primera foto: si queda al lado,
        // un sampler LINEAR mezcla ambas y la pradera se ve a cuadros.
        if !self.pack_terrain_isolation_layer() {
            return;
        }
        let mut base_layers = [0u32; 8];
        for (index, prepared) in layers.iter().enumerate() {
            let name = TERRAIN_MATERIAL_FILES[index];
            let Ok(layer) = self
                .texture_array
                .pack_prepared_mips(&self.vulkan, prepared)
            else {
                log::warn!("[worldgen] no se pudo subir {name}");
                return;
            };
            if index == 0 && layer == crate::engine3d::texture::TextureArray::fallback_layer() {
                log::warn!("[worldgen] Grass no puede usar la capa 0 (checker del editor)");
                return;
            }
            base_layers[index] = layer;
            log::info!(
                "[worldgen] {name} quedó en la capa {layer} (GPU {} + mips)",
                self.texture_array.side()
            );
        }
        let consecutive = base_layers.windows(2).all(|pair| pair[1] == pair[0] + 1);
        if !consecutive {
            log::warn!("[worldgen] las texturas de terreno no quedaron en capas seguidas");
            return;
        }
        self.worldgen.material_base = Some(base_layers[0]);
    }

    /// Lanza el hilo que prepara las fotos de terreno capa a capa para
    /// re-aplicar el tier: decodifica y reduce cada foto en fondo y entrega
    /// los resultados por un canal acotado (1) para que el hilo principal
    /// suba **una** capa por paso del job, sin decodificar las 7 en el frame.
    /// `None` si no hay base empaquetada o no están las fotos junto al
    /// plugin (el terreno sigue como está, igual que antes).
    pub fn launch_terrain_tier_prep(
        &mut self,
    ) -> Option<std::sync::mpsc::Receiver<PreparedTerrainTierLayer>> {
        self.worldgen.material_base?;
        let dir = terrain_material_dir(self.worldgen.library_path.as_deref())?;
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-tier-prep".to_string())
            .spawn(move || {
                for (index, name) in TERRAIN_MATERIAL_FILES.iter().enumerate() {
                    let mips = decode_terrain_layer(&dir.join(name), cap, side);
                    if tx.send(PreparedTerrainTierLayer { index, mips }).is_err() {
                        break;
                    }
                }
            });
        match spawned {
            Ok(_) => Some(rx),
            Err(error) => {
                log::warn!(
                    "[worldgen] no se pudo lanzar el hilo de preparación de terreno del tier: {error}"
                );
                None
            }
        }
    }

    /// Re-sube **una** capa de terreno ya preparada en fondo, reutilizando su
    /// capa del atlas (`material_base + index`) para no invalidar `tex_idx`
    /// ni agotar `tex_layers`. Consume la cadena completa por
    /// `reupload_chain`, que elige el mip según el tope vivo y lo reescala
    /// al lado vivo del array: una preparación lanzada con otro tier no se
    /// sube a ciegas. Si la capa falló al prepararse o al subirse se avisa
    /// y conserva su contenido anterior; las demás siguen.
    pub fn upload_prepared_terrain_tier_layer(&mut self, prepared: PreparedTerrainTierLayer) {
        let Some(base) = self.worldgen.material_base else {
            return;
        };
        let Some(name) = TERRAIN_MATERIAL_FILES.get(prepared.index) else {
            return;
        };
        let mips = match prepared.mips {
            Ok(mips) => mips,
            Err(message) => {
                log::warn!("[worldgen] no se pudo preparar {name} para el tier: {message}");
                return;
            }
        };
        if let Err(error) =
            self.texture_array
                .reupload_chain(&self.vulkan, base + prepared.index as u32, &mips)
        {
            log::warn!("[worldgen] no se pudo re-aplicar el tier a {name}: {error}");
        }
    }

    /// Reserva una capa verde entre el checker y Grass para que no sean vecinas.
    fn pack_terrain_isolation_layer(&mut self) -> bool {
        const PAD: [u8; 4] = [79, 133, 61, 255];
        let fallback = crate::engine3d::texture::TextureArray::fallback_layer();
        for _ in 0..2 {
            match self.texture_array.pack(&self.vulkan, &PAD, 1, 1) {
                Ok(layer) if layer != fallback => return true,
                Ok(_) => continue,
                Err(error) => {
                    log::warn!(
                        "[worldgen] no se pudo reservar el aislamiento del terreno: {error}"
                    );
                    return false;
                }
            }
        }
        log::warn!("[worldgen] no quedó capa libre para aislar Grass del checker");
        false
    }

    /// Textura de fallback compartida (checker) si la DLL no entrega albedo.
    fn worldgen_ensure_fallback_texture(&mut self) -> usize {
        if let Some(tex_idx) = self.worldgen.fallback_tex_idx {
            return tex_idx;
        }
        let tex_idx = self.pack_scene_checker_texture();
        self.worldgen.fallback_tex_idx = Some(tex_idx);
        tex_idx
    }
}

/// Sella en el atlas los splats primario y de bosque ya copiados por el worker.
fn worldgen_stamp_column_splat(
    texture_array: &mut crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    columns: &mut HashMap<(i32, i32), (usize, u32, u32, u64)>,
    atlas: &mut SplatAtlas,
    tex_layers: &mut Vec<crate::engine3d::texture::TextureLayer>,
    epoch: u64,
    cx: i32,
    cz: i32,
    splat: Option<(&[u8], u32)>,
    forest_splat: Option<(&[u8], u32)>,
) -> Option<(usize, u32, u32)> {
    if let Some(&(tex_idx, tile, forest_tile, cached_epoch)) = columns.get(&(cx, cz))
        && cached_epoch == epoch
    {
        return Some((tex_idx, tile, forest_tile));
    }
    let Some((pixels, dim)) = splat else {
        return columns
            .get(&(cx, cz))
            .map(|(tex_idx, tile, forest_tile, _)| (*tex_idx, *tile, *forest_tile));
    };
    let (forest_pixels, forest_dim) = forest_splat.unwrap_or((pixels, dim));

    if let Some(&(tex_idx, tile, forest_tile, _)) = columns.get(&(cx, cz)) {
        let primary_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            tile,
            pixels,
            dim,
        );
        let forest_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            forest_tile,
            forest_pixels,
            forest_dim,
        );
        if primary_ok && forest_ok {
            columns.insert((cx, cz), (tex_idx, tile, forest_tile, epoch));
            return Some((tex_idx, tile, forest_tile));
        }
        return Some((tex_idx, tile, forest_tile));
    }

    if let Some((tex_idx, tile, forest_tile)) =
        alloc_splat_tile_pair(texture_array, vulkan, atlas, tex_layers)
    {
        let primary_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            tile,
            pixels,
            dim,
        );
        let forest_ok = stamp_splat_tile(
            texture_array,
            vulkan,
            tex_layers,
            tex_idx,
            forest_tile,
            forest_pixels,
            forest_dim,
        );
        if primary_ok && forest_ok {
            columns.insert((cx, cz), (tex_idx, tile, forest_tile, epoch));
            return Some((tex_idx, tile, forest_tile));
        }
        log::warn!("[worldgen] no se pudo sellar el splat de la columna ({cx},{cz}) en el atlas");
    } else {
        log::warn!("[worldgen] atlas de splats lleno: la columna ({cx},{cz}) usa el fallback");
    }
    columns
        .get(&(cx, cz))
        .map(|(tex_idx, tile, forest_tile, _)| (*tex_idx, *tile, *forest_tile))
}

/// Reserva dos tiles (primario y bosque) en la misma página del atlas.
fn alloc_splat_tile_pair(
    texture_array: &mut crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    atlas: &mut SplatAtlas,
    tex_layers: &mut Vec<crate::engine3d::texture::TextureLayer>,
) -> Option<(usize, u32, u32)> {
    let per_page = SPLAT_ATLAS_TILES_PER_PAGE;
    let page = (atlas.next_tile / per_page) as usize;
    let tile = atlas.next_tile % per_page;
    // Mantener el par en la misma página para que ambos tiles compartan capa GPU.
    if tile + 1 >= per_page {
        atlas.next_tile = ((page as u32) + 1) * per_page;
        return alloc_splat_tile_pair(texture_array, vulkan, atlas, tex_layers);
    }
    while atlas.pages.len() <= page {
        let blank = vec![0u8; (SPLAT_SOURCE_TILE_PX * SPLAT_SOURCE_TILE_PX * 4) as usize];
        match texture_array.pack(vulkan, &blank, SPLAT_SOURCE_TILE_PX, SPLAT_SOURCE_TILE_PX) {
            Ok(gpu_layer)
                if gpu_layer != crate::engine3d::texture::TextureArray::fallback_layer() =>
            {
                let tex_idx = tex_layers.len();
                tex_layers.push(gpu_layer);
                atlas.pages.push(tex_idx);
            }
            Ok(_) => {
                log::warn!("[worldgen] no hay capa GPU libre para una página del atlas de splats");
                return None;
            }
            Err(error) => {
                log::warn!("[worldgen] no se pudo crear una página del atlas de splats: {error}");
                return None;
            }
        }
    }
    let tex_idx = *atlas.pages.get(page)?;
    atlas.next_tile = atlas.next_tile.saturating_add(2);
    Some((tex_idx, tile, tile + 1))
}

/// Copia el splat (lod 0) en el tile del atlas, sin inflarlo al lado de la
/// capa: el tile mide `side / SPLAT_ATLAS_TILES` (64 px con el array a 1024,
/// 32 px con el array a 512 del tier Low).
fn stamp_splat_tile(
    texture_array: &crate::engine3d::texture::TextureArray,
    vulkan: &crate::engine3d::vulkan::SharedGpu,
    tex_layers: &[crate::engine3d::texture::TextureLayer],
    tex_idx: usize,
    tile: u32,
    pixels: &[u8],
    dim: u32,
) -> bool {
    let Some(&gpu_layer) = tex_layers.get(tex_idx) else {
        return false;
    };
    let tile_px = crate::engine3d::config_3d::worldgen::types::splat_tile_px(texture_array.side());
    let Some(tile_pixels) = resize_splat_tile(pixels, dim, tile_px) else {
        log::warn!("[worldgen] splat {dim}×{dim} ilegible para un tile de {tile_px}×{tile_px}");
        return false;
    };
    let (tx, tz) = splat_tile_xy(tile);
    let x = tx * tile_px;
    let y = tz * tile_px;
    match texture_array.blit_layer_tile(vulkan, gpu_layer, x, y, &tile_pixels, tile_px, tile_px) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("[worldgen] no se pudo copiar el tile de splat: {error}");
            false
        }
    }
}

/// Ajusta el splat del plugin al lado del tile en la capa. Con el array a 1024
/// el tile mide lo mismo que el origen (64 px) y no se toca un píxel.
fn resize_splat_tile(pixels: &[u8], dim: u32, tile_px: u32) -> Option<Vec<u8>> {
    if dim == 0 || tile_px == 0 || pixels.len() < (dim * dim * 4) as usize {
        return None;
    }
    if dim == tile_px {
        return Some(pixels[..(dim * dim * 4) as usize].to_vec());
    }
    let source = image::RgbaImage::from_raw(dim, dim, pixels.to_vec())?;
    Some(
        image::imageops::resize(
            &source,
            tile_px,
            tile_px,
            image::imageops::FilterType::Triangle,
        )
        .into_raw(),
    )
}

fn splat_tile_xy(tile: u32) -> (u32, u32) {
    (tile % SPLAT_ATLAS_TILES, tile / SPLAT_ATLAS_TILES)
}

/// El recorte al disco interpola UVs; un valor fuera de `[0, 1]` con sampler
/// REPEAT envuelve a la capa 0 (checker) y pinta damero en el terreno.
/// `uv.x >= 1.5` marca interior de cueva (`+2` del mesher); se conserva.
fn clamp_chunk_uvs(vertices: &mut [crate::engine3d::mesh::Vertex]) {
    for vertex in vertices {
        vertex.uv[0] = clamp_terrain_u(vertex.uv[0]);
        vertex.uv[1] = vertex.uv[1].clamp(0.0, 1.0);
    }
}

fn clamp_terrain_u(u: f32) -> f32 {
    if u >= 1.5 {
        2.0 + (u - 2.0).clamp(0.0, 1.0)
    } else {
        u.clamp(0.0, 1.0)
    }
}

fn mix_terrain_u(a: f32, b: f32, t: f32) -> f32 {
    let cave = a >= 1.5 && b >= 1.5;
    let ua = if a >= 1.5 { a - 2.0 } else { a };
    let ub = if b >= 1.5 { b - 2.0 } else { b };
    let u = (ua + (ub - ua) * t).clamp(0.0, 1.0);
    if cave { u + 2.0 } else { u }
}

/// Distancia XZ mínima a la cámara para bajar a LOD 1 (metros). El chunk se
/// genera siempre a LOD 0 dentro de este radio, aunque la celda sea grande.
pub const TERRAIN_LOD1_MIN_DISTANCE_M: f32 = 128.0;
/// Distancia XZ mínima a la cámara para bajar a LOD 2 (metros).
pub const TERRAIN_LOD2_MIN_DISTANCE_M: f32 = 256.0;
/// Celdas de chunk completas alrededor de la cámara antes de bajar a LOD 1:
/// el anillo pegado al foco nunca cambia de nivel entre vecinos inmediatos.
const TERRAIN_LOD1_MIN_CELLS: f32 = 4.0;
/// Ídem para LOD 2.
const TERRAIN_LOD2_MIN_CELLS: f32 = 8.0;

/// Nivel de terreno para una distancia XZ cámara→centro del chunk (m).
///
/// Sin radio de carga radial en este módulo (se genera todo el rectángulo del
/// mundo), el umbral combina metros absolutos con celdas: LOD 1 solo desde
/// `max(128 m, 4 celdas)` y LOD 2 desde `max(256 m, 8 celdas)`. Con el voxel
/// por defecto (1 m, celda de 32 m) eso es 128/256 m; con voxel de 2 m
/// (celda de 64 m), 256/512 m. `lod_enabled = false` o una entrada no finita
/// dan siempre LOD 0 (el comportamiento previo, sin riesgo de huecos).
#[must_use]
pub fn terrain_lod_for_distance(distance_xz_m: f32, cell_m: f32, lod_enabled: bool) -> u32 {
    if !lod_enabled || !distance_xz_m.is_finite() || !cell_m.is_finite() || cell_m <= 0.0 {
        return 0;
    }
    let lod1_min = TERRAIN_LOD1_MIN_DISTANCE_M.max(TERRAIN_LOD1_MIN_CELLS * cell_m);
    let lod2_min = TERRAIN_LOD2_MIN_DISTANCE_M.max(TERRAIN_LOD2_MIN_CELLS * cell_m);
    if distance_xz_m < lod1_min {
        0
    } else if distance_xz_m < lod2_min {
        1
    } else {
        2
    }
}

/// Ordena por capa alta y cercanía, asigna LOD y deja el vector listo para
/// `pop` (el primero a generar queda al final).
///
/// El ancla de distancia es la cámara capturada al planificar la generación
/// (`ScanCursor::camera` en el barrido; la actual en el retrim): es la que ya
/// ordena la cola y no hay cámara viva en el hilo del worker.
pub fn finalize_pending(
    pending: &mut [PendingChunk],
    cell: f32,
    camera: Vec3,
    origin: Vec3,
    lod_enabled: bool,
) {
    pending.sort_by(|a, b| {
        let score = |c: &PendingChunk| -> (i32, f32) {
            let chunk_center = origin
                + Vec3::new(
                    (c.key.0 as f32 + 0.5) * cell,
                    (c.key.1 as f32 + 0.5) * cell,
                    (c.key.2 as f32 + 0.5) * cell,
                );
            (-c.key.1, chunk_center.distance(camera))
        };
        let (layer_a, dist_a) = score(a);
        let (layer_b, dist_b) = score(b);
        layer_a.cmp(&layer_b).then(dist_a.total_cmp(&dist_b))
    });
    // LOD por distancia XZ al ancla: la altura de la capa Y no degrada un
    // chunk bajo la cámara. El mesher del plugin añade la skirt de perímetro
    // en LOD > 0, que cubre el escalón contra el vecino fino cuando el lado
    // grueso queda por encima; con grueso < fino puede quedar una banda
    // residual (medida ≤ 0,11 m en campo real; subpíxel a ≥ 128 m, sin
    // verificación visual en runtime).
    for chunk in pending.iter_mut() {
        let center_xz = (
            origin.x + (chunk.key.0 as f32 + 0.5) * cell,
            origin.z + (chunk.key.2 as f32 + 0.5) * cell,
        );
        let distance_xz = ((center_xz.0 - camera.x) * (center_xz.0 - camera.x)
            + (center_xz.1 - camera.z) * (center_xz.1 - camera.z))
            .sqrt();
        chunk.lod = terrain_lod_for_distance(distance_xz, cell, lod_enabled);
    }
    pending.reverse();
}

/// Caja local de los vértices de un chunk, en el espacio de la DLL.
fn chunk_vertex_aabb(vertices: &[crate::engine3d::mesh::Vertex]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for vertex in vertices {
        let position = Vec3::from_array(vertex.position);
        min = min.min(position);
        max = max.max(position);
    }
    (min, max)
}

pub(crate) const TERRAIN_MATERIAL_FILES: [&str; 8] = [
    "Grass.jpg",
    "Dirt.jpg",
    "Clay.jpg",
    "Sand.jpg",
    "Stone.jpg",
    "Snow.jpg",
    "Mud.jpg",
    "Forest_BaseColor.jpg",
];

/// Una foto de terreno preparada en fondo para re-aplicar el tier: su
/// índice en `TERRAIN_MATERIAL_FILES` y su cadena de mips completa
/// (mip 0 → 1×1), lista para subir (o el motivo del fallo de esa capa).
pub struct PreparedTerrainTierLayer {
    pub index: usize,
    pub mips: Result<Vec<Vec<u8>>, String>,
}

/// ¿Hay que lanzar el hilo de preparación de texturas de terreno? Solo con
/// la base aún sin empaquetar y sin preparación en curso: con la base ya en
/// GPU, generar otra vez en la sesión no repite el trabajo.
fn terrain_prep_should_launch(material_base: Option<u32>, loading: bool) -> bool {
    material_base.is_none() && !loading
}

/// ¿Siguen las texturas de terreno en preparación? Mientras tanto el tick
/// retiene las subidas de chunks: sin base en GPU el terreno saldría con el
/// sombreado de modelo en vez del splat del plugin.
fn terrain_prep_pending(material_base: Option<u32>, loading: bool) -> bool {
    material_base.is_none() && loading
}

/// Decodifica una foto de terreno y la deja preparada como **cadena de mips
/// completa** de `side`×`side` hasta 1×1: réplica exacta del trabajo CPU
/// de `TextureArray::pack` para el mip 0 (tope del tier + resize Triangle
/// al lado del array) más los niveles generados aquí, en fondo, con el
/// mismo generador 2×2 (`generate_mip_chain_owned`) que usa el camino
/// comprimido. La cadena completa es lo que el validador de
/// `pack_prepared_mips` acepta sin entrar en su rama de error; entregar
/// solo el mip 0 se leía como «cadena inválida» en cada capa. La subida
/// sigue regenerando la cadena en GPU desde el mip 0, igual que `pack`.
fn decode_terrain_layer(
    path: &std::path::Path,
    cap: u32,
    side: u32,
) -> Result<Vec<Vec<u8>>, String> {
    let image =
        crate::engine3d::assets::image_decode::decode_image_file(path).ok_or_else(|| {
            format!(
                "no se pudo abrir {}: imagen inválida o fuera de los límites de decodificación",
                path.display()
            )
        })?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let (clamped, clamped_w, clamped_h) =
        crate::engine3d::texture::clamp_rgba_to_max_source_dim(rgba.into_raw(), width, height, cap);
    let base = if clamped_w == side && clamped_h == side {
        clamped
    } else if let Some(img) = image::RgbaImage::from_raw(clamped_w, clamped_h, clamped) {
        image::imageops::resize(&img, side, side, image::imageops::FilterType::Triangle).into_raw()
    } else {
        vec![255; (side * side * 4) as usize]
    };
    Ok(crate::engine3d::texture::generate_mip_chain_owned(
        base, side, side,
    ))
}

/// Las 7 fotos de terreno preparadas en el orden de `TERRAIN_MATERIAL_FILES`.
/// Corre en el hilo `rai-terrain-prep`; el primer error aborta el conjunto
/// (como hacía la subida síncrona al arrancar la generación).
fn decode_terrain_layers(
    dir: &std::path::Path,
    cap: u32,
    side: u32,
) -> Result<Vec<Vec<Vec<u8>>>, String> {
    TERRAIN_MATERIAL_FILES
        .iter()
        .map(|name| decode_terrain_layer(&dir.join(name), cap, side))
        .collect()
}

/// Fotos de suelo del plugin: `terrain/` al lado de la DLL, o el checkout
/// `worldgen/assets/terrain` en desarrollo.
fn terrain_material_dir(library_path: Option<&str>) -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Some(parent) = library_path.and_then(|path| std::path::Path::new(path).parent()) {
        dirs.push(parent.join("terrain"));
    }
    if let Ok(env_dll) = std::env::var("RAI_WORLDGEN_DLL")
        && let Some(parent) = std::path::Path::new(&env_dll).parent()
    {
        dirs.push(parent.join("terrain"));
    }
    dirs.push(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/worldgen/assets/terrain"),
    );
    dirs.into_iter()
        .find(|dir| dir.join(TERRAIN_MATERIAL_FILES[0]).is_file())
}

#[cfg(test)]
pub mod terrain_material_tests {
    use super::{TERRAIN_MATERIAL_FILES, terrain_material_dir};

    #[test]
    fn terrain_photos_are_on_disk_with_grass_first() {
        assert_eq!(TERRAIN_MATERIAL_FILES[0], "Grass.jpg");
        let dir = terrain_material_dir(None).expect("worldgen/assets/terrain/Grass.jpg");
        for name in TERRAIN_MATERIAL_FILES {
            assert!(
                dir.join(name).is_file(),
                "falta la foto de terreno {name} en {}",
                dir.display()
            );
        }
    }

    #[test]
    fn grass_jpeg_decodes_green_not_a_checker() {
        let path = terrain_material_dir(None)
            .expect("worldgen/assets/terrain")
            .join("Grass.jpg");
        let image = image::open(&path).expect("Grass.jpg").to_rgba8();
        let (width, height) = image.dimensions();
        assert!(width >= 256 && height >= 256, "{width}x{height}");
        let pixels = image.as_raw();
        let mut r = 0u64;
        let mut g = 0u64;
        let mut b = 0u64;
        let mut n = 0u64;
        let step = (width / 32).max(1);
        let mut y = 0u32;
        while y < height {
            let mut x = 0u32;
            while x < width {
                let i = ((y * width + x) * 4) as usize;
                r += pixels[i] as u64;
                g += pixels[i + 1] as u64;
                b += pixels[i + 2] as u64;
                n += 1;
                x += step;
            }
            y += step;
        }
        let (ar, ag, ab) = (r / n, g / n, b / n);
        assert!(
            ag + 8 > ar && ag + 8 > ab,
            "Grass.jpg no decodifica a verde (avg {ar},{ag},{ab})"
        );
    }

    #[test]
    fn una_foto_preparada_queda_reducida_al_lado_y_sigue_verde() {
        // La preparación en fondo debe entregar el mismo mip 0 que empaquetaba
        // `pack` en el hilo principal: lado pedido en ambos ejes y contenido
        // de la foto (Grass verde, no el relleno blanco de error). El resto
        // de la cadena son niveles reducidos del mismo mip 0.
        let dir = terrain_material_dir(None).expect("worldgen/assets/terrain");
        let chain = super::decode_terrain_layer(&dir.join("Grass.jpg"), 64, 64)
            .expect("Grass.jpg debe prepararse");
        let layer = &chain[0];
        assert_eq!(layer.len(), 64 * 64 * 4);
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        for px in layer.as_chunks::<4>().0 {
            r += px[0] as u64;
            g += px[1] as u64;
            b += px[2] as u64;
            n += 1;
        }
        let (ar, ag, ab) = (r / n, g / n, b / n);
        assert!(
            ag + 8 > ar && ag + 8 > ab,
            "Grass preparada no es verde (avg {ar},{ag},{ab})"
        );
    }

    #[test]
    fn la_preparacion_entrega_la_cadena_completa_sin_rama_de_error() {
        // Entregar solo el mip 0 hacía que `pack_prepared_mips` leyera la
        // capa como «mip chain inválida (1 niveles)» y reconstruyera en
        // cada subida. La preparación debe entregar la cadena entera
        // (lado → … → 1×1), que es exactamente lo que el validador de
        // `pack_prepared_mips` acepta sin entrar en esa rama.
        let dir = terrain_material_dir(None).expect("worldgen/assets/terrain");
        let chain = super::decode_terrain_layer(&dir.join("Grass.jpg"), 64, 64)
            .expect("Grass.jpg debe prepararse");
        let expected_sides = [64u32, 32, 16, 8, 4, 2, 1];
        assert_eq!(chain.len(), expected_sides.len());
        for (mip, &side) in chain.iter().zip(expected_sides.iter()) {
            assert_eq!(
                mip.len(),
                (side * side * 4) as usize,
                "nivel de {side}×{side} con tamaño incorrecto"
            );
        }
        assert!(
            crate::engine3d::texture::layer_mip_chain_valid_for_array(&chain),
            "la cadena preparada debe validar para el array sin rama de error"
        );
        assert_eq!(
            crate::engine3d::texture::layer_mip_chain_base_side(&chain),
            Some(64)
        );
    }

    #[test]
    fn la_base_empaquetada_no_relanza_ni_bloquea() {
        use super::{terrain_prep_pending, terrain_prep_should_launch};
        // Sin base y sin hilo: toca lanzar; nada retiene las subidas.
        assert!(terrain_prep_should_launch(None, false));
        assert!(!terrain_prep_pending(None, false));
        // Hilo en curso: ni relanzar ni subir chunks antes de la base.
        assert!(!terrain_prep_should_launch(None, true));
        assert!(terrain_prep_pending(None, true));
        // Base ya en GPU: una segunda generación no repite el trabajo,
        // aunque quedara algún estado de preparación transitorio.
        assert!(!terrain_prep_should_launch(Some(3), false));
        assert!(!terrain_prep_pending(Some(3), false));
        assert!(!terrain_prep_should_launch(Some(3), true));
        assert!(!terrain_prep_pending(Some(3), true));
    }
}
/// Suelo más bajo del terreno, en metros. Debe coincidir con
/// `rai_worldgen::config::TERRAIN_FLOOR`.
const TERRAIN_FLOOR: f32 = 2.0;
/// Hueco bajo las llanuras. Debe coincidir con
/// `rai_worldgen::config::TERRAIN_PLAINS_CLEARANCE`.
const TERRAIN_PLAINS_CLEARANCE: f32 = 6.0;

/// Ancho y largo reales de la rejilla. `chunk_grid` redondea hacia arriba, así
/// que la huella puede pasar del ancho nominal; el centrado usa esta medida.
#[cfg(test)]
fn generated_footprint(config: &WgConfigLite) -> (f32, f32) {
    let (chunks_x, chunks_z, _) = chunk_grid(config);
    let cell = crate::engine3d::config_3d::worldgen::abi::CHUNK_SIZE as f32
        * config.resolution.voxel_size.max(0.001);
    (chunks_x as f32 * cell, chunks_z as f32 * cell)
}

/// Esquina mínima del mundo (XZ) y apoyo del terreno en y = 0.
fn scene_offset(min_x: f32, min_z: f32) -> Vec3 {
    Vec3::new(min_x, -(TERRAIN_FLOOR + TERRAIN_PLAINS_CLEARANCE), min_z)
}

/// Radio equivalente del generador (solo para escalas de features/tests).
#[cfg(test)]
fn generator_world_radius(extent_x: f32, extent_z: f32) -> f32 {
    extent_x.min(extent_z) * 0.5
}

/// Rejilla de chunks que cubren los límites del mundo.
#[cfg(test)]
fn chunk_grid(config: &WgConfigLite) -> (i32, i32, i32) {
    chunk_grid_size(
        config.bounds.width,
        config.bounds.length,
        config.bounds.height,
        config.resolution.voxel_size,
    )
}

/// Capas Y a barrer: cubre montañas altas y cuevas bajo el piso actual.
fn scan_y_span(cell: f32) -> (i32, i32) {
    let cell = cell.max(0.001);
    let layers = (MAX_WORLD_HEIGHT_3D / cell).ceil().max(1.0) as i32;
    (-layers, layers)
}

/// Rejilla de chunks de un rectángulo de generación (ancho × largo).
fn chunk_grid_size(width: f32, length: f32, height: f32, voxel: f32) -> (i32, i32, i32) {
    let cell = CHUNK_SIZE as f32 * voxel.max(0.001);
    let chunks_x = (width / cell).ceil().max(1.0) as i32;
    let chunks_z = (length / cell).ceil().max(1.0) as i32;
    let max_y = (height / cell).ceil() as i32;
    (chunks_x, chunks_z, max_y)
}

/// Margen de crecimiento alrededor del mundo visible, por lado (100 %). El
/// área generada puede triplicar el mundo; el grade, los rasgos y su densidad
/// se escalan al tamaño visible (`visibleWidth/visibleLength`).
const GENERATION_MARGIN_FRACTION: f32 = 1.0;
/// Límites del rectángulo que acepta `WorldGenConfig` (`validate`).
const GENERATION_MIN_SPAN: f32 = 30.0;
const GENERATION_MAX_SPAN: f32 = 2000.0;

/// Rectángulo que entrega el plugin: el mundo visible más un margen, para que
/// crecer una cara solo genere la franja nueva.
fn generation_area(bounds: &WorldBounds3D) -> GenerationArea {
    let width = (bounds.width() * (1.0 + GENERATION_MARGIN_FRACTION * 2.0))
        .clamp(GENERATION_MIN_SPAN, GENERATION_MAX_SPAN);
    let depth = (bounds.depth() * (1.0 + GENERATION_MARGIN_FRACTION * 2.0))
        .clamp(GENERATION_MIN_SPAN, GENERATION_MAX_SPAN);
    let center = bounds.center();
    GenerationArea {
        min_x: center.x - width * 0.5,
        min_z: center.z - depth * 0.5,
        width,
        depth,
    }
}

/// Copia el JSON de config fijando el área generada y el rectángulo visible
/// (grade/rasgos) dentro de esa área.
fn config_with_bounds(config_json: &str, area: &GenerationArea, world: &WorldBounds3D) -> String {
    let mut value: serde_json::Value =
        serde_json::from_str(config_json).unwrap_or(serde_json::Value::Null);
    if let Some(bounds) = value.get_mut("bounds") {
        bounds["width"] = serde_json::json!(area.width);
        bounds["length"] = serde_json::json!(area.depth);
        bounds["visibleWidth"] = serde_json::json!(world.width());
        bounds["visibleLength"] = serde_json::json!(world.depth());
        bounds["visibleOffsetX"] = serde_json::json!(world.min_x() - area.min_x);
        bounds["visibleOffsetZ"] = serde_json::json!(world.min_z() - area.min_z);
    }
    if value.is_object() {
        value.to_string()
    } else {
        config_json.to_string()
    }
}

fn same_world_xz(a: &WorldBounds3D, b: &WorldBounds3D) -> bool {
    const EPS: f32 = 1.0e-3;
    (a.min_x() - b.min_x()).abs() < EPS
        && (a.max_x() - b.max_x()).abs() < EPS
        && (a.min_z() - b.min_z()).abs() < EPS
        && (a.max_z() - b.max_z()).abs() < EPS
}

/// Columnas de chunk (inclusivas) que se solapan con `bounds` dentro del área
/// generada. `None` si no hay solape.
fn chunk_columns_for_bounds(
    bounds: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
    chunks_x: i32,
    chunks_z: i32,
) -> Option<ChunkColumns> {
    if cell <= 0.0 || chunks_x <= 0 || chunks_z <= 0 {
        return None;
    }
    let cx_min = ((bounds.min_x() - area.min_x) / cell).floor() as i32;
    let cx_max = (((bounds.max_x() - area.min_x) / cell).ceil() as i32) - 1;
    let cz_min = ((bounds.min_z() - area.min_z) / cell).floor() as i32;
    let cz_max = (((bounds.max_z() - area.min_z) / cell).ceil() as i32) - 1;
    if cx_max < 0 || cx_min >= chunks_x || cz_max < 0 || cz_min >= chunks_z {
        return None;
    }
    Some(ChunkColumns {
        cx_min: cx_min.clamp(0, chunks_x - 1),
        cx_max: cx_max.clamp(0, chunks_x - 1),
        cz_min: cz_min.clamp(0, chunks_z - 1),
        cz_max: cz_max.clamp(0, chunks_z - 1),
    })
}

/// `true` si un borde que cambió entre `old` y `new` (solo caras movidas)
/// corta la celda del chunk. Evita re-meshear los tres lados que no se tocaron.
fn chunk_touches_changed_bounds(
    key: ChunkKey,
    old: &WorldBounds3D,
    new: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
) -> bool {
    let (min_x, max_x, min_z, max_z) = chunk_world_rect(key.0, key.2, area, cell);
    const EPS: f32 = 1.0e-3;
    let cuts = |value: f32| value >= min_x && value <= max_x;
    let cuts_z = |value: f32| value >= min_z && value <= max_z;
    let mut changed = false;
    if (old.min_x() - new.min_x()).abs() > EPS {
        changed |= cuts(old.min_x()) || cuts(new.min_x());
    }
    if (old.max_x() - new.max_x()).abs() > EPS {
        changed |= cuts(old.max_x()) || cuts(new.max_x());
    }
    if (old.min_z() - new.min_z()).abs() > EPS {
        changed |= cuts_z(old.min_z()) || cuts_z(new.min_z());
    }
    if (old.max_z() - new.max_z()).abs() > EPS {
        changed |= cuts_z(old.max_z()) || cuts_z(new.max_z());
    }
    changed
}

/// `true` si un borde movido corta la columna XZ del chunk.
fn column_touches_changed_bounds(
    cx: i32,
    cz: i32,
    old: &WorldBounds3D,
    new: &WorldBounds3D,
    area: &GenerationArea,
    cell: f32,
) -> bool {
    chunk_touches_changed_bounds((cx, 0, cz), old, new, area, cell)
}

fn chunk_world_rect(cx: i32, cz: i32, area: &GenerationArea, cell: f32) -> (f32, f32, f32, f32) {
    (
        area.min_x + cx as f32 * cell,
        area.min_x + (cx + 1) as f32 * cell,
        area.min_z + cz as f32 * cell,
        area.min_z + (cz + 1) as f32 * cell,
    )
}

pub fn dedupe_pending(pending: &mut Vec<PendingChunk>) {
    let mut seen = std::collections::HashSet::with_capacity(pending.len());
    pending.retain(|chunk| seen.insert(chunk.key));
}

// Reexport interno para que init.rs/engine.rs construyan el campo.
pub use types::WorldgenState as StateWorldgenState;

/// Recorta al disco del ecuador lo que el cuadrado de chunks deja fuera.
/// Los chunks interiores no se tocan. Solo el anillo paga el corte.
fn clip_chunk_to_world_bounds(
    vertices: &[crate::engine3d::mesh::Vertex],
    indices: &[u32],
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> (Vec<crate::engine3d::mesh::Vertex>, Vec<u32>) {
    if vertices.is_empty() || indices.len() < 3 || half_x <= 0.0 || half_z <= 0.0 {
        return (vertices.to_vec(), indices.to_vec());
    }
    let world_xz = |position: [f32; 3]| {
        let x = position[0] + offset.x;
        let z = position[2] + offset.z;
        (x, z)
    };
    let inside = |position: [f32; 3]| {
        let (x, z) = world_xz(position);
        (x - center_x).abs() <= half_x && (z - center_z).abs() <= half_z
    };
    let mut any_out = false;
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut min_z = f32::MAX;
    let mut max_z = f32::MIN;
    for vertex in vertices {
        let (x, z) = world_xz(vertex.position);
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
        if !inside(vertex.position) {
            any_out = true;
        }
    }
    if !any_out {
        return (vertices.to_vec(), indices.to_vec());
    }
    if max_x < center_x - half_x
        || min_x > center_x + half_x
        || max_z < center_z - half_z
        || min_z > center_z + half_z
    {
        return (Vec::new(), Vec::new());
    }

    let mut out_vertices = Vec::new();
    let mut out_indices = Vec::new();
    let mut emit = |vertex: crate::engine3d::mesh::Vertex| -> u32 {
        let index = out_vertices.len() as u32;
        out_vertices.push(vertex);
        index
    };
    for tri in indices.as_chunks::<3>().0 {
        let Some(a) = vertices.get(tri[0] as usize).copied() else {
            continue;
        };
        let Some(b) = vertices.get(tri[1] as usize).copied() else {
            continue;
        };
        let Some(c) = vertices.get(tri[2] as usize).copied() else {
            continue;
        };
        let corners = [a, b, c];
        let mask = [inside(a.position), inside(b.position), inside(c.position)];
        let inside_count = mask.iter().filter(|flag| **flag).count();
        if inside_count == 0 {
            continue;
        }
        if inside_count == 3 {
            out_indices.extend([emit(a), emit(b), emit(c)]);
            continue;
        }
        let mut polygon = Vec::with_capacity(4);
        for index in 0..3 {
            let current = corners[index];
            let next = corners[(index + 1) % 3];
            if mask[index] {
                polygon.push(current);
            }
            if mask[index] != mask[(index + 1) % 3] {
                polygon.push(edge_on_world_bounds(
                    current, next, offset, center_x, center_z, half_x, half_z,
                ));
            }
        }
        if polygon.len() < 3 {
            continue;
        }
        let origin = emit(polygon[0]);
        for index in 1..polygon.len() - 1 {
            out_indices.extend([origin, emit(polygon[index]), emit(polygon[index + 1])]);
        }
    }
    (out_vertices, out_indices)
}

fn edge_on_world_bounds(
    a: crate::engine3d::mesh::Vertex,
    b: crate::engine3d::mesh::Vertex,
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> crate::engine3d::mesh::Vertex {
    let t = rect_edge_t(
        a.position, b.position, offset, center_x, center_z, half_x, half_z,
    );
    let mix = |from: f32, to: f32| from + (to - from) * t;
    crate::engine3d::mesh::Vertex {
        position: [
            mix(a.position[0], b.position[0]),
            mix(a.position[1], b.position[1]),
            mix(a.position[2], b.position[2]),
        ],
        normal: [
            mix(a.normal[0], b.normal[0]),
            mix(a.normal[1], b.normal[1]),
            mix(a.normal[2], b.normal[2]),
        ],
        uv: [
            mix_terrain_u(a.uv[0], b.uv[0], t),
            mix(a.uv[1], b.uv[1]).clamp(0.0, 1.0),
        ],
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

/// `t` de salida del rectángulo centrado en `(center_x, center_z)` (mundo).
fn rect_edge_t(
    a: [f32; 3],
    b: [f32; 3],
    offset: Vec3,
    center_x: f32,
    center_z: f32,
    half_x: f32,
    half_z: f32,
) -> f32 {
    let ax = a[0] + offset.x;
    let az = a[2] + offset.z;
    let bx = b[0] + offset.x;
    let bz = b[2] + offset.z;
    let dx = bx - ax;
    let dz = bz - az;
    let mut t = 1.0_f32;
    if dx.abs() > 1e-9 {
        let tx = if dx > 0.0 {
            (center_x + half_x - ax) / dx
        } else {
            (center_x - half_x - ax) / dx
        };
        if tx >= 0.0 && tx < t {
            t = tx;
        }
    }
    if dz.abs() > 1e-9 {
        let tz = if dz > 0.0 {
            (center_z + half_z - az) / dz
        } else {
            (center_z - half_z - az) / dz
        };
        if tz >= 0.0 && tz < t {
            t = tz;
        }
    }
    t.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    //! Conformancia real: carga la DLL construida (`cargo build -p rai-worldgen`)
    //! y ejecuta el ciclo completo a través de la frontera FFI. Si la DLL no
    //! existe, el test se salta (el CI puede generarla antes si lo desea).
    use super::abi::Status;
    use super::loader::WorldgenLibrary;
    use super::{
        WgBoundsLite, WgConfigLite, WgResolutionLite, clip_chunk_to_world_bounds,
        generator_world_radius,
    };
    use crate::engine3d::mesh::Vertex;

    fn vert(x: f32, z: f32) -> Vertex {
        Vertex {
            position: [x, 0.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        }
    }

    #[test]
    fn rect_clip_drops_the_outside_and_keeps_the_interior() {
        let inside = [vert(0.0, 0.0), vert(1.0, 0.0), vert(0.0, 1.0)];
        let (kept, indices) =
            clip_chunk_to_world_bounds(&inside, &[0, 1, 2], glam::Vec3::ZERO, 0.0, 0.0, 10.0, 10.0);
        assert_eq!(kept.len(), 3);
        assert_eq!(indices, vec![0, 1, 2]);

        let outside = [vert(20.0, 20.0), vert(21.0, 20.0), vert(20.0, 21.0)];
        let (cut, cut_idx) = clip_chunk_to_world_bounds(
            &outside,
            &[0, 1, 2],
            glam::Vec3::ZERO,
            0.0,
            0.0,
            10.0,
            10.0,
        );
        assert!(cut.is_empty());
        assert!(cut_idx.is_empty());

        let straddling = [vert(0.0, 0.0), vert(20.0, 0.0), vert(0.0, 20.0)];
        let (ring, ring_idx) = clip_chunk_to_world_bounds(
            &straddling,
            &[0, 1, 2],
            glam::Vec3::ZERO,
            0.0,
            0.0,
            10.0,
            10.0,
        );
        assert!(ring.len() >= 3);
        assert_eq!(ring_idx.len() % 3, 0);
        for vertex in &ring {
            let x = vertex.position[0];
            let z = vertex.position[2];
            assert!(x.abs() <= 10.0 + 0.05, "{x} fuera del rectángulo");
            assert!(z.abs() <= 10.0 + 0.05, "{z} fuera del rectángulo");
        }
    }

    fn config(width: f32, length: f32, voxel: f32) -> WgConfigLite {
        WgConfigLite {
            bounds: WgBoundsLite {
                width,
                length,
                height: 128.0,
            },
            resolution: WgResolutionLite {
                voxel_size: voxel,
                lod_enabled: false,
            },
        }
    }

    #[test]
    fn el_radio_es_el_disco_cubierto_por_la_huella() {
        let square = config(512.0, 512.0, 1.0);
        let (extent_x, extent_z) = super::generated_footprint(&square);
        assert!((extent_x - 512.0).abs() < 1.0e-3);
        assert!((generator_world_radius(extent_x, extent_z) - 256.0).abs() < 1.0e-3);

        // 200 m no caben en un número entero de chunks de 32: la huella crece
        // y el disco usa el lado corto para no dejar el mundo vacío.
        let wide = config(200.0, 100.0, 1.0);
        let (wide_x, wide_z) = super::generated_footprint(&wide);
        assert!((wide_x - 224.0).abs() < 1.0e-3);
        assert!((wide_z - 128.0).abs() < 1.0e-3);
        assert!((generator_world_radius(wide_x, wide_z) - 64.0).abs() < 1.0e-3);
    }

    #[test]
    fn el_terreno_se_apoya_en_el_suelo_desde_la_esquina_minima() {
        let offset = super::scene_offset(-112.0, -64.0);
        assert_eq!(offset.x, -112.0);
        assert_eq!(offset.z, -64.0);
        assert!((offset.y + 8.0).abs() < 1.0e-4);
    }

    fn vertex(position: [f32; 3], uv: [f32; 2]) -> crate::engine3d::mesh::Vertex {
        crate::engine3d::mesh::Vertex {
            position,
            normal: [0.0, 1.0, 0.0],
            uv,
            tangent: [1.0, 0.0, 0.0, 1.0],
        }
    }

    #[test]
    fn splat_tile_xy_covers_a_16_by_16_page() {
        assert_eq!(super::splat_tile_xy(0), (0, 0));
        assert_eq!(super::splat_tile_xy(15), (15, 0));
        assert_eq!(super::splat_tile_xy(16), (0, 1));
        assert_eq!(super::splat_tile_xy(255), (15, 15));
    }

    #[test]
    fn splat_tile_side_follows_the_array_and_the_grid_stays_16() {
        use crate::engine3d::config_3d::worldgen::types::{
            SPLAT_ATLAS_TILES, SPLAT_SOURCE_TILE_PX, splat_tile_px,
        };
        // 1024 = lado nativo del plugin (64 px por tile); 512 (tier Low) = 32.
        assert_eq!(SPLAT_ATLAS_TILES, 16);
        assert_eq!(SPLAT_SOURCE_TILE_PX, 64);
        assert_eq!(splat_tile_px(1024), 64);
        assert_eq!(splat_tile_px(512), 32);
        assert_eq!(splat_tile_px(256), 16);
        // La rejilla cubre la capa exacta en cualquier lado potencia de 2.
        for side in [256u32, 512, 1024] {
            assert_eq!(splat_tile_px(side) * SPLAT_ATLAS_TILES, side);
        }
    }

    /// Mismo cálculo que `forward.frag::terrain_materials`: rectángulo UV del
    /// tile `tile` en una capa de lado `array_side` (sin inset de texel).
    fn splat_tile_uv_rect(tile: u32, array_side: u32) -> ([f32; 2], [f32; 2]) {
        use crate::engine3d::config_3d::worldgen::types::{SPLAT_ATLAS_TILES, splat_tile_px};
        let tile_px = splat_tile_px(array_side) as f32;
        let side = tile_px * SPLAT_ATLAS_TILES as f32;
        let (tx, tz) = super::splat_tile_xy(tile);
        let (x0, y0) = (tx as f32 * tile_px, tz as f32 * tile_px);
        (
            [x0 / side, y0 / side],
            [(x0 + tile_px) / side, (y0 + tile_px) / side],
        )
    }

    #[test]
    fn splat_atlas_geometry_does_not_change_with_the_array_side() {
        for tile in [0u32, 1, 15, 16, 200, 255] {
            let low = splat_tile_uv_rect(tile, 512);
            let high = splat_tile_uv_rect(tile, 1024);
            assert_eq!(low, high, "tile {tile} cambia de UV con el lado del array");
        }
        // El inset sí depende del lado, pero siempre es medio texel del tile
        // vivo: en píxeles de la capa vale 0.5 tanto a 512 como a 1024.
        for side in [512u32, 1024] {
            use crate::engine3d::config_3d::worldgen::types::splat_tile_px;
            let tile_px = splat_tile_px(side) as f32;
            let inset_px = (0.5 / tile_px) * tile_px;
            assert!((inset_px - 0.5).abs() < 1.0e-6);
        }
    }

    #[test]
    fn clamp_chunk_uvs_keeps_splat_inside_the_layer() {
        let mut vertices = [vertex([0.0, 0.0, 0.0], [-0.2, 1.4])];
        super::clamp_chunk_uvs(&mut vertices);
        assert_eq!(vertices[0].uv, [0.0, 1.0]);
    }

    #[test]
    fn clamp_chunk_uvs_keeps_cave_interior_marker() {
        let mut vertices = [vertex([0.0, 0.0, 0.0], [2.3, 0.4])];
        super::clamp_chunk_uvs(&mut vertices);
        assert!((vertices[0].uv[0] - 2.3).abs() < 1.0e-5);
        assert!((vertices[0].uv[1] - 0.4).abs() < 1.0e-5);
    }

    #[test]
    fn clip_to_disk_keeps_interpolated_uvs_in_range() {
        let vertices = [
            vertex([0.0, 0.0, 0.0], [0.0, 0.0]),
            vertex([40.0, 0.0, 0.0], [1.2, 0.0]),
            vertex([0.0, 0.0, 40.0], [0.0, 1.2]),
        ];
        let (mut clipped, _) = super::clip_chunk_to_world_bounds(
            &vertices,
            &[0, 1, 2],
            glam::Vec3::ZERO,
            0.0,
            0.0,
            16.0,
            16.0,
        );
        super::clamp_chunk_uvs(&mut clipped);
        assert!(!clipped.is_empty());
        for vertex in &clipped {
            assert!((0.0..=1.0).contains(&vertex.uv[0]));
            assert!((0.0..=1.0).contains(&vertex.uv[1]));
        }
    }

    #[test]
    fn la_caja_del_chunk_cubre_sus_vertices() {
        let vertices = [
            crate::engine3d::mesh::Vertex {
                position: [0.0, 10.0, 4.0],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
            },
            crate::engine3d::mesh::Vertex {
                position: [32.0, 40.0, 32.0],
                normal: [0.0, 1.0, 0.0],
                uv: [1.0, 1.0],
                tangent: [1.0, 0.0, 0.0, 1.0],
            },
        ];
        let (min, max) = super::chunk_vertex_aabb(&vertices);
        assert_eq!(min, glam::Vec3::new(0.0, 10.0, 4.0));
        assert_eq!(max, glam::Vec3::new(32.0, 40.0, 32.0));
    }

    #[test]
    fn el_area_de_generacion_cubre_el_mundo_con_margen() {
        let bounds =
            crate::engine3d::config_3d::WorldBounds3D::with_faces(80.0, 40.0, 60.0, 20.0, 100.0);
        let area = super::generation_area(&bounds);
        assert!(area.contains(&bounds));
        assert!(area.width > bounds.width());
        assert!(area.depth > bounds.depth());
        let center = bounds.center();
        assert!((area.min_x - (center.x - area.width * 0.5)).abs() < 1.0e-3);
        assert!((area.min_z - (center.z - area.depth * 0.5)).abs() < 1.0e-3);
    }

    #[test]
    fn el_area_respeta_los_limites_del_generador() {
        let tiny = crate::engine3d::config_3d::WorldBounds3D::with_faces(5.0, 5.0, 5.0, 5.0, 48.0);
        let area = super::generation_area(&tiny);
        assert!(area.width >= 30.0 && area.depth >= 30.0);
        assert!(area.contains(&tiny));

        let huge = crate::engine3d::config_3d::WorldBounds3D::with_faces(
            1000.0, 1000.0, 1000.0, 1000.0, 200.0,
        );
        let area = super::generation_area(&huge);
        assert!(area.width <= 2000.0 && area.depth <= 2000.0);
        assert!(area.contains(&huge));
    }

    #[test]
    fn las_columnas_del_mundo_se_alinean_con_el_area() {
        let area = super::GenerationArea {
            min_x: -100.0,
            min_z: -100.0,
            width: 300.0,
            depth: 300.0,
        };
        let bounds = crate::engine3d::config_3d::WorldBounds3D::with_faces(
            100.0, 100.0, 100.0, 100.0, 100.0,
        );
        let columns = super::chunk_columns_for_bounds(&bounds, &area, 32.0, 10, 10).unwrap();
        // [-100, 100] sobre un área que empieza en -100: 200 m / 32 → 7 chunks.
        assert_eq!(columns.cx_min, 0);
        assert_eq!(columns.cx_max, 6);
        assert_eq!(columns.cz_min, 0);
        assert_eq!(columns.cz_max, 6);
        assert!(columns.contains(0, 0));
        assert!(!columns.contains(7, 0));
    }

    #[test]
    fn un_chunk_cortado_por_el_borde_se_reconoce() {
        let area = super::GenerationArea {
            min_x: 0.0,
            min_z: -100.0,
            width: 640.0,
            depth: 640.0,
        };
        // Cara este de 40 → 80: el borde pasa por los chunks 1 y 2.
        let old =
            crate::engine3d::config_3d::WorldBounds3D::with_faces(100.0, 100.0, 40.0, 100.0, 100.0);
        let new =
            crate::engine3d::config_3d::WorldBounds3D::with_faces(100.0, 100.0, 80.0, 100.0, 100.0);
        assert!(super::chunk_touches_changed_bounds(
            (1, 0, 1),
            &old,
            &new,
            &area,
            32.0
        ));
        assert!(super::chunk_touches_changed_bounds(
            (2, 0, 1),
            &old,
            &new,
            &area,
            32.0
        ));
        assert!(!super::chunk_touches_changed_bounds(
            (5, 0, 1),
            &old,
            &new,
            &area,
            32.0
        ));
    }

    #[test]
    fn la_config_del_area_conserva_el_resto_del_json() {
        let config = r#"{"seed":7,"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0}}"#;
        let area = super::GenerationArea {
            min_x: -75.0,
            min_z: -60.0,
            width: 150.0,
            depth: 120.0,
        };
        let world =
            crate::engine3d::config_3d::WorldBounds3D::with_faces(40.0, 40.0, 50.0, 50.0, 96.0);
        let updated = super::config_with_bounds(config, &area, &world);
        let value: serde_json::Value = serde_json::from_str(&updated).unwrap();
        assert_eq!(value["bounds"]["width"], 150.0);
        assert_eq!(value["bounds"]["length"], 120.0);
        assert_eq!(value["bounds"]["visibleWidth"], 100.0);
        assert_eq!(value["bounds"]["visibleLength"], 80.0);
        assert_eq!(value["bounds"]["visibleOffsetX"], 25.0);
        assert_eq!(value["bounds"]["visibleOffsetZ"], 20.0);
        assert_eq!(value["bounds"]["height"], 96.0);
        assert_eq!(value["seed"], 7);
        assert_eq!(value["resolution"]["voxelSize"], 2.0);
    }

    #[test]
    fn el_area_con_margen_encaja_con_la_dll() {
        // El engine entrega a la DLL un área algo mayor que el mundo visible y
        // luego pide solo las columnas que lo solapan. Si el DLL recorta o
        // fuerza el área a otro tamaño, `wg_chunk_status`/`wg_mesh_chunk`
        // devuelven fuera de rango: este test detecta esa desincronización.
        let Some(path) = dll_path() else {
            eprintln!("DLL de rai-worldgen no encontrada: test omitido");
            return;
        };
        let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar");
        let config = r#"{
            "seed": 11,
            "bounds": {
                "width": 384.0,
                "length": 288.0,
                "height": 96.0,
                "visibleWidth": 128.0,
                "visibleLength": 96.0,
                "visibleOffsetX": 128.0,
                "visibleOffsetZ": 96.0
            },
            "resolution": { "voxelSize": 1.0, "lodEnabled": false }
        }"#;
        let world =
            crate::engine3d::config_3d::WorldBounds3D::with_faces(48.0, 48.0, 64.0, 64.0, 96.0);
        let area = super::GenerationArea {
            min_x: -192.0,
            min_z: -144.0,
            width: 384.0,
            depth: 288.0,
        };
        let (chunks_x, chunks_z, max_y) = super::chunk_grid_size(384.0, 288.0, 96.0, 1.0);
        let columns =
            super::chunk_columns_for_bounds(&world, &area, 32.0, chunks_x, chunks_z).unwrap();

        // # Seguridad: contrato ABI; el handle se libera al final.
        unsafe {
            let handle = (library.world_create)(config.as_ptr(), config.len());
            assert!(
                !handle.is_null(),
                "wg_world_create falló: {}",
                library.last_error_text(std::ptr::null())
            );
            let mut meshed = 0;
            'columns: for cz in columns.cz_min..=columns.cz_max {
                for cx in columns.cx_min..=columns.cx_max {
                    for cy in 0..=max_y {
                        let status = (library.chunk_status)(handle, cx, cy, cz);
                        assert_ne!(
                            status, -1,
                            "columna ({cx},{cy},{cz}) fuera del área de la DLL"
                        );
                        if status != 1 {
                            continue;
                        }
                        let mut out = super::abi::WgMeshBuffers::empty();
                        let code = (library.mesh_chunk)(handle, cx, cy, cz, 0, &mut out);
                        assert_eq!(
                            code,
                            Status::Ok as i32,
                            "wg_mesh_chunk({cx},{cy},{cz}) falló: {}",
                            library.last_error_text(handle)
                        );
                        (library.free_mesh_buffers)(&mut out);
                        meshed += 1;
                        if meshed >= 4 {
                            break 'columns;
                        }
                    }
                }
            }
            assert!(meshed > 0, "el área de prueba no produjo geometría");
            (library.world_free)(handle);
        }
    }

    fn dll_path() -> Option<std::path::PathBuf> {
        if let Ok(path) = std::env::var("RAI_WORLDGEN_DLL") {
            let path = std::path::PathBuf::from(path);
            return path.exists().then_some(path);
        }
        let workspace = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let library = if cfg!(windows) {
            "rai_worldgen.dll"
        } else {
            "librai_worldgen.so"
        };
        let candidates = [
            workspace.join("target-ci/debug").join(library),
            workspace.join("target-debug/debug").join(library),
            workspace.join("target-release/release").join(library),
            workspace.join("target/debug").join(library),
            workspace.join("target/release").join(library),
        ];
        candidates.into_iter().find(|path| path.exists())
    }

    const CONFIG: &str = r#"{
        "seed": 7,
        "bounds": { "width": 256.0, "length": 256.0, "height": 96.0 },
        "resolution": { "voxelSize": 2.0, "lodEnabled": false }
    }"#;

    #[test]
    fn dll_conformance_full_cycle() {
        let Some(path) = dll_path() else {
            eprintln!(
                "DLL de rai-worldgen no encontrada: test omitido (genera con `cargo build -p rai-worldgen`)"
            );
            return;
        };
        let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar y cumplir la ABI");

        // # Seguridad: punteros del contrato ABI, ciclo completo con liberación.
        unsafe {
            let handle = (library.world_create)(CONFIG.as_ptr(), CONFIG.len());
            assert!(
                !handle.is_null(),
                "wg_world_create falló: {}",
                library.last_error_text(std::ptr::null())
            );

            // Chunk (0,0,0) debe contener terreno (bounds.height 96, base ~33.6).
            assert_eq!((library.chunk_status)(handle, 0, 0, 0), 1);

            let mut buffers = super::abi::WgMeshBuffers::empty();
            let status = (library.mesh_chunk)(handle, 0, 0, 0, 0, &mut buffers);
            assert_eq!(
                status,
                Status::Ok as i32,
                "wg_mesh_chunk falló: {}",
                library.last_error_text(handle)
            );
            assert!(buffers.vertex_count > 0);
            assert_eq!(buffers.index_count % 3, 0);

            // LOD 2 por la misma frontera FFI: la skirt del perímetro deja
            // pares de vértices con la misma XZ separados un voxel LOD (8 m
            // con voxelSize 2.0), el inferior colgando bajo la superficie.
            let mut buffers_lod2 = super::abi::WgMeshBuffers::empty();
            let status = (library.mesh_chunk)(handle, 0, 0, 0, 2, &mut buffers_lod2);
            assert_eq!(
                status,
                Status::Ok as i32,
                "wg_mesh_chunk lod=2 falló: {}",
                library.last_error_text(handle)
            );
            assert!(buffers_lod2.vertex_count > 0);
            assert_eq!(buffers_lod2.index_count % 3, 0);
            let pos2 =
                std::slice::from_raw_parts(buffers_lod2.positions, buffers_lod2.vertex_count * 3);
            let drops = (0..buffers_lod2.vertex_count).any(|i| {
                let (x, y, z) = (pos2[i * 3], pos2[i * 3 + 1], pos2[i * 3 + 2]);
                (0..buffers_lod2.vertex_count).any(|j| {
                    pos2[j * 3] == x
                        && pos2[j * 3 + 2] == z
                        && (pos2[j * 3 + 1] - y - 8.0).abs() < 1.0e-3
                })
            });
            assert!(drops, "lod=2 sin skirt de perímetro en el buffer FFI");
            (library.free_mesh_buffers)(&buffers_lod2);

            // La posición del primer vértice debe estar dentro de los límites.
            // El apoyo en el suelo (y = 0) lo aplica el engine al colocar el chunk.
            let x = *buffers.positions;
            let y = *buffers.positions.add(1);
            assert!((-1.0..=257.0).contains(&x), "x={x} fuera de los límites");
            assert!((-1.0..=97.0).contains(&y), "y={y} fuera de los límites");

            (library.free_mesh_buffers)(&buffers);
            (library.world_free)(handle);
        }
    }

    #[test]
    fn queue_pop_yields_highest_nearest_chunk_first() {
        let mut pending = vec![
            super::PendingChunk {
                key: (0, 0, 0),
                lod: 0,
            },
            super::PendingChunk {
                key: (4, 1, 0),
                lod: 0,
            },
            super::PendingChunk {
                key: (0, 3, 0),
                lod: 0,
            },
        ];
        super::finalize_pending(
            &mut pending,
            32.0,
            glam::Vec3::ZERO,
            glam::Vec3::ZERO,
            false,
        );
        let first = pending.pop().expect("la cola no está vacía");
        assert_eq!(first.key.1, 3, "la capa más alta sale primero");
        assert_eq!(first.lod, 0);
    }

    #[test]
    fn terrain_lod_por_distancia_xz_con_boundaries_por_celda() {
        // Celda de 32 m (voxel de 1 m): mandan los mínimos en metros.
        assert_eq!(super::terrain_lod_for_distance(0.0, 32.0, true), 0);
        assert_eq!(super::terrain_lod_for_distance(127.9, 32.0, true), 0);
        assert_eq!(super::terrain_lod_for_distance(128.0, 32.0, true), 1);
        assert_eq!(super::terrain_lod_for_distance(255.9, 32.0, true), 1);
        assert_eq!(super::terrain_lod_for_distance(256.0, 32.0, true), 2);
        assert_eq!(super::terrain_lod_for_distance(10_000.0, 32.0, true), 2);

        // Celda de 64 m (voxel de 2 m): mandan las celdas (4 y 8).
        assert_eq!(super::terrain_lod_for_distance(200.0, 64.0, true), 0);
        assert_eq!(super::terrain_lod_for_distance(255.9, 64.0, true), 0);
        assert_eq!(super::terrain_lod_for_distance(256.0, 64.0, true), 1);
        assert_eq!(super::terrain_lod_for_distance(511.9, 64.0, true), 1);
        assert_eq!(super::terrain_lod_for_distance(512.0, 64.0, true), 2);

        // Sin flag, todo LOD 0 (comportamiento previo).
        assert_eq!(super::terrain_lod_for_distance(10_000.0, 32.0, false), 0);
        // Entradas degeneradas: resolución completa, nunca grueso a ciegas.
        assert_eq!(super::terrain_lod_for_distance(f32::NAN, 32.0, true), 0);
        assert_eq!(super::terrain_lod_for_distance(10_000.0, 0.0, true), 0);
    }

    #[test]
    fn finalize_pending_asigna_lod_por_distancia_xz_a_la_camara() {
        // Cámara en el centro del chunk (0, ·, 0); celda de 32 m.
        let camera = glam::Vec3::new(16.0, 0.0, 16.0);
        let key = |c: &Vec<super::PendingChunk>, k: (i32, i32, i32)| {
            c.iter().find(|p| p.key == k).expect("chunk presente").lod
        };
        let mut pending = vec![
            super::PendingChunk {
                key: (0, 0, 0),
                lod: 0,
            },
            // Misma XZ que el de la cámara pero 9 capas arriba: la distancia
            // XZ es 0 y el LOD debe ser 0 aunque la 3D supere el umbral.
            super::PendingChunk {
                key: (0, 9, 0),
                lod: 0,
            },
            // Centro a 128 m en XZ (4 celdas): primer anillo LOD 1.
            super::PendingChunk {
                key: (4, 0, 0),
                lod: 0,
            },
            // Centro a 256 m en XZ (8 celdas): LOD 2.
            super::PendingChunk {
                key: (8, 0, 0),
                lod: 0,
            },
            super::PendingChunk {
                key: (0, 0, 8),
                lod: 0,
            },
        ];
        super::finalize_pending(&mut pending, 32.0, camera, glam::Vec3::ZERO, true);
        assert_eq!(key(&pending, (0, 0, 0)), 0);
        assert_eq!(key(&pending, (0, 9, 0)), 0, "la política es XZ, no 3D");
        assert_eq!(key(&pending, (4, 0, 0)), 1);
        assert_eq!(key(&pending, (8, 0, 0)), 2);
        assert_eq!(key(&pending, (0, 0, 8)), 2);

        // Con el flag apagado, la asignación vuelve al 0 fijo anterior.
        for chunk in &mut pending {
            chunk.lod = 9;
        }
        super::finalize_pending(&mut pending, 32.0, camera, glam::Vec3::ZERO, false);
        assert!(pending.iter().all(|c| c.lod == 0));
    }

    #[test]
    fn la_config_sin_lod_enabled_parsea_como_apagado() {
        let sin_flag: super::WgConfigLite = serde_json::from_str(
            r#"{"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0}}"#,
        )
        .expect("config sin lodEnabled debe parsear");
        assert!(!sin_flag.resolution.lod_enabled);
        let con_flag: super::WgConfigLite = serde_json::from_str(
            r#"{"bounds":{"width":100.0,"length":80.0,"height":96.0},"resolution":{"voxelSize":2.0,"lodEnabled":true}}"#,
        )
        .expect("config con lodEnabled debe parsear");
        assert!(con_flag.resolution.lod_enabled);
    }

    #[test]
    fn dll_rejects_invalid_config() {
        let Some(path) = dll_path() else {
            return;
        };
        let library = WorldgenLibrary::load(&path).expect("la DLL debe cargar");
        let bad = "{ no es json }";
        // # Seguridad: buffer de solo lectura de `bad.len()` bytes.
        let handle = unsafe { (library.world_create)(bad.as_ptr(), bad.len()) };
        assert!(handle.is_null(), "config inválida debe rechazarse");
    }
}
