use super::*;

impl State {
    pub fn cmd_assets(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::LoadModel {
                path,
                single_instance,
                entity_category,
                kind,
            }) => {
                let category = entity_category.as_deref();
                let kind = kind.as_deref().unwrap_or("model");
                if single_instance.unwrap_or(false) {
                    self.load_model_single(&path, category, kind);
                } else {
                    self.load_model(&path, category, kind);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(ModelsCommand::LoadModelAsset {
                path,
                name,
                category,
                groups,
            })) => {
                if let Some(groups) = groups {
                    self.start_imported_model_pipeline_with_groups(
                        &path,
                        &name,
                        category.as_deref(),
                        Some(groups),
                    );
                } else {
                    self.register_model_asset(&path, &name, category.as_deref());
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(
                ModelsCommand::AnalyzeModelAsset {
                    path,
                    name,
                    category,
                },
            )) => {
                let name = name
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or_else(|| {
                        std::path::Path::new(&path)
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("model")
                            .to_string()
                    });
                match crate::engine3d::assets::split::analyze_model_file(std::path::Path::new(
                    &path,
                )) {
                    Ok(analysis) => send_event(&EngineEvent::ModelSplitAnalysis {
                        path,
                        name,
                        category,
                        static_model: analysis.is_static,
                        parts: analysis.parts,
                        groups: analysis.groups,
                        error: None,
                    }),
                    Err(error) => send_event(&EngineEvent::ModelSplitAnalysis {
                        path,
                        name,
                        category,
                        static_model: false,
                        parts: Vec::new(),
                        groups: Vec::new(),
                        error: Some(error),
                    }),
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(
                ModelsCommand::RemoveModelAsset { model_id },
            )) => {
                let variant_ids: Vec<String> = self
                    .model_store
                    .values()
                    .filter(|entry| entry.pack_model_id.as_deref() == Some(model_id.as_str()))
                    .filter_map(|entry| entry.model_id.clone())
                    .collect();
                let removed = self
                    .imported_model_registry
                    .get(&model_id)
                    .is_some()
                    .then(|| self.remove_model_from_library(&model_id))
                    .flatten();
                if let Some(removed) = removed {
                    for variant_id in variant_ids {
                        if let Some(removed_variant) = self.remove_model_from_library(&variant_id) {
                            send_event(&EngineEvent::ModelAssetRemoved {
                                path: removed_variant,
                            });
                        }
                    }
                    send_event(&EngineEvent::ModelAssetRemoved {
                        path: removed.clone(),
                    });
                    log::info!("[model] eliminado de recursos: {}", removed);
                    // El editor nativo y el renderer reconstruyen sus listas desde el
                    // motor: el evento de borrado lleva la clave canónica (`model_id`)
                    // y la fila puede estar listada con la ruta fuente.
                    self.send_models_list();
                } else {
                    log::warn!(
                        "[model] intento de eliminar modelo inexistente: {}",
                        model_id
                    );
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(ModelsCommand::GetModelsList)) => {
                self.send_models_list();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(
                ModelsCommand::RenderModelThumbnail {
                    model_id,
                    size,
                    request_id,
                },
            )) => {
                // Solo encola: el render ocurre en `render_into` con presupuesto
                // por frame, para no bloquear el hilo del motor.
                self.queue_model_thumbnail(model_id, size, request_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(ModelsCommand::GlobalizeModel {
                model_id,
            })) => {
                // Globalizar tambi�n carga GPU on demand y reemite `models_list`.
                self.globalize_model_asset(&model_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::Models(ModelsCommand::SpawnModelPack {
                model_id,
                position,
            })) => {
                self.spawn_model_pack(&model_id, position);
            }
            EngineCommand::Common(EngineCommandCommon::ReloadAsset { path }) => {
                log::info!("[IPC] ReloadAsset: {}", path);
                let key = self.model_path_key(&path);
                let play_key =
                    crate::engine3d::config_3d::static_model_cache::play_character_cache_key(&key);
                if self.static_model_cache.contains_key(&key)
                    || self.static_model_cache.contains_key(&play_key)
                {
                    let mut removed_parts = Vec::new();
                    if let Some(parts) = self.static_model_cache.remove(&key) {
                        removed_parts.extend(parts);
                    }
                    if let Some(parts) = self.static_model_cache.remove(&play_key) {
                        removed_parts.extend(parts);
                    }
                    self.release_cached_model_parts(&removed_parts);
                    self.model_assets.remove(&key);
                    self.model_assets.remove(&play_key);
                    self.model_collision_bounds.remove(&key);
                    crate::engine3d::config_3d::model_asset::invalidate_gltf_import_cache(
                        std::path::Path::new(&key),
                    );
                    log::info!(
                        "[hot-reload] Caché de modelo invalidada; recarga al volver a instanciar: {}",
                        path
                    );
                } else {
                    log::warn!("[hot-reload] Path no está en caché de modelos 3D: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::LoadSprite { id, path, name }) => {
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        use image::ImageReader;
                        match ImageReader::new(std::io::Cursor::new(&bytes))
                            .with_guessed_format()
                            .map_err(|e| e.to_string())
                            .and_then(|mut r| {
                                r.limits(crate::engine3d::assets::image_decode::decode_limits());
                                r.decode().map_err(|e| e.to_string())
                            }) {
                            Ok(img) => {
                                let img = img.to_rgba8();
                                let (w, h) = img.dimensions();
                                let id = rai_engine_core::resource_id::load_id(
                                    id,
                                    "spr",
                                    &path,
                                    self.sprite_store.iter().map(|(id, s)| (id, s.0.as_str())),
                                );
                                self.sprite_store
                                    .insert(id.clone(), (path.clone(), name.clone(), w, h));
                                send_event(&EngineEvent::SpriteLoaded {
                                    id,
                                    path,
                                    name,
                                    width: w,
                                    height: h,
                                });
                            }
                            Err(e) => {
                                log::error!("[sprite] error decodificando {}: {}", path, e);
                                send_event(&EngineEvent::Error {
                                    message: format!("Error al decodificar sprite: {e}"),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("[sprite] error leyendo {}: {}", path, e);
                        send_event(&EngineEvent::Error {
                            message: format!("No se pudo leer el sprite: {e}"),
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSprite { id }) => {
                if let Some(s) = self.sprite_store.remove(&id) {
                    let path = s.0;
                    send_event(&EngineEvent::SpriteRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[sprite] eliminado: {}", path);
                } else {
                    log::warn!("[sprite] intento de eliminar sprite inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetSpritesList) => {
                let sprites: Vec<crate::engine3d::ipc::SpriteInfo> = self
                    .sprite_store
                    .iter()
                    .map(
                        |(id, &(ref path, ref name, w, h))| crate::engine3d::ipc::SpriteInfo {
                            id: id.clone(),
                            path: path.clone(),
                            name: name.clone(),
                            width: w,
                            height: h,
                        },
                    )
                    .collect();
                send_event(&EngineEvent::SpritesList { sprites });
            }
            EngineCommand::Common(EngineCommandCommon::LoadSound { id, path, name }) => {
                let id = id.unwrap_or_else(|| rai_engine_core::resource_id::new_resource_id("snd"));
                self.sound_store
                    .insert(id.clone(), (path.clone(), name.clone()));
                send_event(&EngineEvent::SoundLoaded {
                    id,
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSound { id }) => {
                if let Some((path, _)) = self.sound_store.remove(&id) {
                    self.game_menu.forget_sound(&path);
                    send_event(&EngineEvent::SoundRemoved {
                        id: id.clone(),
                        path: path.clone(),
                    });
                    log::info!("[sound] eliminado: {}", path);
                } else {
                    log::warn!("[sound] intento de eliminar sonido inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::PreviewBuiltinSound { sound }) => {
                self.preview_builtin_sound(&sound);
            }
            EngineCommand::Common(EngineCommandCommon::GetSoundsList) => {
                let sounds: Vec<crate::engine3d::ipc::SoundInfo> = self
                    .sound_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine3d::ipc::SoundInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::SoundsList { sounds });
            }
            EngineCommand::Common(EngineCommandCommon::LoadFont { id, path, name }) => {
                let loaded = crate::text::validate_font_file(&path)
                    .and_then(|()| self.i18n.ensure_font(&path, &name).map(|_| ()));
                match loaded {
                    Ok(()) => {
                        let id = rai_engine_core::resource_id::load_id(
                            id,
                            "fnt",
                            &path,
                            self.font_store.iter().map(|(id, f)| (id, f.0.as_str())),
                        );
                        self.font_store
                            .insert(id.clone(), (path.clone(), name.clone()));
                        self.interaction_prompt_cache.clear();
                        self.interaction_prompt_glyph_instances.clear();
                        self.rebuild_player_ui_overlay();
                        send_event(&EngineEvent::FontLoaded {
                            id,
                            path: path.clone(),
                            name: name.clone(),
                        });
                    }
                    Err(e) => {
                        log::error!("[font] error cargando {}: {}", path, e);
                        send_event(&EngineEvent::Error {
                            message: format!("Error al cargar fuente: {e}"),
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveFont { id }) => {
                if let Some(f) = self.font_store.remove(&id) {
                    let path = f.0;
                    let _ = self.i18n.remove_font(&path);
                    self.interaction_prompt_cache.clear();
                    self.interaction_prompt_glyph_instances.clear();
                    self.rebuild_player_ui_overlay();
                    send_event(&EngineEvent::FontRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[font] eliminada: {}", path);
                } else {
                    log::warn!("[font] intento de eliminar fuente inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetFontsList) => {
                let fonts: Vec<crate::engine3d::ipc::FontInfo> = self
                    .font_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine3d::ipc::FontInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::FontsList { fonts });
            }
            EngineCommand::Common(EngineCommandCommon::LoadHudImage { id, path, name }) => {
                match crate::engine3d::hud_image_asset::validate_hud_image_file(&path) {
                    Ok((width_px, height_px)) => {
                        let id = rai_engine_core::resource_id::load_id(
                            id,
                            "img",
                            &path,
                            self.hud_image_store
                                .iter()
                                .map(|(id, m)| (id, m.path.as_str())),
                        );
                        self.hud_image_store.insert(
                            id.clone(),
                            crate::engine3d::hud_image_asset::HudImageAssetMeta {
                                path: path.clone(),
                                name: name.clone(),
                                width_px,
                                height_px,
                            },
                        );
                        send_event(&EngineEvent::HudImageLoaded {
                            id,
                            path: path.clone(),
                            name: name.clone(),
                            width: width_px,
                            height: height_px,
                        });
                    }
                    Err(e) => {
                        log::error!("[hud-image] error cargando {}: {}", path, e);
                        send_event(&EngineEvent::Error {
                            message: format!("Error al cargar imagen HUD: {e}"),
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveHudImage { id }) => {
                if let Some(m) = self.hud_image_store.remove(&id) {
                    let path = m.path;
                    send_event(&EngineEvent::HudImageRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[hud-image] eliminada: {}", path);
                } else {
                    log::warn!("[hud-image] intento de eliminar imagen inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetHudImagesList) => {
                let images: Vec<crate::engine3d::ipc::HudImageInfo> = self
                    .hud_image_store
                    .iter()
                    .map(|(id, meta)| crate::engine3d::ipc::HudImageInfo {
                        id: id.clone(),
                        path: meta.path.clone(),
                        name: meta.name.clone(),
                        width: meta.width_px,
                        height: meta.height_px,
                    })
                    .collect();
                send_event(&EngineEvent::HudImagesList { images });
            }
            EngineCommand::Common(EngineCommandCommon::LoadBackgroundAsset { id, path, name }) => {
                let id = rai_engine_core::resource_id::load_id(
                    id,
                    "bg",
                    &path,
                    self.background_store
                        .iter()
                        .map(|(id, b)| (id, b.0.as_str())),
                );
                self.background_store
                    .insert(id.clone(), (path.clone(), name.clone()));
                send_event(&EngineEvent::BackgroundAssetLoaded {
                    id,
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::PurgeUserTexture { folder, apply }) => {
                self.purge_user_texture(&folder, apply);
            }
            EngineCommand::Common(EngineCommandCommon::RemoveBackgroundAsset { id }) => {
                if let Some(b) = self.background_store.remove(&id) {
                    let path = b.0;
                    send_event(&EngineEvent::BackgroundAssetRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[background] eliminado: {}", path);
                } else {
                    log::warn!("[background] intento de eliminar fondo inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetBackgroundsList) => {
                let backgrounds: Vec<crate::engine3d::ipc::BackgroundInfo> = self
                    .background_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine3d::ipc::BackgroundInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::BackgroundsList { backgrounds });
            }
            other => return Some(other),
        }
        None
    }

    /// Lista de biblioteca de modelos para el editor/renderer, con el alcance
    /// por escena de cada recurso (`docs/yaml/persistence/Save_Proyect_Model.yaml`).
    pub fn send_models_list(&mut self) {
        let active_scene_id = self.editor_scenes.active_scene_id;
        let models: Vec<crate::engine3d::ipc::ModelInfo> = self
            .model_store
            .iter()
            .map(|(path, entry)| {
                let state = entry.model_id.as_ref().and_then(|id| {
                    self.imported_model_registry.get(id).map(|e| {
                        match e.state {
                            rai_engine_core::assets::AssetState::Importing => "importing",
                            rai_engine_core::assets::AssetState::Ready => "ready",
                            rai_engine_core::assets::AssetState::Failed => "failed",
                            // El modelo ya se usa mientras se hornean los tiers
                            // superiores: el editor bloquea el selector.
                            rai_engine_core::assets::AssetState::BakingTiers => "baking_tiers",
                        }
                        .to_string()
                    })
                });
                let scene_id = entry
                    .model_id
                    .as_ref()
                    .and_then(|id| self.model_scene_ids.get(id).copied());
                let is_pack = entry.is_pack
                    || entry.model_id.as_deref().is_some_and(
                        crate::engine3d::assets::bundled_environment_models::is_model_pack_id,
                    );
                crate::engine3d::ipc::ModelInfo {
                    path: path.clone(),
                    name: entry.name.clone(),
                    category: entry.category.clone(),
                    model_id: entry.model_id.clone(),
                    asset: entry.raiasset_path.clone(),
                    state,
                    scene_id,
                    available_in_scene: scene_id.is_none_or(|id| id == active_scene_id),
                    is_pack,
                    pack_parts: entry.pack_parts.clone(),
                    pack_model_id: entry.pack_model_id.clone(),
                }
            })
            .collect();
        // El flag global sale en el mismo snapshot que la lista: el editor
        // bloquea el selector con un único valor autoritativo.
        let texture_work_busy = self.texture_work_busy();
        let texture_work_pending = self.texture_work_pending();
        self.texture_work_last_busy = texture_work_busy;
        send_event(&EngineEvent::ModelsList {
            models,
            texture_work_busy,
            texture_work_pending,
        });
    }

    /// «Cargar desde otra escena» / «Globalizar»: referencia por `model_id` sin
    /// reimportar. Valida el `.raiasset` registrado y encola la carga GPU desde
    /// disco (sin re-bake ni reimportación del GLB fuente).
    pub fn warm_scene_model(&mut self, model_id: &str) {
        let Some(entry) = self.imported_model_registry.get(model_id).cloned() else {
            let message = format!("Modelo no registrado en recursos: {model_id}");
            log::warn!("[model] {message}");
            send_event(&EngineEvent::Error { message });
            return;
        };
        let is_character = entry.category.as_deref() == Some("character");
        if !entry.raiasset_path.is_file() {
            let message = format!(
                "Archivo .raiasset no encontrado: {}",
                entry.raiasset_path.display()
            );
            log::error!("[model] {message}");
            send_event(&EngineEvent::Error { message });
            return;
        }
        self.enqueue_gpu_from_raiasset_in_background(
            &entry.model_id,
            &entry.raiasset_path,
            &entry.name,
            is_character,
        );
        self.send_models_list();
    }

    /// Spawns every part of a bundled model pack as a separate entity.
    /// Parts are laid out in a grid so they don't overlap.
    pub fn spawn_model_pack(&mut self, model_id: &str, origin: [f32; 3]) {
        #[derive(serde::Deserialize)]
        struct PackPart {
            file: String,
            #[serde(default)]
            name: Option<String>,
        }
        #[derive(serde::Deserialize)]
        struct PackManifest {
            #[serde(default)]
            parts: Vec<PackPart>,
        }

        let manifest_path = if let Some(path) =
            crate::engine3d::assets::bundled_environment_models::pack_manifest_path(model_id)
        {
            path
        } else if let Some(entry) = self
            .model_store
            .values()
            .find(|e| e.model_id.as_deref() == Some(model_id))
        {
            entry
                .raiasset_path
                .as_ref()
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_file())
                .unwrap_or_default()
        } else {
            std::path::PathBuf::new()
        };
        if !manifest_path.is_file() {
            let message = format!("Pack de modelos no encontrado: {model_id}");
            log::warn!("[model-pack] {message}");
            send_event(&EngineEvent::Error { message });
            return;
        }
        let bytes = match std::fs::read(&manifest_path) {
            Ok(bytes) => bytes,
            Err(err) => {
                let message = format!("No se pudo leer pack {model_id}: {err}");
                log::error!("[model-pack] {message}");
                send_event(&EngineEvent::Error { message });
                return;
            }
        };
        // Untrusted-ish data: cap size to avoid accidental huge reads.
        if bytes.len() > 2 * 1024 * 1024 {
            let message = format!("Manifest de pack demasiado grande: {model_id}");
            log::error!("[model-pack] {message}");
            send_event(&EngineEvent::Error { message });
            return;
        }
        let manifest: PackManifest = match serde_json::from_slice(&bytes) {
            Ok(manifest) => manifest,
            Err(err) => {
                let message = format!("Manifest de pack inválido {model_id}: {err}");
                log::error!("[model-pack] {message}");
                send_event(&EngineEvent::Error { message });
                return;
            }
        };
        if manifest.parts.is_empty() {
            let message = format!("Pack vacío: {model_id}");
            log::warn!("[model-pack] {message}");
            send_event(&EngineEvent::Error { message });
            return;
        }
        let base_dir = manifest_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));
        let count = manifest.parts.len();
        let cols = ((count as f32).sqrt().ceil() as usize).max(1);
        let spacing = 3.0_f32;
        let mut spawned = 0usize;
        let mut failed = 0usize;
        for (index, part) in manifest.parts.iter().enumerate() {
            // Treat file name as untrusted: reject path traversal / separators.
            if part.file.is_empty()
                || part.file.contains("..")
                || part.file.contains('/')
                || part.file.contains('\\')
            {
                failed += 1;
                continue;
            }
            let path = base_dir.join(&part.file);
            if !path.is_file() {
                failed += 1;
                continue;
            }
            let col = (index % cols) as f32;
            let row = (index / cols) as f32;
            let pos = [
                origin[0] + col * spacing,
                origin[1],
                origin[2] + row * spacing,
            ];
            let name = part
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| part.file.clone());
            let path_str = path.to_string_lossy().into_owned();
            match self.spawn_cached_model_from_save(
                &path_str,
                pos,
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                Some(&name),
                Some("environment".to_string()),
                None,
                false,
                "static",
                None,
                true,
            ) {
                Ok(_) => spawned += 1,
                Err(err) => {
                    failed += 1;
                    log::warn!(
                        "[model-pack] no se pudo crear '{}' ({model_id}): {err}",
                        part.file
                    );
                }
            }
        }
        log::info!("[model-pack] {model_id}: {spawned} creados, {failed} fallidos");
    }
}
