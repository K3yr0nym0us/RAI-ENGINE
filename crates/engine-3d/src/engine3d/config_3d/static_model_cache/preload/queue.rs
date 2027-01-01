use super::super::*;

impl State {
    /// Identidad estable para emparejar colas: `model_id` cuando la ruta
    /// (fuente, alias o id) pertenece a un modelo importado; si no, la ruta
    /// normalizada. Evita que una carga pedida por ruta fuente no se reintente
    /// cuando la precarga termina con la clave `model_…`.
    pub fn model_queue_identity(&self, path: &str) -> String {
        let key = self.model_path_key(path);
        self.imported_model_registry
            .model_id_for_path(&key)
            .unwrap_or(key)
    }

    pub fn queue_entity_model_replace_if_preloading(
        &mut self,
        id: EntityId,
        path: &str,
        _is_play_character: bool,
    ) -> bool {
        let key = self.model_queue_identity(path);
        if !self.model_preload_inflight.contains(&key) {
            return false;
        }
        self.pending_entity_model_replaces
            .push(PendingEntityModelReplace {
                id,
                path: path.to_string(),
            });
        true
    }

    pub fn flush_pending_entity_model_replaces_for_path(&mut self, path: &str) {
        let key = self.model_queue_identity(path);
        let pending: Vec<_> = std::mem::take(&mut self.pending_entity_model_replaces);
        let (for_path, rest): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .partition(|req| self.model_queue_identity(&req.path) == key);
        self.pending_entity_model_replaces = rest;
        for req in for_path {
            self.replace_entity_model(req.id, &req.path);
        }
    }

    /// Descarta los `replace_entity_model` en cola de un modelo que falló:
    /// nunca deben quedarse esperando una precarga que ya no va a terminar.
    pub fn drop_pending_entity_model_replaces_for_path(&mut self, path: &str) {
        let key = self.model_queue_identity(path);
        let pending: Vec<_> = std::mem::take(&mut self.pending_entity_model_replaces);
        self.pending_entity_model_replaces = pending
            .into_iter()
            .filter(|req| self.model_queue_identity(&req.path) != key)
            .collect();
    }

    pub fn queue_load_model_if_preloading(
        &mut self,
        path: &str,
        entity_category: Option<&str>,
        single_instance: bool,
        kind: &str,
    ) -> bool {
        let key = self.model_queue_identity(path);
        if !self.model_preload_inflight.contains(&key) {
            return false;
        }
        self.queue_load_model(path, entity_category, single_instance, kind);
        true
    }

    /// Encola `load_model`/`load_model_single` para reintentarlo cuando termine
    /// la precarga (sin esperar en el hilo del motor).
    pub fn queue_load_model(
        &mut self,
        path: &str,
        entity_category: Option<&str>,
        single_instance: bool,
        kind: &str,
    ) {
        self.pending_load_models.push(PendingLoadModel {
            path: path.to_string(),
            entity_category: entity_category.map(str::to_owned),
            single_instance,
            kind: kind.to_string(),
        });
    }

    pub fn drop_pending_load_models_for_path(&mut self, path: &str) {
        let key = self.model_queue_identity(path);
        let pending: Vec<_> = std::mem::take(&mut self.pending_load_models);
        self.pending_load_models = pending
            .into_iter()
            .filter(|req| self.model_queue_identity(&req.path) != key)
            .collect();
    }

    pub fn flush_pending_load_models_for_path(&mut self, path: &str) {
        let key = self.model_queue_identity(path);
        let pending: Vec<_> = std::mem::take(&mut self.pending_load_models);
        let (ready, still_pending): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .partition(|req| self.model_queue_identity(&req.path) == key);
        self.pending_load_models = still_pending;
        for req in ready {
            let category = req.entity_category.as_deref();
            if req.single_instance {
                self.load_model_single(&req.path, category, &req.kind);
            } else {
                self.load_model(&req.path, category, &req.kind);
            }
        }
    }

    /// Intenta dejar el modelo en la caché GPU **sin** esperar en el hilo del
    /// motor. `Pending` = importación/precarga en curso: el llamador debe
    /// encolar su trabajo y el flush de la precarga lo reintentará.
    pub fn try_ensure_static_model_cached(
        &mut self,
        path: &str,
    ) -> Result<StaticModelCacheOutcome, String> {
        // Un `model_id` estable de entorno bundled (`env_…`) se resuelve a su
        // `model_id` de pipeline normal para reutilizar la misma caché/registro.
        let env_request = if path.starts_with("env_") {
            crate::engine3d::assets::bundled_environment_models::bundled_environment_import_for_request(
                path,
            )
        } else {
            None
        };
        let canonical_env_id = env_request.as_ref().map(|env| env.model_id.clone());
        let path = canonical_env_id.as_deref().unwrap_or(path);
        let cache_key = self.model_cache_key(path);
        if self.static_model_cache.contains_key(&cache_key) {
            return Ok(StaticModelCacheOutcome::Ready);
        }

        let ready_entry = if path.starts_with("model_") {
            self.imported_model_registry.get(path).cloned()
        } else {
            let source_key = self.model_path_key(path);
            self.imported_model_registry
                .get_by_source_path(&source_key)
                .cloned()
                .or_else(|| {
                    if cache_key.starts_with("model_") {
                        self.imported_model_registry.get(&cache_key).cloned()
                    } else {
                        None
                    }
                })
        };

        if let Some(entry) = ready_entry.filter(|e| e.state.is_usable()) {
            let is_character = entry.category.as_deref() == Some("character");
            let model_id = entry.model_id.clone();
            let raiasset_path = entry.raiasset_path.clone();
            let entry_name = entry.name.clone();
            if !raiasset_path.is_file() {
                return Err(format!(
                    "Archivo .raiasset no encontrado: {}",
                    raiasset_path.display()
                ));
            }
            self.enqueue_gpu_from_raiasset_in_background(
                &model_id,
                &raiasset_path,
                &entry_name,
                is_character,
            );
            let readiness = model_cache_readiness(
                self.static_model_cache.contains_key(&model_id),
                self.model_preload_inflight.contains(&model_id),
                self.model_preload_gpu_queue
                    .iter()
                    .any(|p| p.path == model_id),
            );
            return match readiness {
                ModelCacheReadiness::Ready => {
                    self.finish_static_model_cache_side_assets(path, &model_id, is_character);
                    Ok(StaticModelCacheOutcome::Ready)
                }
                ModelCacheReadiness::Enqueue => {
                    log::debug!(
                        "[model-preload] «{model_id}» aún subiendo a GPU: la carga se reintenta al terminar"
                    );
                    Ok(StaticModelCacheOutcome::Pending)
                }
                ModelCacheReadiness::Unavailable => Err(format!(
                    "No se pudo iniciar carga GPU desde .raiasset: {model_id}"
                )),
            };
        }

        // La entrada importada todavía no está `Ready`: importación en curso.
        let identity = self.model_queue_identity(path);
        let readiness = model_cache_readiness(
            false,
            self.model_preload_inflight.contains(&cache_key)
                || self.model_preload_inflight.contains(&identity),
            self.model_preload_gpu_queue
                .iter()
                .any(|p| p.path == cache_key || p.path == identity),
        );
        match readiness {
            ModelCacheReadiness::Enqueue => {
                let display_name = self.model_display_label(path);
                log::debug!(
                    "[model-preload] importación de «{display_name}» en curso: carga encolada sin bloquear"
                );
                // Los llamadores sondean por frame mientras dura la importación:
                // el aviso se emite una vez por intento, no en cada sondeo.
                if self
                    .imported_model_registry
                    .mark_import_progress_notified(&identity)
                {
                    send_load_progress(
                        &format!("Importando «{display_name}»: aparecerá al terminar…"),
                        None,
                        None,
                    );
                }
                Ok(StaticModelCacheOutcome::Pending)
            }
            ModelCacheReadiness::Ready | ModelCacheReadiness::Unavailable => {
                let env_request = env_request.or_else(|| {
                    crate::engine3d::assets::bundled_environment_models::bundled_environment_import_for_request(
                        path,
                    )
                });
                if let Some(env) = env_request {
                    // Modelo de entorno bundled sin `.raiasset` en caché: bake
                    // asíncrono por el pipeline normal; la petición queda Pending.
                    self.start_imported_model_pipeline(
                        &env.source_path,
                        env.name,
                        Some(env.category),
                    );
                    if !self.model_preload_inflight.contains(&env.model_id) {
                        return Err(format!(
                            "No se pudo iniciar la importación del modelo «{}».",
                            env.name
                        ));
                    }
                    let display_name = self.model_display_label(path);
                    let identity = self.model_queue_identity(path);
                    log::debug!(
                        "[model-preload] «{display_name}»: importación de entorno bundled iniciada en segundo plano -> {}",
                        env.raiasset_path.display()
                    );
                    if self
                        .imported_model_registry
                        .mark_import_progress_notified(&identity)
                    {
                        send_load_progress(
                            &format!("Importando «{display_name}»: aparecerá al terminar…"),
                            None,
                            None,
                        );
                    }
                    return Ok(StaticModelCacheOutcome::Pending);
                }
                Err(format!(
                    "Modelo «{}» no importado (requiere .raiasset). Importa el GLB/GLTF en Recursos.",
                    self.model_display_label(path)
                ))
            }
        }
    }

    /// Assets laterales (variante jugador / skinning) tras dejar la malla en GPU.
    fn finish_static_model_cache_side_assets(
        &mut self,
        path: &str,
        model_id: &str,
        is_character: bool,
    ) {
        if is_character {
            self.ensure_play_character_model_assets_cached(model_id);
        } else if self.model_needs_skinned_bind(path) {
            self.ensure_model_anim_assets_from_raiasset(model_id, false);
        }
    }

    /// Camino bloqueante (último recurso para llamadores que necesitan la malla
    /// ya: restaurar el proyecto, worldgen, spawn inmediato). Los flujos
    /// interactivos usan [`Self::try_ensure_static_model_cached`] y encolan.
    pub fn ensure_static_model_cached(&mut self, path: &str) -> Result<(), String> {
        let cache_key = self.model_cache_key(path);
        match self.try_ensure_static_model_cached(path)? {
            StaticModelCacheOutcome::Ready => Ok(()),
            StaticModelCacheOutcome::Pending => {
                self.wait_for_static_model_cache(&cache_key)?;
                if let Some(entry) = self.imported_model_registry.get(&cache_key).cloned() {
                    let is_character = entry.category.as_deref() == Some("character");
                    self.finish_static_model_cache_side_assets(path, &cache_key, is_character);
                }
                Ok(())
            }
        }
    }
}
