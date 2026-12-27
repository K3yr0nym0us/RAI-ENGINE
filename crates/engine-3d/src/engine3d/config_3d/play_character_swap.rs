//! Reemplazo del modelo del jugador sin bloquear el hilo del motor.
//!
//! El jugador ya se está dibujando y su cámara, controlador y cápsula cuelgan de
//! él, así que no se puede dejar un frame sin geometría. La estrategia es
//! **mantener el mesh anterior** (y su skinning, pies y física) hasta que el nuevo
//! esté íntegro en GPU y entonces hacer el swap de golpe en un solo frame.
//!
//! Todo el trabajo costoso se reparte:
//! · CPU/disco (leer el `.raiasset`, pivotar piezas) en un hilo de precarga.
//! · Malla estática `::play_character` en la cola GPU existente (presupuesto por frame).
//! · Buffers skinned de cada pieza con el mismo presupuesto por frame.

use std::time::{Duration, Instant};

use rai_engine_core::assets::AssetState;

use crate::engine3d::config_3d::model_animation::PendingModelAnimationUpload;
use crate::engine3d::config_3d::play_character::PlayCharacterAnimation;
use crate::engine3d::config_3d::static_model_cache::{
    MODEL_GPU_PARTS_PER_FRAME, ModelCacheReadiness, ModelPreloadCpuResult, model_cache_readiness,
    play_character_cache_key, play_character_skin_complete,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event, send_load_progress};

/// Tiempo máximo sin completar la subida antes de soltar el trabajo en cola:
/// una cola nunca debe quedarse esperando para siempre.
const PLAY_CHARACTER_SWAP_TIMEOUT: Duration = Duration::from_secs(120);

/// Cadencia del progreso visible mientras la GPU termina.
const PLAY_CHARACTER_SWAP_REPORT_EVERY: Duration = Duration::from_secs(1);

/// Cómo se coloca la malla cuando termina de subirse.
#[derive(Debug, Clone, Copy)]
enum PlayCharacterSwapPlacement {
    /// Reemplazo interactivo y spawn: auto-escala a la altura de cuerpo, apoya
    /// los pies en el suelo y deja solo el giro en Y (comportamiento de siempre).
    BodyHeight,
    /// Restore del proyecto: la malla aterriza en los pies actuales de la entidad
    /// sin tocar la escala ni la rotación que ya aplicó el restore.
    SavedFeet,
}

/// Ojo tras recolocar en los pies guardados al instalar el mesh diferido: la
/// recolocación no mueve los pies (solo cambia extents/pivote sobre el mismo
/// transform), así que el ojo previo a colocar se conserva tal cual. Sin esto,
/// la delta pies-viejos/nuevos que calcula la recolocación con los extents ya
/// instalados arrastra el ojo guardado ~media altura hacia abajo.
fn eye_after_saved_feet_place(
    eye_before_place: glam::Vec3,
    _eye_after_place: glam::Vec3,
) -> glam::Vec3 {
    eye_before_place
}

/// Reemplazo en caliente del modelo del jugador pendiente de GPU.
pub struct PendingPlayCharacterSwap {
    pub id: EntityId,
    pub path: String,
    /// Identidad de cola (`model_id` o ruta normalizada) para descartar el trabajo correcto.
    pub identity: String,
    /// Cómo se coloca la malla al terminar (interactivo vs restore del proyecto).
    placement: PlayCharacterSwapPlacement,
    /// Piezas skinned por subir; `None` cuando el asset no trae skinning.
    skin: Option<PendingModelAnimationUpload>,
    /// Ya se intentó resolver el skinning (`skin == None` = «sin piezas»).
    skin_resolved: bool,
    started: Instant,
    last_report: Instant,
}

/// Resultado de un paso del swap, decidido sin tocar el `State` de nuevo.
enum SwapStep {
    Continue,
    Done,
    /// Ya no aplica (p. ej. la entidad desapareció): no hay nada que reportar.
    Dropped,
    Aborted(String),
}

impl State {
    /// Encola el reemplazo del jugador sin tocar la GPU en este frame.
    ///
    /// Devuelve `false` si el modelo no es un asset importado (`.raiasset`): esos
    /// casos siguen por el camino síncrono de siempre (ruta suelta en disco).
    pub fn queue_play_character_model_swap(&mut self, id: EntityId, path: &str) -> bool {
        self.queue_play_character_swap(id, path, PlayCharacterSwapPlacement::BodyHeight)
    }

    /// Restore del proyecto: misma cola diferida que el reemplazo interactivo, pero
    /// la malla aterriza en los pies actuales sin reescalar ni regirar el cuerpo.
    pub fn queue_play_character_model_restore(&mut self, id: EntityId, path: &str) -> bool {
        self.queue_play_character_swap(id, path, PlayCharacterSwapPlacement::SavedFeet)
    }

    fn queue_play_character_swap(
        &mut self,
        id: EntityId,
        path: &str,
        placement: PlayCharacterSwapPlacement,
    ) -> bool {
        let cache_key = self.model_cache_key(path);
        let Some(state) = self
            .imported_model_registry
            .get(&cache_key)
            .map(|entry| entry.state)
        else {
            return false;
        };
        let label = self.model_display_label(path);
        if state == AssetState::Failed {
            log::error!("[jugador] no se puede cambiar a «{label}»: la importación falló");
            send_event(&EngineEvent::Error {
                message: format!(
                    "No se pudo cambiar el modelo del jugador «{label}»: importación fallida"
                ),
            });
            return true;
        }
        if self
            .pending_play_character_swap
            .as_ref()
            .is_some_and(|pending| pending.id == id && pending.identity == cache_key)
        {
            log::info!("[jugador] el cambio a «{label}» ya estaba en cola");
            return true;
        }
        match placement {
            PlayCharacterSwapPlacement::BodyHeight => log::info!(
                "[jugador] cambio de modelo en cola (se instala cuando el mesh esté en GPU): «{label}»"
            ),
            PlayCharacterSwapPlacement::SavedFeet => log::info!(
                "[restore] mesh del jugador diferido (se instala cuando esté en GPU): «{label}»"
            ),
        }
        send_load_progress(
            &format!("Preparando «{label}» para el jugador…"),
            None,
            None,
        );
        self.pending_play_character_swap = Some(PendingPlayCharacterSwap {
            id,
            path: path.to_string(),
            identity: cache_key,
            placement,
            skin: None,
            skin_resolved: false,
            started: Instant::now(),
            last_report: Instant::now(),
        });
        true
    }

    /// Un paso por frame del swap: como mucho `MODEL_GPU_PARTS_PER_FRAME` subidas.
    pub fn advance_pending_play_character_swap(&mut self) {
        let Some(mut swap) = self.pending_play_character_swap.take() else {
            return;
        };
        match self.step_pending_play_character_swap(&mut swap) {
            SwapStep::Continue => self.pending_play_character_swap = Some(swap),
            SwapStep::Done | SwapStep::Dropped => {}
            SwapStep::Aborted(reason) => {
                log::error!(
                    "[jugador] cambio de modelo descartado «{}»: {reason}",
                    swap.path
                );
                send_event(&EngineEvent::Error {
                    message: format!("No se pudo cambiar el modelo del jugador: {reason}"),
                });
            }
        }
    }

    fn step_pending_play_character_swap(
        &mut self,
        swap: &mut PendingPlayCharacterSwap,
    ) -> SwapStep {
        if self.world.get::<Transform>(swap.id).is_none() {
            log::info!(
                "[jugador] cambio descartado: la entidad {} ya no existe",
                swap.id
            );
            return SwapStep::Dropped;
        }

        let cache_key = self.model_cache_key(&swap.path);
        swap.identity = cache_key.clone();
        let play_key = play_character_cache_key(&cache_key);

        let cached = self.static_model_cache.contains_key(&play_key);
        let inflight = self.play_character_variant_loads.contains(&play_key)
            || self.model_preload_inflight.contains(&cache_key);
        let queued = self
            .model_preload_gpu_queue
            .iter()
            .any(|pending| pending.path == play_key || pending.path == cache_key);

        match model_cache_readiness(cached, inflight, queued) {
            ModelCacheReadiness::Ready => {}
            ModelCacheReadiness::Enqueue => {
                if swap.started.elapsed() > PLAY_CHARACTER_SWAP_TIMEOUT {
                    return SwapStep::Aborted(format!(
                        "tiempo agotado esperando la malla del jugador ({play_key})"
                    ));
                }
                self.report_swap_progress(swap, &play_key);
                return SwapStep::Continue;
            }
            // Nadie la va a completar: o la lanzamos nosotros o se descarta con error.
            ModelCacheReadiness::Unavailable => {
                if !self.start_play_character_variant_load(&cache_key, &play_key) {
                    return SwapStep::Aborted(format!(
                        "el asset «{}» no está importado (.raiasset)",
                        self.model_display_label(&swap.path)
                    ));
                }
                self.report_swap_progress(swap, &play_key);
                return SwapStep::Continue;
            }
        }

        if !swap.skin_resolved {
            // Sin parseo de disco: el asset del jugador ya lo dejó registrado su
            // hilo de precarga. Si no hay asset con piezas, se instala solo la malla.
            swap.skin = self.prepare_model_animation_upload(swap.id, &swap.path, None, false);
            swap.skin_resolved = true;
        }
        if let Some(upload) = swap.skin.as_mut() {
            self.upload_model_animation_parts(swap.id, upload, MODEL_GPU_PARTS_PER_FRAME);
            if !play_character_skin_complete(upload.asset.parts.len(), upload.uploaded) {
                self.report_swap_progress(swap, &play_key);
                return SwapStep::Continue;
            }
        }

        self.finish_play_character_model_swap(swap);
        SwapStep::Done
    }

    /// Swap atómico: la misma entidad, el mismo transform y la misma física; solo
    /// cambian las mallas. Un único frame pasa del modelo anterior al nuevo.
    fn finish_play_character_model_swap(&mut self, swap: &mut PendingPlayCharacterSwap) {
        let id = swap.id;
        let path = swap.path.clone();
        let placement = swap.placement;
        let play_key = play_character_cache_key(&self.model_cache_key(&path));
        let library_path = self.model_library_path_for(&path);
        let local_bounds = self
            .static_model_cache
            .get(&play_key)
            .and_then(|parts| parts.first())
            .map(|part| part.local_bounds);
        let animation = match swap.skin.take() {
            Some(upload) => PlayCharacterAnimation::Preloaded(upload),
            None => PlayCharacterAnimation::None,
        };

        // El restore del manifiesto aplica las animaciones 2D antes de que llegue la
        // malla: instalar aquí no puede volver a resetearlas.
        // Los pies del manifiesto hay que capturarlos ANTES de instalar: la
        // instalación sustituye `play_character_mesh_extents`, y
        // `play_character_feet_position` depende de los extents vigentes. En el
        // restore en frío la entidad se colocó con los extents placeholder
        // (sin mesh aún); capturar los pies tras el cambio de extents sumaría
        // el offset nuevo sobre la posición ya colocada con el viejo y el
        // personaje aterrizaría flotando (~media altura del cuerpo).
        let saved_feet = matches!(placement, PlayCharacterSwapPlacement::SavedFeet)
            .then(|| self.play_character_feet_position());

        let installed = match placement {
            PlayCharacterSwapPlacement::BodyHeight => {
                self.install_play_character_visual(id, &path, animation)
            }
            PlayCharacterSwapPlacement::SavedFeet => {
                self.install_play_character_visual_keeping_animations(id, &path, animation)
            }
        };
        if let Err(error) = installed {
            log::error!("[jugador] no se pudo instalar «{library_path}»: {error}");
            send_event(&EngineEvent::Error {
                message: format!("No se pudo instalar el modelo del jugador: {error}"),
            });
            return;
        }

        match placement {
            PlayCharacterSwapPlacement::BodyHeight => {
                if self.should_apply_play_character_mesh_collision(id, &path) {
                    if let Some(bounds) = local_bounds {
                        self.apply_play_character_model_placement_after_load(id, &path, bounds);
                    } else {
                        self.sync_play_character_scale_to_body_height(id, &path);
                    }
                    self.sync_play_character_body_rotation_after_mesh_assign();
                    self.finish_play_character_model_replace(id, &path);
                }
            }
            PlayCharacterSwapPlacement::SavedFeet => {
                // El restore ya aplicó escala y rotación del manifiesto: aquí solo
                // se apoya la malla en los pies actuales (los del manifiesto, o los
                // que fijó el terreno al generar) sin reescalar ni girar. La cápsula
                // y la cámara salen del AABB nuevo: no quedan desincronizadas.
                let feet = saved_feet.unwrap_or_else(|| self.play_character_feet_position());
                // Mismos bounds que la instalación deja en los extents
                // (visual skinned si existe), no solo la primera pieza.
                let bounds = self
                    .play_character_visual_local_bounds(&path)
                    .or(local_bounds);
                let eye_before_place = self.play_camera_eye_position;
                if let Some(bounds) = bounds {
                    self.place_play_character_at_world_feet_with_bounds(id, bounds, feet, false);
                } else {
                    self.place_play_character_at_world_feet(id, &path, feet, false);
                }
                // La recolocación es de pivote, no un desplazamiento: el ojo
                // guardado (y su offset de seguimiento) se conserva intacto.
                self.play_camera_eye_position =
                    eye_after_saved_feet_place(eye_before_place, self.play_camera_eye_position);
                self.capture_play_camera_follow_offset();
                self.emit_play_character_view_changed(true);
            }
        }
        self.emit_entity_model_replaced_for_play_character(id, &library_path);

        let label = self.model_display_label(&path);
        log::info!("[jugador] modelo instalado sin bloquear el motor: «{label}»");
        send_load_progress(
            &format!("Modelo del jugador instalado: «{label}»"),
            None,
            None,
        );
    }

    /// Deja el progreso visible en la consola del editor mientras dura la subida.
    fn report_swap_progress(&mut self, swap: &mut PendingPlayCharacterSwap, play_key: &str) {
        if swap.last_report.elapsed() < PLAY_CHARACTER_SWAP_REPORT_EVERY {
            return;
        }
        swap.last_report = Instant::now();
        let label = self.model_display_label(&swap.path);
        let message = match swap.skin.as_ref() {
            Some(upload) if upload.uploaded > 0 => format!(
                "Subiendo «{label}» al jugador: {}/{} piezas (la ventana sigue respondiendo)",
                upload.uploaded,
                upload.asset.parts.len()
            ),
            _ => format!("Preparando «{label}» para el jugador (subida en segundo plano)…"),
        };
        log::info!("[jugador] {message} ({play_key})");
        send_load_progress(&message, None, None);
    }

    /// Lee el `.raiasset` y deja la variante `::play_character` en la cola GPU con
    /// presupuesto por frame. `false` si no hay nada que pueda completarla.
    fn start_play_character_variant_load(&mut self, cache_key: &str, play_key: &str) -> bool {
        if self.play_character_variant_loads.contains(play_key) {
            return true;
        }
        let Some(entry) = self.imported_model_registry.get(cache_key) else {
            return false;
        };
        if !entry.state.is_usable() {
            return false;
        }
        // El asset del tier vivo, no el que quedara en la entrada: al reemplazar
        // el modelo con el tier ya alto sus texturas no pueden empaquetarse con
        // la resolución del asset viejo.
        let raiasset_path = entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension());
        if !raiasset_path.is_file() {
            log::error!(
                "[jugador] .raiasset ausente para «{cache_key}»: {}",
                raiasset_path.display()
            );
            self.imported_model_registry
                .set_state(cache_key, rai_engine_core::assets::AssetState::Failed);
            return false;
        }

        self.play_character_variant_loads
            .insert(play_key.to_string());
        let tx = self.model_preload_tx.clone();
        let path_thread = play_key.to_string();
        let cache_key_thread = cache_key.to_string();
        let spawned = std::thread::Builder::new()
            .name(format!("play-variant-{cache_key_thread}"))
            .spawn(move || {
                // Leer el asset (y pivotar la variante jugador) no puede ocurrir en
                // el hilo del motor: es justo lo que congelaba la ventana.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let loaded = crate::engine3d::assets::load::load_raiasset_cpu(&raiasset_path)
                        .map_err(|error| {
                        format!("no se pudo leer el .raiasset del jugador: {error}")
                    })?;
                    let mut parts = loaded.play_parts.unwrap_or(loaded.editor_parts);
                    if parts.is_empty() {
                        return Err(format!("sin mallas en el asset: {cache_key_thread}"));
                    }
                    for part in parts.iter_mut() {
                        State::pivot_static_mesh_for_editor(part);
                    }
                    Ok(ModelPreloadCpuResult {
                        path: path_thread.clone(),
                        parts: Vec::new(),
                        anim_asset: loaded.anim_asset,
                        warm_play_character: true,
                        play_character_parts: Some(parts),
                        play_only: true,
                    })
                }));
                let result = match result {
                    Ok(Ok(result)) => Ok(result),
                    Ok(Err(message)) => Err(message),
                    Err(_) => Err("pánico preparando la variante jugador".to_string()),
                };
                let _ = tx.send(result.map_err(|message| (path_thread.clone(), message)));
            });
        if let Err(error) = spawned {
            self.play_character_variant_loads.remove(play_key);
            log::error!("[jugador] no se pudo lanzar la precarga de la variante: {error}");
            return false;
        }
        true
    }

    /// Descarta el swap pendiente de un modelo que falló o se descargó.
    pub fn drop_pending_play_character_swap_for_path(&mut self, path: &str) {
        let key = self.model_queue_identity(path);
        let matches = self
            .pending_play_character_swap
            .as_ref()
            .is_some_and(|pending| {
                pending.identity == key || self.model_queue_identity(&pending.path) == key
            });
        if matches && let Some(pending) = self.pending_play_character_swap.take() {
            log::warn!(
                "[jugador] cambio de modelo descartado: «{}» no se pudo cargar",
                pending.path
            );
            send_event(&EngineEvent::Error {
                message: format!(
                    "No se pudo cargar el modelo del jugador: «{}»",
                    self.model_display_label(&pending.path)
                ),
            });
        }
    }

    /// Descarta el swap pendiente (jugador recreado desde el manifest, escena nueva…).
    pub fn drop_pending_play_character_swap(&mut self, reason: &str) {
        if let Some(pending) = self.pending_play_character_swap.take() {
            log::info!(
                "[jugador] cambio pendiente de «{}» descartado: {reason}",
                pending.path
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::eye_after_saved_feet_place;

    #[test]
    fn saved_eye_survives_the_deferred_saved_feet_install() {
        // Ojo guardado: pies en (2, 0, -3) + altura de ojo 1.6. Al recolocar con
        // los extents ya instalados, la delta interna de pivote arrastraría el
        // ojo −0.85 m (media altura placeholder); el ojo previo se conserva.
        let eye_before = glam::Vec3::new(2.0, 1.6, -3.0);
        let eye_after_phantom_place = eye_before + glam::Vec3::new(0.0, -0.85, 0.0);
        assert_eq!(
            eye_after_saved_feet_place(eye_before, eye_after_phantom_place),
            eye_before
        );
    }
}
