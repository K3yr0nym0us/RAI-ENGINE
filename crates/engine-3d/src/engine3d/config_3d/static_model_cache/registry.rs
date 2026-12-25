//! Registro de modelos, etiquetas y assets de animación.

use super::*;

impl State {
    pub fn emit_model_asset_load_failed(&mut self, path: &str, message: String) {
        let key = self.model_path_key(path);
        self.release_model_preload_inflight(&key);
        if path.starts_with("model_")
            && let Some(entry) = self.imported_model_registry.get(path)
        {
            let source_key = self.model_path_key(&entry.source_path);
            self.model_store.remove(&source_key);
        }
        self.model_store.remove(&key);
        self.model_preload_gpu_queue.retain(|p| p.path != key);
        self.drop_pending_load_models_for_path(&key);
        self.drop_pending_entity_model_replaces_for_path(&key);
        self.drop_pending_play_character_swap("falló la carga del modelo");
        log::error!("error cargando modelo {key}: {message}");
        let model_id = self.imported_model_registry.model_id_for_path(&key);
        if let Some(ref id) = model_id {
            self.imported_model_registry
                .set_state(id, rai_engine_core::assets::AssetState::Failed);
        }
        // Un fallo de carga no puede dejar trabajo de texturas colgado del modelo
        // (bake, subida GPU o repack): se drena y el selector se libera.
        self.drain_texture_work_for_model(&key);
        if let Some(ref id) = model_id {
            self.drain_texture_work_for_model(id);
        }
        send_event(&EngineEvent::ModelAssetLoadFailed {
            path: key,
            message: message.clone(),
            model_id,
        });
        send_event(&EngineEvent::Error { message });
    }

    pub fn model_path_key(&self, path: &str) -> String {
        normalize_model_path(path)
    }

    /// Clave de caché GPU: `model_id` si el asset importado está listo; si no, ruta fuente.
    pub fn model_cache_key(&self, path: &str) -> String {
        if path.starts_with("model_") {
            return path.to_string();
        }
        let source_key = self.model_path_key(path);
        if let Some(id) = self.imported_model_registry.model_id_for_path(&source_key)
            && self
                .imported_model_registry
                .get(&id)
                .is_some_and(|e| e.state.is_usable())
        {
            return id;
        }
        source_key
    }

    /// `model_assets` se indexa por [`Self::model_asset_cache_key`], no por la ruta visual del proyecto.
    pub fn get_model_asset(
        &self,
        path: &str,
    ) -> Option<std::sync::Arc<crate::engine3d::config_3d::model_asset::ModelAsset>> {
        self.model_assets.get(&self.model_cache_key(path)).cloned()
    }

    pub fn get_model_asset_for_entity(
        &self,
        path: &str,
        entity_id: crate::engine3d::ecs::EntityId,
    ) -> Option<std::sync::Arc<crate::engine3d::config_3d::model_asset::ModelAsset>> {
        let base = self.model_cache_key(path);
        let normalize = if self.play_character_entity == Some(entity_id) {
            Some(crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_BODY_HEIGHT)
        } else {
            None
        };
        let key = model_asset_cache_key(&base, normalize);
        // Mismo fallback que `prepare_model_animation_upload`: si solo está
        // la clave base (sin variante), el asset es el mismo.
        self.model_assets
            .get(&key)
            .or_else(|| {
                if key != base {
                    self.model_assets.get(&base)
                } else {
                    None
                }
            })
            .cloned()
    }

    /// Nombre corto del recurso (alias del proyecto) o nombre de archivo.
    pub fn model_display_label(&self, path: &str) -> String {
        self.model_store_display_name(path)
    }

    pub fn model_store_display_name(&self, path: &str) -> String {
        if path.starts_with("model_")
            && let Some(entry) = self.imported_model_registry.get(path)
        {
            return entry.name.clone();
        }
        let key = self.model_path_key(path);
        self.model_store
            .get(&key)
            .map(|e| e.name.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path)
                    .to_string()
            })
    }

    pub fn model_needs_skinned_bind(&self, path: &str) -> bool {
        let key = self.model_cache_key(path);
        self.model_assets
            .get(&key)
            .is_some_and(|a| !a.parts.is_empty())
    }

    /// `true` si el modelo debe dibujarse con skinning (todas sus piezas): el
    /// `ModelAsset` ya está en memoria o el `.raiasset` importado se horneó con
    /// mallas skinned (`HAS_SKINNED`).
    pub fn model_uses_skinned_render(&self, path: &str) -> bool {
        if self.model_needs_skinned_bind(path) {
            return true;
        }
        let key = self.model_cache_key(path);
        self.imported_model_registry.get(&key).is_some_and(|entry| {
            entry.state.is_usable()
                && crate::engine3d::assets::load::raiasset_has_skinned(
                    &entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()),
                )
        })
    }

    pub fn register_model_asset(&mut self, path: &str, name: &str, category: Option<&str>) {
        self.start_imported_model_pipeline(path, name, category);
    }

    pub fn model_library_path_for(&self, path: &str) -> String {
        if path.starts_with("model_") {
            self.imported_model_registry
                .get(path)
                .map(|e| e.source_path.clone())
                .unwrap_or_else(|| path.to_string())
        } else {
            self.model_path_key(path)
        }
    }

    /// Registra `ModelAsset` skinned bajo la clave canónica y, si aplica, `::play_character`.
    pub fn register_model_anim_assets(
        &mut self,
        canonical_path: &str,
        anim_asset: Arc<model_asset::ModelAsset>,
        warm_play_character: bool,
    ) {
        self.model_assets
            .insert(canonical_path.to_string(), Arc::clone(&anim_asset));
        if warm_play_character {
            let play_key = play_character_cache_key(canonical_path);
            self.model_assets.insert(play_key, anim_asset);
        }
    }

    /// `.raiasset` path for a retarget source key when the imported model is
    /// registered and usable; used to warm source-only clips asynchronously
    /// on restore without blocking the engine thread.
    pub fn retarget_source_raiasset_path(&self, source_key: &str) -> Option<std::path::PathBuf> {
        let key = self.model_cache_key(source_key);
        let entry = self
            .imported_model_registry
            .get(&key)
            .or_else(|| self.imported_model_registry.get(source_key))
            .or_else(|| self.imported_model_registry.get_by_source_path(&key))?;
        if !entry.state.is_usable() {
            return None;
        }
        let path = entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension());
        path.is_file().then_some(path)
    }

    /// Tras cargar `.raiasset`, asegura `ModelAsset` skinned en `model_assets`.
    pub fn ensure_model_anim_assets_from_raiasset(
        &mut self,
        model_id: &str,
        warm_play_character: bool,
    ) -> bool {
        let play_key = warm_play_character.then(|| play_character_cache_key(model_id));
        if let Some(ref pk) = play_key {
            if self.model_assets.contains_key(pk) {
                return true;
            }
        } else if self.model_assets.contains_key(model_id) {
            return true;
        }
        if let Some(base) = self.model_assets.get(model_id).cloned() {
            if let Some(pk) = play_key {
                self.model_assets.insert(pk, base);
            }
            return true;
        }
        let Some(entry) = self.imported_model_registry.get(model_id) else {
            return false;
        };
        if !entry.state.is_usable() {
            return false;
        }
        // Un asset sin chunks skinned no puede aportar `ModelAsset`: se decide con
        // la cabecera (128 B) en vez de releer el asset entero en cada llamada.
        // El jugador por defecto (bake estático) llegaba a abrirse tres veces
        // seguidas por esta ruta.
        let raiasset_path = entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension());
        if !crate::engine3d::assets::load::raiasset_has_skinned(&raiasset_path) {
            return false;
        }
        let loaded = match crate::engine3d::assets::load::load_raiasset_cpu(&raiasset_path) {
            Ok(loaded) => loaded,
            Err(error) => {
                log::error!(
                    "[assets] no se pudo leer el .raiasset para animación «{model_id}» ({}): {error}",
                    raiasset_path.display()
                );
                self.imported_model_registry
                    .set_state(model_id, rai_engine_core::assets::AssetState::Failed);
                return false;
            }
        };
        let Some(asset) = loaded.anim_asset else {
            return false;
        };
        self.register_model_anim_assets(model_id, asset, warm_play_character);
        true
    }

    /// Tras cargar `.raiasset`, el jugador enlaza skinning con clave `model_id::play_character`.
    pub fn ensure_play_character_model_assets_cached(&mut self, model_id: &str) -> bool {
        self.ensure_model_anim_assets_from_raiasset(model_id, true)
    }
}
