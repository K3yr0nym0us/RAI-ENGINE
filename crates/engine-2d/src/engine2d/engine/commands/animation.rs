use std::sync::Arc;
use std::time::Instant;

use rodio::Source as RodioSource;

use crate::engine2d::ecs::Transform;
use crate::engine2d::ipc::{
    AnimationFrameData, EngineCommand, EngineCommandCommon, EngineEvent, send_event,
};

use super::super::State;
use super::super::audio::DecodedAudio;
use super::super::types::{ActiveAnimation, AnimationState};

impl State {
    pub(super) fn handle_animation_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::SetAnimation {
                id,
                animation_id,
                name,
                frames,
                fps,
                loop_,
                flip_horizontal,
                audio_id,
                logical_w,
                logical_h,
                scripts,
                is_cancelable,
                ..
            }) => {
                let fallback_logical_w = logical_w.unwrap_or(64).max(1);
                let fallback_logical_h = logical_h.unwrap_or(64).max(1);

                let measure_bounds = |anim_frames: &Vec<AnimationFrameData>,
                                      fallback_w: u32,
                                      fallback_h: u32|
                 -> (u32, u32) {
                    let mut max_w = fallback_w.max(1);
                    let mut max_h = fallback_h.max(1);
                    for frame in anim_frames {
                        max_w = max_w.max(frame.src_w.unwrap_or(fallback_w).max(1));
                        max_h = max_h.max(frame.src_h.unwrap_or(fallback_h).max(1));
                    }
                    (max_w, max_h)
                };

                let mut frames = frames;
                let (measured_w, measured_h) =
                    measure_bounds(&frames, fallback_logical_w, fallback_logical_h);

                // Espacio de dibujo: solo lo que envía el editor o el máximo de frames de esta animación.
                let resolved_logical_w = logical_w.unwrap_or(measured_w).max(1);
                let resolved_logical_h = logical_h.unwrap_or(measured_h).max(1);

                for frame in &mut frames {
                    if frame.pivot_x.is_none() || frame.pivot_y.is_none() {
                        frame.pivot_x = Some(resolved_logical_w as f32 * 0.5);
                        frame.pivot_y = Some(resolved_logical_h as f32);
                    }
                }

                // Pre-decodificar audio a muestras PCM durante SetAnimation.
                // En PlayAnimation solo se clona un Vec<f32> — cero I/O, cero decode.
                let audio_decoded: Option<Arc<DecodedAudio>> =
                    audio_id.as_deref().and_then(|audio| {
                        let Some((p, _)) = self.sound_store.get(audio) else {
                            log::warn!("[SetAnimation] sonido inexistente: {audio}");
                            return None;
                        };
                        let bytes = match std::fs::read(p) {
                            Ok(b) => b,
                            Err(e) => {
                                log::warn!("[SetAnimation] error leyendo audio {}: {}", p, e);
                                return None;
                            }
                        };
                        let cursor = std::io::Cursor::new(bytes);
                        let decoder = match rodio::Decoder::new(cursor) {
                            Ok(d) => d,
                            Err(e) => {
                                log::warn!("[SetAnimation] error decodificando audio {}: {}", p, e);
                                return None;
                            }
                        };
                        let channels = decoder.channels().get();
                        let sample_rate = decoder.sample_rate().get();
                        let samples: Vec<f32> = decoder.collect();

                        Some(Arc::new(DecodedAudio {
                            samples,
                            channels,
                            sample_rate,
                        }))
                    });

                // Pre-cargar todos los frames de la animación en la caché GPU para que el
                // primer PlayAnimation no tenga latencia de decode+upload.
                for frame in &frames {
                    self.preload_anim_frame_with_rect(
                        &frame.path,
                        frame
                            .src_x
                            .zip(frame.src_y)
                            .zip(frame.src_w.zip(frame.src_h))
                            .map(|((x, y), (w, h))| (x, y, w, h)),
                    );
                }

                // Guardar animación en el almacén por entidad+nombre.
                self.animations.entry(id).or_default().insert(
                    animation_id.clone(),
                    AnimationState {
                        name: name.clone(),
                        frames,
                        fps,
                        loop_,
                        flip_horizontal,
                        audio_id,
                        audio_decoded,
                        logical_w: resolved_logical_w,
                        logical_h: resolved_logical_h,
                        scripts,
                        is_cancelable,
                    },
                );
                send_event(&EngineEvent::AnimationLogicalResolved {
                    id,
                    animation_id: animation_id.clone(),
                    name: name.clone(),
                    logical_w: resolved_logical_w,
                    logical_h: resolved_logical_h,
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveAnimation { id, animation_id }) => {
                log::info!(
                    "[IPC] RemoveAnimation: entity_id={}, animation_id='{}'",
                    id,
                    animation_id
                );

                // Detener la animación si está activa
                if let Some(active) = self.active_animations.get(&id)
                    && active.animation_id == animation_id
                {
                    self.active_animations.remove(&id);
                    self.restore_animation_frame(id);
                    self.script_engine.detach_animation_scripts(id);
                    send_event(&EngineEvent::AnimationFinished { entity_id: id });
                }

                // Eliminar del almacén de animaciones
                if let Some(entity_anims) = self.animations.get_mut(&id) {
                    entity_anims.remove(&animation_id);

                    // Si no quedan animaciones, limpiar la entrada
                    if entity_anims.is_empty() {
                        self.animations.remove(&id);
                        self.default_animation_by_entity.remove(&id);
                    }
                }

                if self.default_animation_by_entity.get(&id) == Some(&animation_id) {
                    self.default_animation_by_entity.remove(&id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetDefaultAnimation {
                id,
                animation_id,
            }) => {
                if animation_id.is_empty() {
                    self.default_animation_by_entity.remove(&id);

                    return None;
                }
                let exists = self
                    .animations
                    .get(&id)
                    .map(|m| m.contains_key(&animation_id))
                    .unwrap_or(false);
                if exists {
                    self.default_animation_by_entity
                        .insert(id, animation_id.clone());
                } else {
                    log::warn!(
                        "[animation] set_default_animation ignorado: '{}' no existe en entidad {}",
                        animation_id,
                        id
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::PlayAnimation {
                id, animation_id, ..
            }) => {
                // Si hay una animación activa con is_cancelable=false que aún no terminó,
                // bloquear la nueva hasta que termine naturalmente.
                if let Some(active) = self.active_animations.get(&id)
                    && !active.finished
                {
                    let current_name = active.animation_id.clone();
                    let is_cancelable = self
                        .animations
                        .get(&id)
                        .and_then(|m| m.get(&current_name))
                        .map(|a| a.is_cancelable)
                        .unwrap_or(true); // default: cancelable
                    if !is_cancelable {
                        return None;
                    }
                }

                let anim_opt = self
                    .animations
                    .get(&id)
                    .and_then(|m| m.get(&animation_id))
                    .cloned();

                match anim_opt {
                    None => log::warn!(
                        "[IPC] Animación '{}' no encontrada para entidad {}",
                        animation_id,
                        id
                    ),
                    Some(anim) => {
                        // Detener animación previa (el Play de audio incluye clear interno)
                        self.active_animations.remove(&id);

                        // Re-baseline: posición actual + escala base antes del nuevo pivot.
                        if let Some(t) = self.world.get::<Transform>(id).cloned() {
                            self.anim_saved_transforms
                                .entry(id)
                                .and_modify(|saved| {
                                    saved.0 = t.position;
                                })
                                .or_insert((t.position, t.scale));
                        }
                        self.prepare_character_animation_visual(id);

                        // Capturar el tiempo ANTES del I/O de archivos para que
                        // last_frame_time refleje el inicio real del frame 0, no el
                        // tiempo después de cargar texturas/audio (puede ser 50-200ms más tarde).
                        let frame_start = Instant::now();
                        let effective_flip = self.resolve_animation_flip(id, &anim);

                        // Mostrar frame 0 (cache miss solo en el primer play)
                        if let Some(first_frame) = anim.frames.first() {
                            let (pivot_x, pivot_y) =
                                first_frame.resolved_pivot(anim.logical_w, anim.logical_h);
                            self.play_animation_frame(
                                id,
                                &first_frame.path,
                                pivot_x,
                                pivot_y,
                                anim.logical_w,
                                anim.logical_h,
                                first_frame
                                    .src_x
                                    .zip(first_frame.src_y)
                                    .zip(first_frame.src_w.zip(first_frame.src_h))
                                    .map(|((x, y), (w, h))| (x, y, w, h)),
                                effective_flip,
                            );
                        }

                        // Iniciar audio desde PCM pre-decodificado (cero I/O, cero decode)
                        if let Some(ref audio_decoded) = anim.audio_decoded {
                            self.play_audio_internal(Arc::clone(audio_decoded), anim.loop_);
                        }

                        // Reemplazar los scripts de animación anteriores por los de la nueva.
                        // Los scripts de entidad (LoadScript) se preservan intactos.
                        self.script_engine.detach_animation_scripts(id);
                        for script in &anim.scripts {
                            let anim_path = format!("$anim$::{}", script.id);
                            if let Err(e) =
                                self.script_engine
                                    .attach_script(id, &anim_path, &script.source)
                            {
                                log::error!(
                                    "[scripting] Error cargando script de animación '{}': {}",
                                    anim_path,
                                    e
                                );
                            }
                        }

                        self.active_animations.insert(
                            id,
                            ActiveAnimation {
                                animation_id: animation_id.clone(),
                                current_frame: 0,
                                last_frame_time: frame_start,
                                fps: anim.fps,
                                finished: false,
                            },
                        );
                        self.emit_entity_animation_play_state(id);
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::StopAnimation { id }) => {
                self.anim_flip_overrides.remove(&id);
                let Some(stopped_animation_name) =
                    self.active_animations.remove(&id).map(|a| a.animation_id)
                else {
                    // Ya estaba detenida: no repetir fallback, audio stop, detach ni logs.
                    return None;
                };
                if self.preview_playing {
                    if let Some(name) = self.default_animation_by_entity.get(&id).cloned() {
                        self.show_first_frame_of_animation(id, &name);
                    } else {
                        self.restore_animation_frame(id);
                    }
                } else {
                    // En modo edición no hay fallback automático a la predeterminada.
                    self.show_first_frame_of_animation(id, &stopped_animation_name);
                }
                self.stop_audio_internal();
                // Descargar scripts de la animación que estaba activa.
                self.script_engine.detach_animation_scripts(id);
                self.emit_entity_animation_play_state(id);
                send_event(&EngineEvent::AnimationFinished { entity_id: id });
            }
            EngineCommand::Common(EngineCommandCommon::QueryEntityAnimationPlayState {
                entity_id,
            }) => {
                self.emit_entity_animation_play_state(entity_id);
            }
            other => return Some(other),
        }
        None
    }
}
