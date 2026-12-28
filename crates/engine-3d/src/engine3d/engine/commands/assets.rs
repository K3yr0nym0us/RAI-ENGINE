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
            EngineCommand::Only3d(EngineCommand3dOnly::LoadModelAsset {
                path,
                name,
                category,
                groups,
            }) => {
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
            EngineCommand::Only3d(EngineCommand3dOnly::AnalyzeModelAsset {
                path,
                name,
                category,
            }) => {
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
            EngineCommand::Only3d(EngineCommand3dOnly::RemoveModelAsset { path }) => {
                if let Some(removed) = self.remove_model_from_library(&path) {
                    send_event(&EngineEvent::ModelAssetRemoved {
                        path: removed.clone(),
                    });
                    log::info!("[model] eliminado de recursos: {}", removed);
                    // El editor nativo y el renderer reconstruyen sus listas desde el
                    // motor: el evento de borrado lleva la clave canónica (`model_id`)
                    // y la fila puede estar listada con la ruta fuente.
                    self.send_models_list();
                } else {
                    log::warn!("[model] intento de eliminar modelo inexistente: {}", path);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::GetModelsList) => {
                self.send_models_list();
            }
            EngineCommand::Only3d(EngineCommand3dOnly::RenderModelThumbnail {
                model_id,
                size,
                request_id,
            }) => {
                // Solo encola: el render ocurre en `render_into` con presupuesto
                // por frame, para no bloquear el hilo del motor.
                self.queue_model_thumbnail(model_id, size, request_id);
            }
            EngineCommand::Only3d(EngineCommand3dOnly::GlobalizeModel { path }) => {
                // Globalizar también carga GPU on demand y reemite `models_list`.
                self.globalize_model_asset(&path);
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
            EngineCommand::Common(EngineCommandCommon::LoadSprite { path, name }) => {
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
                                self.sprite_store.insert(path.clone(), (name.clone(), w, h));
                                send_event(&EngineEvent::SpriteLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveSprite { path }) => {
                if self.sprite_store.remove(&path).is_some() {
                    send_event(&EngineEvent::SpriteRemoved { path: path.clone() });
                    log::info!("[sprite] eliminado: {}", path);
                } else {
                    log::warn!("[sprite] intento de eliminar sprite inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetSpritesList) => {
                let sprites: Vec<crate::engine3d::ipc::SpriteInfo> = self
                    .sprite_store
                    .iter()
                    .map(
                        |(path, &(ref name, w, h))| crate::engine3d::ipc::SpriteInfo {
                            path: path.clone(),
                            name: name.clone(),
                            width: w,
                            height: h,
                        },
                    )
                    .collect();
                send_event(&EngineEvent::SpritesList { sprites });
            }
            EngineCommand::Common(EngineCommandCommon::LoadSound { path, name }) => {
                self.sound_store.insert(path.clone(), name.clone());
                send_event(&EngineEvent::SoundLoaded {
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSound { path }) => {
                self.game_menu.forget_sound(&path);
                if self.sound_store.remove(&path).is_some() {
                    send_event(&EngineEvent::SoundRemoved { path: path.clone() });
                    log::info!("[sound] eliminado: {}", path);
                } else {
                    log::warn!("[sound] intento de eliminar sonido inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetMenuSound { sound, path }) => {
                self.set_menu_sound(&sound, path.as_deref());
            }
            EngineCommand::Common(EngineCommandCommon::PreviewMenuSound { sound }) => {
                self.preview_menu_sound(&sound);
            }
            EngineCommand::Common(EngineCommandCommon::GetSoundsList) => {
                let sounds: Vec<crate::engine3d::ipc::SoundInfo> = self
                    .sound_store
                    .iter()
                    .map(|(path, name)| crate::engine3d::ipc::SoundInfo {
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::SoundsList { sounds });
            }
            EngineCommand::Common(EngineCommandCommon::LoadFont { path, name }) => {
                let loaded = crate::text::validate_font_file(&path)
                    .and_then(|()| self.i18n.ensure_font(&path, &name).map(|_| ()));
                match loaded {
                    Ok(()) => {
                        self.font_store.insert(path.clone(), name.clone());
                        self.interaction_prompt_cache.clear();
                        self.interaction_prompt_glyph_instances.clear();
                        self.rebuild_player_ui_overlay();
                        send_event(&EngineEvent::FontLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveFont { path }) => {
                if self.font_store.remove(&path).is_some() {
                    let _ = self.i18n.remove_font(&path);
                    self.interaction_prompt_cache.clear();
                    self.interaction_prompt_glyph_instances.clear();
                    self.rebuild_player_ui_overlay();
                    send_event(&EngineEvent::FontRemoved { path: path.clone() });
                    log::info!("[font] eliminada: {}", path);
                } else {
                    log::warn!("[font] intento de eliminar fuente inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetFontsList) => {
                let fonts: Vec<crate::engine3d::ipc::FontInfo> = self
                    .font_store
                    .iter()
                    .map(|(path, name)| crate::engine3d::ipc::FontInfo {
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::FontsList { fonts });
            }
            EngineCommand::Common(EngineCommandCommon::LoadHudImage { path, name }) => {
                match crate::engine3d::hud_image_asset::validate_hud_image_file(&path) {
                    Ok((width_px, height_px)) => {
                        self.hud_image_store.insert(
                            path.clone(),
                            crate::engine3d::hud_image_asset::HudImageAssetMeta {
                                name: name.clone(),
                                width_px,
                                height_px,
                            },
                        );
                        send_event(&EngineEvent::HudImageLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveHudImage { path }) => {
                if self.hud_image_store.remove(&path).is_some() {
                    send_event(&EngineEvent::HudImageRemoved { path: path.clone() });
                    log::info!("[hud-image] eliminada: {}", path);
                } else {
                    log::warn!(
                        "[hud-image] intento de eliminar imagen inexistente: {}",
                        path
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetHudImagesList) => {
                let images: Vec<crate::engine3d::ipc::HudImageInfo> = self
                    .hud_image_store
                    .iter()
                    .map(|(path, meta)| crate::engine3d::ipc::HudImageInfo {
                        path: path.clone(),
                        name: meta.name.clone(),
                        width: meta.width_px,
                        height: meta.height_px,
                    })
                    .collect();
                send_event(&EngineEvent::HudImagesList { images });
            }
            EngineCommand::Common(EngineCommandCommon::LoadBackgroundAsset { path, name }) => {
                self.background_store.insert(path.clone(), name.clone());
                send_event(&EngineEvent::BackgroundAssetLoaded {
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveBackgroundAsset { path }) => {
                if self.background_store.remove(&path).is_some() {
                    send_event(&EngineEvent::BackgroundAssetRemoved { path: path.clone() });
                    log::info!("[background] eliminado: {}", path);
                } else {
                    log::warn!(
                        "[background] intento de eliminar fondo inexistente: {}",
                        path
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetBackgroundsList) => {
                let backgrounds: Vec<crate::engine3d::ipc::BackgroundInfo> = self
                    .background_store
                    .iter()
                    .map(|(path, name)| crate::engine3d::ipc::BackgroundInfo {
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
                crate::engine3d::ipc::ModelInfo {
                    path: path.clone(),
                    name: entry.name.clone(),
                    category: entry.category.clone(),
                    model_id: entry.model_id.clone(),
                    asset: entry.raiasset_path.clone(),
                    state,
                    scene_id,
                    available_in_scene: scene_id.is_none_or(|id| id == active_scene_id),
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
}
