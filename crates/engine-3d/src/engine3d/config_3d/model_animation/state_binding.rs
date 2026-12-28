use super::*;

impl State {
    /// Camino inmediato: resuelve el asset, sube todas las piezas y cierra el
    /// binding en el mismo frame. El jugador en caliente no usa esto: su swap se
    /// reparte por frame (`config_3d::play_character_swap`) sin bloquear el motor.
    pub fn try_bind_model_animations_with_gltf(
        &mut self,
        id: EntityId,
        path: &str,
        gltf_file: Option<&GltfFile>,
    ) {
        self.reset_model_animation_state(id);
        let Some(mut upload) = self.prepare_model_animation_upload(id, path, gltf_file, true)
        else {
            return;
        };
        self.upload_model_animation_parts(id, &mut upload, usize::MAX);
        self.finish_model_animation_binding(id, path, upload);
    }

    /// Limpia binding y animaciones 2D de la entidad antes de sustituir su mesh.
    pub fn reset_model_animation_state(&mut self, id: EntityId) {
        self.unbind_model_animations(id);
        // Clips embebidos 3D sustituyen animaciones 2D por hoja de sprites en esta entidad.
        self.animations.remove(&id);
        self.active_animations.remove(&id);
        self.default_animation_by_entity.remove(&id);
    }

    /// Resuelve `ModelAsset` y clips **sin tocar la GPU ni el binding vivo**.
    /// Con `allow_source_parse = false` no se lee el archivo fuente: si el asset
    /// no está en memoria se omite el skinning (el swap del jugador no puede
    /// bloquear el hilo del motor con un parseo de disco).
    pub(crate) fn prepare_model_animation_upload(
        &mut self,
        id: EntityId,
        path: &str,
        gltf_file: Option<&GltfFile>,
        allow_source_parse: bool,
    ) -> Option<PendingModelAnimationUpload> {
        let normalize = if self.play_character_entity == Some(id) {
            Some(PLAY_CHARACTER_BODY_HEIGHT)
        } else {
            None
        };

        let cache_key = self.model_cache_key(path);
        let asset_key = crate::engine3d::config_3d::static_model_cache::model_asset_cache_key(
            &cache_key, normalize,
        );

        let cached_asset = self
            .model_assets
            .get(&asset_key)
            .or_else(|| {
                if asset_key != cache_key {
                    self.model_assets.get(&cache_key)
                } else {
                    None
                }
            })
            .map(Arc::clone);
        let asset = if let Some(cached) = cached_asset {
            cached
        } else if !allow_source_parse {
            log::info!(
                "[model_anim] sin ModelAsset en caché para {asset_key}: skinning omitido (swap sin bloquear)"
            );
            return None;
        } else if let Some(file) = gltf_file {
            match model_asset::load_model_asset_from_gltf(file, normalize) {
                Some(loaded) => {
                    self.model_assets
                        .insert(asset_key.clone(), Arc::clone(&loaded));
                    loaded
                }
                None => {
                    let clip_meta: Vec<ModelClipInfoEvent> =
                        model_asset::list_gltf_clip_infos_from_file(file)
                            .into_iter()
                            .map(|c| ModelClipInfoEvent {
                                name: c.name,
                                duration_s: c.duration_s,
                                fps: c.fps,
                                root_motion: false,
                            })
                            .collect();
                    if !clip_meta.is_empty() {
                        send_event(&EngineEvent::ModelClipsReady {
                            id,
                            path: cache_key.clone(),
                            clips: clip_meta,
                        });
                    }
                    log::warn!("[model_anim] glTF sin skinning utilizable: {asset_key}");
                    return None;
                }
            }
        } else {
            let load_path = self.model_library_path_for(path);

            match model_asset::load_model_asset(Path::new(&load_path), normalize) {
                Some(loaded) => {
                    self.model_assets
                        .insert(asset_key.clone(), Arc::clone(&loaded));
                    loaded
                }
                None => {
                    let warm_play = normalize.is_some();
                    self.ensure_model_anim_assets_from_raiasset(&cache_key, warm_play);
                    let resolved = self
                        .model_assets
                        .get(&asset_key)
                        .or_else(|| {
                            if asset_key != cache_key {
                                self.model_assets.get(&cache_key)
                            } else {
                                None
                            }
                        })
                        .map(Arc::clone);
                    match resolved {
                        Some(loaded) => {
                            if !self.model_assets.contains_key(&asset_key) {
                                self.model_assets
                                    .insert(asset_key.clone(), Arc::clone(&loaded));
                            }
                            loaded
                        }
                        None => {
                            log::warn!("[model_anim] sin model_assets para {asset_key}");
                            return None;
                        }
                    }
                }
            }
        };

        if asset.parts.is_empty() {
            // Sin piezas skinned no se crea binding: el render saltaría la malla
            // estática de la entidad y la dejaría invisible.
            log::warn!("[model_anim] asset sin piezas skinned: {asset_key}");
            return None;
        }

        let clips: Vec<ModelClipInfoEvent> = asset
            .clips
            .iter()
            .map(|c| ModelClipInfoEvent {
                name: c.name.clone(),
                duration_s: c.duration_s,
                fps: c.fps,
                root_motion: false,
            })
            .collect();

        let parts_len = asset.parts.len();
        Some(PendingModelAnimationUpload {
            asset,
            asset_key,
            clips,
            uploaded_parts: Vec::with_capacity(parts_len),
            uploaded: 0,
        })
    }

    /// Sube como mucho `budget` piezas skinned; el llamador decide con
    /// [`crate::engine3d::config_3d::static_model_cache::play_character_skin_complete`].
    pub fn upload_model_animation_parts(
        &mut self,
        id: EntityId,
        upload: &mut PendingModelAnimationUpload,
        budget: usize,
    ) {
        let total = upload.asset.parts.len();
        let end = upload.uploaded.saturating_add(budget).min(total);
        while upload.uploaded < end {
            let pi = upload.uploaded;
            let mesh_label = format!("skinned-{id}-p{pi}");
            let part = &upload.asset.parts[pi];
            let gpu_mesh = upload_skinned(
                &self.vulkan,
                &part.mesh.vertices,
                &part.mesh.indices,
                &mesh_label,
            );
            upload.uploaded_parts.push(UploadedSkinnedPart {
                mesh: gpu_mesh,
                joint_count: authored_joint_count(&part.mesh.vertices),
            });
            upload.uploaded += 1;
        }
    }

    /// Cierra el binding con las piezas ya subidas y reparte texturas y pose inicial.
    pub fn finish_model_animation_binding(
        &mut self,
        id: EntityId,
        path: &str,
        upload: PendingModelAnimationUpload,
    ) {
        let PendingModelAnimationUpload {
            asset,
            asset_key,
            clips,
            uploaded_parts,
            ..
        } = upload;
        let fallback_layer = self.fallback_layer;

        // Retarget durable: sobrevive al re-bind (reemplazo de modelo y
        // restore diferido del jugador). Manda el estado de sesión
        // (`retarget_source_by_entity`, que acumula todos los envíos); si no
        // hay entrada de sesión, se conserva el del binding anterior de esta
        // misma entidad (lista + fuente model-wide legacy).
        let session_retarget = self.retarget_source_by_entity.get(&id).cloned();
        let retarget_state = match session_retarget {
            Some(state) => state,
            None => self
                .model_animation_bindings
                .get(&id)
                .map(ModelAnimationBinding::retarget_state)
                .unwrap_or_default(),
        };
        let model_wide_source = retarget_state
            .model_wide
            .clone()
            .filter(|key| !key.trim().is_empty());
        let retarget_model_wide = model_wide_source.map(|key| RetargetModelWideBinding {
            source_asset: self.cached_retarget_source_asset(&key),
            source_model_id: key,
        });
        let retarget_clips: Vec<RetargetClipBinding> = retarget_state
            .clips
            .iter()
            .filter(|entry| {
                !entry.clip.trim().is_empty() && !entry.source_model_id.trim().is_empty()
            })
            .map(|entry| RetargetClipBinding {
                clip: entry.clip.clone(),
                source_model_id: entry.source_model_id.clone(),
                source_asset: self.cached_retarget_source_asset(&entry.source_model_id),
            })
            .collect();

        // Any previous binding for this entity is replaced: free its GPU
        // meshes (stable slots) before storing the newly uploaded parts.
        if let Some(old_binding) = self.model_animation_bindings.remove(&id) {
            self.release_skinned_gpu_indices(&old_binding.part_gpu_indices);
        }
        let mut part_gpu_indices = Vec::with_capacity(uploaded_parts.len());
        for part in uploaded_parts {
            let gpu_idx = select_skinned_gpu_slot(&self.skinned_gpu_meshes);
            let entry = GpuSkinnedMeshEntry {
                mesh: Some(part.mesh),
                joint_palette: vec![Mat4::IDENTITY.to_cols_array_2d(); MAX_JOINTS],
                joint_count: part.joint_count,
                first_person_palette: Vec::new(),
            };
            if gpu_idx < self.skinned_gpu_meshes.len() {
                self.skinned_gpu_meshes[gpu_idx] = entry;
            } else {
                self.skinned_gpu_meshes.push(entry);
            }
            part_gpu_indices.push(gpu_idx);
        }
        let parts_len = part_gpu_indices.len();

        let binding = ModelAnimationBinding {
            // Clave canónica: es la que usa `model_assets`. Guardar la ruta cruda
            // (con `\` en Windows) hacía que `collect_skinned_trace_targets`
            // descartara la entidad al no encontrarla en el mapa, y con RT activo
            // el modelo skinned desaparecía por completo.
            asset_path: asset_key.clone(),
            part_gpu_indices,
            part_tex_layers: vec![fallback_layer; parts_len],
            part_mr_tex_layers: vec![u32::MAX; parts_len],
            part_ao_tex_layers: vec![u32::MAX; parts_len],
            part_emissive_tex_layers: vec![u32::MAX; parts_len],
            part_normal_tex_layers: vec![u32::MAX; parts_len],
            tex_layer: fallback_layer,
            retarget_model_wide,
            retarget_clips,
        };
        log::info!(
            "[model_anim] binding de {asset_key}: parts={} clips={}",
            binding.part_gpu_indices.len(),
            clips.len()
        );
        self.model_animation_bindings.insert(id, binding.clone());
        crate::engine3d::config_3d::entity_textures::bootstrap_entity_model_textures(
            self, id, path,
        );

        // La lista emitida incluye los clips solo-en-origen de todos los
        // envíos acumulados cuando el gate de retarget pasa para cada par
        // (el homónimo se queda con la fila del target, que reproducirá
        // retargeteado solo si está registrado como enviado).
        let clips = merge_retarget_clip_infos(&clips, &binding, &asset, |name| {
            self.root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(name))
                .copied()
                .unwrap_or(false)
        });
        send_event(&EngineEvent::ModelClipsReady {
            id,
            path: path.to_string(),
            clips,
        });
        self.write_joint_matrices_all_parts(
            id,
            &binding.part_gpu_indices,
            &asset,
            &binding,
            None,
            0.0,
        );
    }

    /// Re-emite metadatos de clips ya enlazados (p. ej. tras cargar un proyecto en el renderer).
    /// Con fuente de retarget resuelta y gate superado, la lista es la unión:
    /// clips del target más los solo-en-origen (el homónimo conserva la fila
    /// del target). Sin fuente o con gate fallido, exacto legacy.
    pub fn resend_model_clips_ready(&self, id: EntityId) {
        let Some(binding) = self.model_animation_bindings.get(&id) else {
            return;
        };
        let path = binding.asset_path.clone();
        let root_motion_of = |name: &str| {
            self.root_motion_by_clip
                .get(&id)
                .and_then(|by_name| by_name.get(name))
                .copied()
                .unwrap_or(false)
        };
        let mut target_asset: Option<Arc<ModelAsset>> = None;
        let clip_meta: Vec<crate::engine3d::ipc::ModelClipInfoEvent> =
            if let Some(asset) = self.model_assets.get(&path) {
                target_asset = Some(Arc::clone(asset));
                asset
                    .clips
                    .iter()
                    .map(|c| crate::engine3d::ipc::ModelClipInfoEvent {
                        name: c.name.clone(),
                        duration_s: c.duration_s,
                        fps: c.fps,
                        root_motion: root_motion_of(&c.name),
                    })
                    .collect()
            } else {
                let path_buf = Path::new(&path);
                let infos = if crate::engine3d::config_3d::is_gltf_model_path(&path) {
                    model_asset::list_gltf_clip_infos(path_buf)
                } else {
                    model_asset::list_model_clip_infos(path_buf)
                };
                infos
                    .into_iter()
                    .map(|c| ModelClipInfoEvent {
                        name: c.name,
                        duration_s: c.duration_s,
                        fps: c.fps,
                        root_motion: false,
                    })
                    .collect()
            };
        let clip_meta = match target_asset {
            Some(target) => merge_retarget_clip_infos(&clip_meta, binding, &target, root_motion_of),
            None => clip_meta,
        };
        if clip_meta.is_empty() {
            return;
        }
        send_event(&EngineEvent::ModelClipsReady {
            id,
            path,
            clips: clip_meta,
        });
    }

    pub fn resend_all_model_clips_ready(&self) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            self.resend_model_clips_ready(id);
        }
    }
}
