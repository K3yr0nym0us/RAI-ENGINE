use serde::Deserialize;

use crate::engine3d::config_3d::worldgen::abi::CHUNK_SIZE;
use crate::engine3d::config_3d::worldgen::loader::WorldgenLibrary;
use crate::engine3d::config_3d::worldgen::types::{ScanCursor, WorldgenStatus};
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::bounds::{
    chunk_columns_for_bounds, chunk_grid_size, config_with_bounds, generation_area, scan_y_span,
    scene_offset,
};

/// Hard cap for scatter placements accepted from the plugin. The plugin itself
/// clamps `max_instances` to `MAX_SCATTER_INSTANCES = 200_000`.
pub(super) const MAX_SCATTER_PLACEMENTS: usize = 200_000;

/// Frees the scatter output exactly once when the call scope ends, including
/// error and validation-failure paths.
pub(super) struct ScatterBufferGuard {
    pub(super) free_scatter:
        unsafe extern "C" fn(*const crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements),
    pub(super) out: crate::engine3d::config_3d::worldgen::abi::WgScatterPlacements,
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
pub(super) struct WgConfigLite {
    pub(super) bounds: WgBoundsLite,
    pub(super) resolution: WgResolutionLite,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WgBoundsLite {
    /// El engine sustituye ancho/largo por el área generada; se conservan para
    /// documentar el contrato JSON y para los tests.
    #[allow(dead_code)]
    pub(super) width: f32,
    #[allow(dead_code)]
    pub(super) length: f32,
    pub(super) height: f32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WgResolutionLite {
    pub(super) voxel_size: f32,
    /// `resolution.lodEnabled` del plugin. Sin el campo, `false` (como el
    /// default del plugin): el editor lo envía siempre.
    #[serde(default)]
    pub(super) lod_enabled: bool,
}

/// `water.fill` of the config; on unless turned off.
pub(super) fn fills_water(config_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(config_json)
        .ok()
        .and_then(|config| config.get("water")?.get("fill")?.as_bool())
        .unwrap_or(true)
}

impl crate::engine3d::engine::State {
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
        self.worldgen.biome_columns.clear();
        self.worldgen.surface_columns.clear();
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
        let config_json_for_cover = config_json.clone();
        self.worldgen.config_json = Some(config_json);
        self.worldgen_reset_generation_state();
        let cover = super::ground_cover::cover_density(&config_json_for_cover);
        self.worldgen.ground_cover.set_density(cover);
        self.worldgen.generated = true;
        // Restarts of the same generation keep it.
        self.worldgen.leave_water |= resize_world;

        let voxel = config.resolution.voxel_size.max(0.001);
        let cell = CHUNK_SIZE as f32 * voxel;
        self.worldgen.chunk_cell = cell;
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
            lod_enabled: config.resolution.lod_enabled && self.model_lod_enabled,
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
}
