use super::*;

impl State {
    pub fn play_model_clip(&mut self, id: EntityId, name: &str, loop_: bool) {
        self.play_model_clip_with_options(id, name, loop_, true, 0.0);
    }

    /// Plays `name`; with `restart = false` a still-playing clip with that
    /// name is a no-op (idempotent scripted `play_animation`), and with
    /// `blend_s > 0` a crossfade from the previous different clip is started
    /// (slerp rotation + lerp translation/scale; root motion blocked while
    /// blending).
    pub fn play_model_clip_with_options(
        &mut self,
        id: EntityId,
        name: &str,
        loop_: bool,
        restart: bool,
        blend_s: f32,
    ) {
        if !restart && model_clip_play_is_noop(self.active_model_clips.get(&id), name) {
            return;
        }
        // La fuente de retarget puede haber cargado después del binding (o
        // haberse recargado): se refresca la caché antes de validar. Si
        // sigue sin resolver y hay clave persistida, un intento con disco
        // calienta el `.raiasset` importado (acción puntual del usuario).
        if self
            .model_animation_bindings
            .get(&id)
            .is_some_and(ModelAnimationBinding::has_retarget)
        {
            self.resolve_binding_retarget_source(id);
            let mut source_keys: Vec<String> = self
                .model_animation_bindings
                .get(&id)
                .map(|binding| {
                    binding
                        .retarget_source_model_ids()
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            source_keys.sort();
            source_keys.dedup();
            let mut warmed = false;
            for key in source_keys {
                if self.cached_retarget_source_asset(&key).is_none()
                    && self.resolve_retarget_source_asset(&key, true).is_some()
                {
                    warmed = true;
                }
            }
            if warmed {
                self.resolve_binding_retarget_source(id);
            }
        }
        let (asset_path, playable) = {
            let Some(binding) = self.model_animation_bindings.get(&id) else {
                return;
            };
            let Some(asset) = self.get_model_asset_for_entity(&binding.asset_path, id) else {
                return;
            };
            // Válido si el clip existe en el target (legacy u homónimo
            // retargeteado cuando es el enviado) o solo en la fuente con el
            // gate superado y siendo el clip enviado (`effective_clip_by_name`
            // devuelve `source: Some` únicamente en ese camino; con
            // transferencia por clip, un nombre solo-en-origen no enviado no
            // resuelve). Sin fuente o con gate fallido y sin clip del target:
            // comportamiento histórico exacto (aviso y no suena).
            let (source_asset, retarget_clip) = binding.retarget_for_clip(name);
            let playable = effective_clip_by_name(source_asset, retarget_clip, &asset, name)
                .is_some_and(|effective| {
                    effective.source.is_some() || asset.clips.iter().any(|c| c.name == name)
                });
            (binding.asset_path.clone(), playable)
        };
        let _ = asset_path;
        if !playable {
            log::warn!("[model_anim] clip '{name}' no encontrado para entidad {id}");
            return;
        }

        let blend_from = if blend_s > 1e-4 {
            self.active_model_clips
                .get(&id)
                .filter(|active| (active.playing || active.finished) && active.clip_name != name)
                .map(|active| ClipBlendState {
                    clip_name: active.clip_name.clone(),
                    time_s: active.time_s,
                    loop_: active.loop_,
                    elapsed_s: 0.0,
                    duration_s: blend_s,
                })
        } else {
            None
        };
        self.active_model_clips.insert(
            id,
            ActiveModelClip {
                clip_name: name.to_string(),
                time_s: 0.0,
                loop_,
                playing: true,
                finished: false,
                speed: 1.0,
                held: false,
                blend_from,
            },
        );
        self.emit_entity_animation_play_state(id);
    }

    /// Reproduce la siguiente animación del modelo enlazado a una entidad; al
    /// llegar a la última vuelve a la primera. Recorre la lista fusionada
    /// (clips propios + solo-en-origen de los retargets resueltos). Sirve
    /// para cualquier entidad con malla skinned, no solo para la demo.
    pub fn play_next_model_clip(&mut self, id: EntityId) {
        let Some(binding) = self.model_animation_bindings.get(&id) else {
            return;
        };
        let Some(asset) = self.get_model_asset_for_entity(&binding.asset_path, id) else {
            return;
        };
        let names = merged_model_clip_names(&asset, binding);
        if names.is_empty() {
            return;
        }
        let current = self
            .active_model_clips
            .get(&id)
            .map(|a| a.clip_name.as_str());
        let next = current
            .and_then(|name| names.iter().position(|n| n == name))
            .map(|i| (i + 1) % names.len())
            .unwrap_or(0);
        let name = names[next].clone();
        self.play_model_clip(id, &name, false);
    }

    pub fn stop_model_clip(&mut self, id: EntityId) {
        if let Some(active) = self.active_model_clips.get_mut(&id) {
            active.playing = false;
            active.time_s = 0.0;
            active.finished = true;
        }
        self.emit_entity_animation_play_state(id);
        send_event(&EngineEvent::AnimationFinished { entity_id: id });
    }

    pub fn set_default_model_clip(&mut self, id: EntityId, name: &str) {
        // Sin validación (histórico): el default puede ser un clip
        // solo-en-origen importado por retarget; se acepta por nombre.
        if self.model_animation_bindings.contains_key(&id) {
            self.model_clip_defaults.insert(id, name.to_string());
        }
    }

    pub fn update_skinned_animations(&mut self) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/skinned_animations");
        self.poll_retarget_source_loads();
        let dt = self.delta_time;
        let mut finished_ids: Vec<EntityId> = Vec::new();

        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            // Despawn paths that clear the ECS directly (e.g. worldgen
            // placements) must not keep a binding or its GPU meshes alive.
            if self.world.get::<Transform>(id).is_none() {
                self.retarget_source_by_entity.remove(&id);
                self.unbind_model_animations(id);
                continue;
            }
            // Fuente de retarget cargada/recargada tras el binding: refresco
            // barato (solo `model_assets`, sin disco) y, si la caché cambió,
            // la lista de clips se re-emite con la unión ya disponible.
            if self
                .model_animation_bindings
                .get(&id)
                .is_some_and(ModelAnimationBinding::has_retarget)
                && self.resolve_binding_retarget_source(id)
            {
                self.resend_model_clips_ready(id);
            }
            let (asset_path, part_gpu_indices, lookup) =
                match self.model_animation_bindings.get(&id) {
                    Some(binding) => (
                        binding.asset_path.clone(),
                        binding.part_gpu_indices.clone(),
                        PoseRetargetLookup::from_binding(binding),
                    ),
                    None => continue,
                };
            let asset = match self.get_model_asset_for_entity(&asset_path, id) {
                Some(a) => a,
                None => continue,
            };

            let active_snapshot = self
                .active_model_clips
                .get(&id)
                .filter(|active| active.is_playing() || active.held)
                .cloned();
            let Some(active_snapshot) = active_snapshot else {
                // Pose bind estática: basta con subirla una vez por enlace. Recalcular
                // toda la paleta de joints cada frame (MAX_JOINTS por pieza) duplicaba
                // el frame time del editor aunque no hubiera animación en curso.
                let bone_physics = self
                    .entity_bone_physics
                    .get(&id)
                    .is_some_and(|entries| !entries.is_empty());
                if bone_physics || !self.bind_pose_uploaded.contains(&id) {
                    self.write_joint_matrices_pose(
                        id,
                        &part_gpu_indices,
                        &asset,
                        &lookup,
                        None,
                        0.0,
                        false,
                        None,
                    );
                    if !bone_physics {
                        self.bind_pose_uploaded.insert(id);
                    }
                }
                continue;
            };
            // Con un clip activo la pose cambia cada frame; al volver a bind hay que reescribirla.
            self.bind_pose_uploaded.remove(&id);

            let clip_name = active_snapshot.clip_name.clone();
            let time_s = active_snapshot.time_s;
            let loop_ = active_snapshot.loop_;
            let (source_asset, retarget_clip) = lookup.for_clip(&clip_name);
            let Some(effective) =
                effective_clip_by_name(source_asset, retarget_clip, &asset, &clip_name)
            else {
                continue;
            };
            let duration_s = effective.clip.duration_s;
            let prev_time = time_s;
            let (new_time, finished) =
                advance_model_clip_time(time_s, dt * active_snapshot.speed, duration_s, loop_);
            if finished && !active_snapshot.finished {
                finished_ids.push(id);
            }

            let was_blending = active_snapshot.blend_from.is_some();
            let mut updated_blend = active_snapshot.blend_from.clone();
            let mut blend_render: Option<(String, f32, f32)> = None;
            if let Some(blend) = updated_blend.as_mut() {
                let (prev_source, prev_restriction) = lookup.for_clip(&blend.clip_name);
                let prev_effective =
                    effective_clip_by_name(prev_source, prev_restriction, &asset, &blend.clip_name);
                match prev_effective {
                    Some(prev_effective) => {
                        let (prev_new_time, _) = advance_model_clip_time(
                            blend.time_s,
                            dt,
                            prev_effective.clip.duration_s,
                            blend.loop_,
                        );
                        blend.time_s = prev_new_time;
                        blend.elapsed_s += dt;
                        if blend.elapsed_s >= blend.duration_s {
                            updated_blend = None;
                        } else {
                            blend_render = Some((
                                blend.clip_name.clone(),
                                blend.time_s,
                                (blend.elapsed_s / blend.duration_s).clamp(0.0, 1.0),
                            ));
                        }
                    }
                    None => updated_blend = None,
                }
            }
            if let Some(active) = self.active_model_clips.get_mut(&id) {
                active.time_s = new_time;
                active.blend_from = updated_blend;
            }

            let root_motion = self
                .root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(&clip_name))
                .copied()
                .unwrap_or(false);
            // Root motion is blocked while a crossfade is in progress.
            let root_motion_active = root_motion && !was_blending;
            let player_driven =
                self.is_play_controller_active() && self.play_character_entity == Some(id);
            if root_motion_active && !player_driven {
                apply_clip_root_motion_to_entity(
                    self,
                    id,
                    &asset,
                    source_asset,
                    retarget_clip,
                    &clip_name,
                    prev_time,
                    dt,
                    loop_,
                );
            }

            let blend_pose = blend_render.as_ref().map(|(name, time, weight)| BlendPose {
                clip_name: name.as_str(),
                time_s: *time,
                weight: *weight,
            });
            self.write_joint_matrices_pose(
                id,
                &part_gpu_indices,
                &asset,
                &lookup,
                Some(&clip_name),
                new_time,
                root_motion_active,
                blend_pose,
            );
        }

        for id in finished_ids {
            if let Some(active) = self.active_model_clips.get_mut(&id) {
                active.playing = false;
                active.finished = true;
            }
            self.emit_entity_animation_play_state(id);
            send_event(&EngineEvent::AnimationFinished { entity_id: id });
        }
    }

    pub(super) fn write_joint_matrices_all_parts(
        &mut self,
        entity_id: EntityId,
        part_gpu_indices: &[usize],
        asset: &ModelAsset,
        binding: &ModelAnimationBinding,
        clip: Option<&AnimationClip>,
        time_s: f32,
    ) {
        let lookup = PoseRetargetLookup::from_binding(binding);
        self.write_joint_matrices_pose(
            entity_id,
            part_gpu_indices,
            asset,
            &lookup,
            clip.map(|clip| clip.name.as_str()),
            time_s,
            false,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn write_joint_matrices_pose(
        &mut self,
        entity_id: EntityId,
        part_gpu_indices: &[usize],
        asset: &ModelAsset,
        lookup: &PoseRetargetLookup,
        clip_name: Option<&str>,
        time_s: f32,
        strip_root_yaw: bool,
        blend: Option<BlendPose<'_>>,
    ) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/write_joint_matrices");
        let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
        let mut local_transforms = asset.bind_local[..joint_count].to_vec();

        if let Some(clip_name) = clip_name {
            // `clip_name` is the target-side selection (or `None` for bind
            // pose): callers must not pass an already-effective source
            // clip. Resolve it here by name: retargeted from the source
            // under the gate (homonymous or source-only), exact legacy
            // otherwise, bind pose when neither asset holds the name. The
            // root lock then pins the source-space root joint mapped onto
            // this rig, falling back to the legacy target root — computed
            // from the real target clip — when the source root has no
            // mapped counterpart (see `lock_root_planar_translation_selected`).
            let (source_asset, retarget_clip) = lookup.for_clip(clip_name);
            if let Some(effective) =
                effective_clip_by_name(source_asset, retarget_clip, asset, clip_name)
            {
                apply_clip_to_locals_selected_with_options(
                    effective.source,
                    effective.clip,
                    asset,
                    time_s,
                    &mut local_transforms,
                    strip_root_yaw,
                );
                // Only root-motion playback pins planar XZ and strips yaw:
                // the entity transform owns displacement/turn. In-place clips
                // keep their Hips sway/bob (no per-frame recentering).
                if strip_root_yaw {
                    lock_root_planar_translation_selected(&mut local_transforms, asset, &effective);
                }
                if let Some(blend) = blend {
                    let (prev_source, prev_restriction) = lookup.for_clip(blend.clip_name);
                    if let Some(prev_effective) = effective_clip_by_name(
                        prev_source,
                        prev_restriction,
                        asset,
                        blend.clip_name,
                    ) {
                        let mut prev_locals = asset.bind_local[..joint_count].to_vec();
                        apply_clip_to_locals_selected_with_options(
                            prev_effective.source,
                            prev_effective.clip,
                            asset,
                            blend.time_s,
                            &mut prev_locals,
                            strip_root_yaw,
                        );
                        if strip_root_yaw {
                            lock_root_planar_translation_selected(
                                &mut prev_locals,
                                asset,
                                &prev_effective,
                            );
                        }
                        local_transforms =
                            blend_local_poses(&prev_locals, &local_transforms, blend.weight);
                    }
                }
            }
        }

        self.apply_bone_physics_to_locals(entity_id, asset, self.delta_time, &mut local_transforms);

        let use_per_part_ibm = asset.bind_pose_from_ibm && !asset.joint_gltf_nodes.is_empty();
        let shared_global = if use_per_part_ibm {
            None
        } else {
            Some(asset_joint_globals_with_locals(asset, &local_transforms))
        };

        let norm = asset.mesh_normalize;
        let inv_norm = norm.inverse();

        for (pi, &gpu_idx) in part_gpu_indices.iter().enumerate() {
            let Some(part) = asset.parts.get(pi) else {
                continue;
            };
            let per_part_global = if use_per_part_ibm {
                Some(gltf_bind_globals_from_ibm(
                    &part.inverse_bind,
                    &asset.bind_local[..joint_count],
                    &local_transforms,
                ))
            } else {
                None
            };
            let global: &[Mat4] = if let Some(ref globals) = per_part_global {
                globals
            } else {
                shared_global.as_ref().expect("shared_global")
            };
            let inv_mesh = part.mesh_bind_world.inverse();
            let gltf_skin = !asset.joint_gltf_nodes.is_empty();
            if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx)
                && entry.is_live()
            {
                // Reuse the entry's palette allocation (created identity-filled
                // with MAX_JOINTS entries; its joint count is fixed by the
                // asset) instead of two fresh 512-matrix allocations per part.
                if entry.joint_palette.len() != MAX_JOINTS {
                    entry
                        .joint_palette
                        .resize(MAX_JOINTS, Mat4::IDENTITY.to_cols_array_2d());
                }
                let filled = fill_joint_palette(
                    &mut entry.joint_palette,
                    global,
                    &part.inverse_bind,
                    norm,
                    inv_norm,
                    inv_mesh,
                    gltf_skin,
                );
                // El prefijo subido nunca decrece: cubre el joint autoral
                // mayor y todo lo que el fill escribió esta vez.
                entry.joint_count = entry.joint_count.max(filled);
            }
            self.update_first_person_part(entity_id, asset, pi, gpu_idx, global, || {
                if use_per_part_ibm {
                    gltf_bind_globals_from_ibm(
                        &part.inverse_bind,
                        &asset.bind_local[..joint_count],
                        &asset.bind_local[..joint_count],
                    )
                } else {
                    asset_joint_globals_with_locals(asset, &asset.bind_local)
                }
            });
        }
    }

    /// Joint globals for `entity_id` playing `clip` on `asset` (target rig),
    /// retargeted from the binding's source asset when one is set, exact
    /// legacy otherwise. Sockets (`entity_sockets::bone_world_transform`)
    /// and bone picking (`socket_bone_pick::entity_skeleton_globals`, which
    /// also backs bone-physics picking) call this variant instead of the
    /// free [`asset_joint_globals_with_clip`], so they share the rendered
    /// pose's retarget *selection*. Callers pass the clip selected on the
    /// target rig; under an active retarget the homonymous source clip is
    /// resolved here ([`effective_clip`]) so sockets/picking follow the
    /// same source clip as the GPU path, and without one (or without a
    /// homonym) the exact legacy pose is returned. Note this matches the
    /// selection only, not the final GPU pose bit-for-bit:
    /// `write_joint_matrices_all_parts` additionally applies the root
    /// planar lock and bone physics after selecting locals.
    pub fn asset_joint_globals_with_clip_for_entity(
        &self,
        entity_id: EntityId,
        asset: &ModelAsset,
        clip: Option<&AnimationClip>,
        time_s: f32,
    ) -> Vec<Mat4> {
        let binding = self.model_animation_bindings.get(&entity_id);
        match clip {
            Some(target_clip) => {
                let (source_asset, retarget_clip) = binding
                    .map(|binding| binding.retarget_for_clip(&target_clip.name))
                    .unwrap_or((None, None));
                let effective = effective_clip(source_asset, retarget_clip, asset, target_clip);
                asset_joint_globals_with_clip_selected(
                    effective.source,
                    Some(effective.clip),
                    time_s,
                    asset,
                )
            }
            None => {
                // `None` llega cuando el llamador no encontró el clip activo
                // en el target: puede ser un nombre solo-en-origen en
                // reproducción. Se resuelve por nombre desde el estado
                // activo y, solo si el gate lo retargetea, se sigue la pose
                // del GPU; en cualquier otro caso, bind pose como hasta ahora.
                let active = self
                    .active_model_clips
                    .get(&entity_id)
                    .filter(|active| active.playing && !active.finished)
                    .cloned();
                let active_source_only = active.and_then(|active| {
                    let (source_asset, retarget_clip) = binding
                        .map(|binding| binding.retarget_for_clip(&active.clip_name))
                        .unwrap_or((None, None));
                    effective_clip_by_name(source_asset, retarget_clip, asset, &active.clip_name)
                        .filter(|effective| effective.source.is_some())
                        .map(|effective| (effective.source, effective.clip, active.time_s))
                });
                match active_source_only {
                    Some((source_asset, clip, active_time)) => {
                        asset_joint_globals_with_clip_selected(
                            source_asset,
                            Some(clip),
                            active_time,
                            asset,
                        )
                    }
                    None => asset_joint_globals_with_clip_selected(None, None, time_s, asset),
                }
            }
        }
    }

    /// Delta del hueso raíz del clip activo del jugador.
    ///
    /// La traslación se devuelve en espacio de mundo (escalada y rotada por el
    /// transform actual de la entidad); la rotación es el delta local ya
    /// reducido a yaw, para componerlo una sola vez con la rotación actual
    /// (`t.rotation * root_rotation`) sin doble giro. Se calcula entre `time_s`
    /// y `time_s + dt`, sumando a través del wrap de loop.
    pub fn root_motion_delta_for_player(&self, dt: f32) -> Option<(Vec3, Quat)> {
        if dt <= 0.0 {
            return None;
        }
        let id = self.play_character_entity?;
        let active = self.active_model_clips.get(&id)?;
        if !active.playing || active.finished {
            return None;
        }
        if active.blending() {
            return None;
        }
        if !self
            .root_motion_by_clip
            .get(&id)
            .and_then(|by_name| by_name.get(&active.clip_name))
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let binding = self.model_animation_bindings.get(&id)?;
        let asset = self.get_model_asset_for_entity(&binding.asset_path, id)?;
        let (source_asset, retarget_clip) = binding.retarget_for_clip(&active.clip_name);
        let effective =
            effective_clip_by_name(source_asset, retarget_clip, &asset, &active.clip_name)?;
        let clip_duration_s = effective.clip.duration_s;
        let (local_delta, local_rot) = root_motion_delta_over_interval(
            source_asset,
            retarget_clip,
            &asset,
            &active.clip_name,
            active.time_s,
            dt,
            clip_duration_s,
            active.loop_,
        )?;

        let t = self.world.get::<Transform>(id)?;
        let scaled = Vec3::new(
            local_delta.x * t.scale.x,
            local_delta.y * t.scale.y,
            local_delta.z * t.scale.z,
        );
        Some((t.rotation * scaled, extract_yaw_quat(local_rot)))
    }
}
