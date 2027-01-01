use super::*;

impl State {
    pub fn cmd_animation(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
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
                root_motion,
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

                let (measured_w, measured_h) =
                    measure_bounds(&frames, fallback_logical_w, fallback_logical_h);
                let mut resolved_logical_w = measured_w.max(1);
                let mut resolved_logical_h = measured_h.max(1);

                if let Some(reference_anim) = self
                    .animations
                    .get(&id)
                    .and_then(|by_name| by_name.values().next())
                {
                    let (ref_bounds_w, ref_bounds_h) = measure_bounds(
                        &reference_anim.frames,
                        reference_anim.logical_w.max(1),
                        reference_anim.logical_h.max(1),
                    );

                    let ratio_w = (ref_bounds_w as f32) / (reference_anim.logical_w.max(1) as f32);
                    let ratio_h = (ref_bounds_h as f32) / (reference_anim.logical_h.max(1) as f32);

                    resolved_logical_w =
                        ((measured_w as f32) / ratio_w.max(0.0001)).round().max(1.0) as u32;
                    resolved_logical_h =
                        ((measured_h as f32) / ratio_h.max(0.0001)).round().max(1.0) as u32;
                }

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
                self.default_animation_by_entity
                    .entry(id)
                    .or_insert(animation_id.clone());
                self.root_motion_by_clip
                    .entry(id)
                    .or_default()
                    .insert(animation_id.clone(), root_motion);
                send_event(&EngineEvent::AnimationLogicalResolved {
                    id,
                    animation_id: animation_id.clone(),
                    name: name.clone(),
                    logical_w: resolved_logical_w,
                    logical_h: resolved_logical_h,
                });
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::SetAnimationRootMotion {
                    id,
                    animation_id,
                    enabled,
                },
            )) => {
                self.root_motion_by_clip
                    .entry(id)
                    .or_default()
                    .insert(animation_id, enabled);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::SetRetargetSource {
                    target_id,
                    source_model_id,
                    clip_id,
                    clip_root_motion,
                },
            )) => {
                // Per-clip transfer: only the sent clip is retargeted.
                match self.set_entity_retarget_source(target_id, &source_model_id, &clip_id, true) {
                    Ok(key) => {
                        // El flag de root motion del clip enviado viaja con
                        // el comando: siembra el mapa del destino para que
                        // el clip solo-en-origen nazca con el mismo flag.
                        if !clip_id.is_empty()
                            && let Some(enabled) = clip_root_motion
                        {
                            self.root_motion_by_clip
                                .entry(target_id)
                                .or_default()
                                .insert(clip_id.clone(), enabled);
                        }
                        send_event(&EngineEvent::AnimationRetargetResult {
                            target_id,
                            source_model_id: key,
                            clip_id,
                            success: true,
                            reason: None,
                        });
                        self.resend_model_clips_ready(target_id);
                    }
                    Err(reason) => {
                        send_event(&EngineEvent::AnimationRetargetResult {
                            target_id,
                            source_model_id,
                            clip_id,
                            success: false,
                            reason: Some(reason),
                        });
                    }
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::RemoveRetargetSource {
                    target_id,
                    source_model_id,
                    clip_id,
                },
            )) => {
                let normalized_clip = clip_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string);
                match self.remove_entity_retarget_source(target_id, normalized_clip.as_deref()) {
                    Ok(removed_source) => {
                        send_event(&EngineEvent::AnimationRetargetResult {
                            target_id,
                            source_model_id: removed_source.or(source_model_id).unwrap_or_default(),
                            clip_id: normalized_clip.unwrap_or_default(),
                            success: true,
                            reason: None,
                        });
                    }
                    Err(reason) => {
                        send_event(&EngineEvent::AnimationRetargetResult {
                            target_id,
                            source_model_id: source_model_id.unwrap_or_default(),
                            clip_id: normalized_clip.unwrap_or_default(),
                            success: false,
                            reason: Some(reason),
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveAnimation { id, animation_id }) => {
                log::info!(
                    "[IPC] RemoveAnimation: entity_id={}, animation_id='{}'",
                    id,
                    animation_id
                );

                if let Some(active) = self.active_animations.get(&id)
                    && active.animation_id == animation_id
                {
                    self.active_animations.remove(&id);
                    self.restore_animation_frame(id);
                    self.script_engine.detach_animation_scripts(id);
                    send_event(&EngineEvent::AnimationFinished { entity_id: id });
                }

                if let Some(by_name) = self.root_motion_by_clip.get_mut(&id) {
                    by_name.remove(&animation_id);
                    if by_name.is_empty() {
                        self.root_motion_by_clip.remove(&id);
                    }
                }

                if let Some(entity_anims) = self.animations.get_mut(&id) {
                    entity_anims.remove(&animation_id);

                    if entity_anims.is_empty() {
                        self.animations.remove(&id);
                        self.default_animation_by_entity.remove(&id);
                    }
                }

                if let Some(default) = self.default_animation_by_entity.get(&id)
                    && default == &animation_id
                {
                    let new_default = self
                        .animations
                        .get(&id)
                        .and_then(|m| m.keys().next().cloned());
                    match new_default {
                        Some(new_name) => {
                            self.default_animation_by_entity
                                .insert(id, new_name.clone());
                        }
                        None => {
                            self.default_animation_by_entity.remove(&id);
                        }
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetDefaultAnimation {
                id,
                animation_id,
            }) => {
                if self.model_animation_bindings.contains_key(&id) {
                    self.set_default_model_clip(id, &animation_id);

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
                id,
                animation_id,
                loop_,
            }) => {
                if self.model_animation_bindings.contains_key(&id) {
                    self.play_model_clip(id, &animation_id, loop_);
                    return None;
                }

                if let Some(active) = self.active_animations.get(&id)
                    && !active.finished
                {
                    let current_name = active.animation_id.clone();
                    let is_cancelable = self
                        .animations
                        .get(&id)
                        .and_then(|m| m.get(&current_name))
                        .map(|a| a.is_cancelable)
                        .unwrap_or(true);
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
                        self.active_animations.remove(&id);

                        if let Some(t) = self.world.get::<Transform>(id).cloned() {
                            self.anim_saved_transforms
                                .entry(id)
                                .and_modify(|saved| {
                                    saved.0 = t.position;
                                })
                                .or_insert((t.position, t.scale));
                        }

                        let frame_start = Instant::now();
                        let effective_flip = self.resolve_animation_flip(id, &anim);

                        if let Some(first_frame) = anim.frames.first() {
                            let (px, py) =
                                first_frame.resolved_pivot(anim.logical_w, anim.logical_h);
                            self.play_animation_frame(
                                id,
                                &first_frame.path,
                                px,
                                py,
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

                        if let Some(ref audio_decoded) = anim.audio_decoded {
                            let audio = Arc::clone(audio_decoded);
                            match self.world.get::<Transform>(id) {
                                Some(transform) => self.play_audio_at_internal(
                                    audio,
                                    anim.loop_,
                                    transform.position,
                                ),
                                None => self.play_audio_internal(audio, anim.loop_),
                            }
                        }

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
                log::info!("[IPC] StopAnimation: entity_id={}", id);
                if self.model_animation_bindings.contains_key(&id) {
                    self.stop_model_clip(id);
                    return None;
                }
                let stopped_animation_id =
                    self.active_animations.remove(&id).map(|a| a.animation_id);
                if self.preview_playing {
                    let fallback_name =
                        self.default_animation_by_entity
                            .get(&id)
                            .cloned()
                            .or_else(|| {
                                self.animations
                                    .get(&id)
                                    .and_then(|m| m.keys().next().cloned())
                            });
                    if let Some(name) = fallback_name {
                        self.show_first_frame_of_animation(id, &name);
                    } else {
                        self.restore_animation_frame(id);
                    }
                } else if let Some(name) = stopped_animation_id {
                    self.show_first_frame_of_animation(id, &name);
                } else {
                    self.restore_animation_frame(id);
                }
                self.stop_audio_internal();
                self.script_engine.detach_animation_scripts(id);
                self.emit_entity_animation_play_state(id);
                send_event(&EngineEvent::AnimationFinished { entity_id: id });
                log::info!("[animation] Stopped for entity {}", id);
            }
            EngineCommand::Common(EngineCommandCommon::QueryEntityAnimationPlayState {
                entity_id,
            }) => {
                self.emit_entity_animation_play_state(entity_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::SetPieceAnimation { clip, track_undo },
            )) => {
                self.set_piece_animation_clip(clip, track_undo.unwrap_or(true));
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::RemovePieceAnimation { id, track_undo },
            )) => {
                self.remove_piece_animation_clip(&id, track_undo.unwrap_or(true));
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::PlayPieceAnimation {
                    clip_id,
                    entity_id,
                    reverse,
                    preview,
                },
            )) => {
                self.play_piece_animation_clip(&clip_id, reverse, preview, entity_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::StopPieceAnimation { clip_id, preview },
            )) => {
                self.stop_piece_playbacks(clip_id.as_deref(), preview);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::ScrubPieceAnimation { clip_id, time },
            )) => {
                self.scrub_piece_animation_clip(&clip_id, time);
            }
            other => return Some(other),
        }
        None
    }
}

