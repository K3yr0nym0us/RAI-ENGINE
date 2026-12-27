use super::*;
use std::collections::HashMap;
use std::sync::Arc;

impl State {
    /// Asset ya en `model_assets` para una clave de fuente de retarget, sin
    /// tocar disco. Si el modelo es un personaje jugable, la variante
    /// renderizada es `::play_character` (normalizada a ~1.7 m); se prefiere
    /// esa variante para que la fuente del retarget comparta el mismo espacio
    /// normalizado/enderezado que se ve en pantalla, y solo se cae a la clave
    /// base cuando la variante de jugador no está cacheada.
    pub fn cached_retarget_source_asset(&self, source_key: &str) -> Option<Arc<ModelAsset>> {
        use crate::engine3d::config_3d::static_model_cache::{
            play_character_base_key, play_character_cache_key,
        };
        let key = self.model_cache_key(source_key);
        let base = play_character_base_key(&key).unwrap_or(&key);
        let play_key = play_character_cache_key(base);
        if let Some(asset) = self.model_assets.get(&play_key) {
            return Some(Arc::clone(asset));
        }
        self.model_assets.get(&key).map(Arc::clone)
    }

    /// Spawns non-blocking CPU `.raiasset` loads for every retarget source of
    /// `state` that is not yet in `model_assets` (restore path: the source
    /// entity may no longer exist, only its durable model key). Results land
    /// in `model_assets` and `poll_retarget_source_loads` triggers
    /// `model_clips_ready` re-emission.
    pub(super) fn request_retarget_sources_warmup(&mut self, state: &EntityRetarget) {
        for source_key in retarget_sources_to_warmup(state) {
            if self.cached_retarget_source_asset(&source_key).is_some() {
                continue;
            }
            let key = self.model_cache_key(&source_key);
            if self.retarget_source_loads_inflight.contains(&key) {
                continue;
            }
            let Some(path) = self.retarget_source_raiasset_path(&key) else {
                continue;
            };
            let tx = self.retarget_source_load_tx.clone();
            self.retarget_source_loads_inflight.insert(key.clone());
            if spawn_retarget_source_load(tx, key.clone(), path).is_err() {
                self.retarget_source_loads_inflight.remove(&key);
            }
        }
    }

    /// Drains finished async retarget-source loads (non-blocking), registers
    /// the loaded assets and refreshes bindings/clip lists that reference
    /// them (`model_clips_ready` includes source-only clips again).
    pub fn poll_retarget_source_loads(&mut self) -> bool {
        let mut arrived: Vec<RetargetSourceLoadResult> = Vec::new();
        while let Ok(result) = self.retarget_source_load_rx.try_recv() {
            arrived.push(result);
        }
        if arrived.is_empty() {
            return false;
        }
        let mut changed = false;
        for result in arrived {
            self.retarget_source_loads_inflight.remove(&result.key);
            if let Some(asset) = result.asset {
                self.model_assets.insert(result.key, Arc::clone(&asset));
                changed = true;
            }
        }
        if !changed {
            return false;
        }
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        let mut any_refreshed = false;
        for id in ids {
            if self
                .model_animation_bindings
                .get(&id)
                .is_some_and(ModelAnimationBinding::has_retarget)
                && self.resolve_binding_retarget_source(id)
            {
                self.resend_model_clips_ready(id);
                any_refreshed = true;
            }
        }
        any_refreshed
    }

    /// Como [`Self::cached_retarget_source_asset`] pero, si falta y la clave
    /// es un `model_id` del registro, intenta calentar el `ModelAsset`
    /// skinned desde su `.raiasset` importado (misma ruta que usa la carga
    /// de entidades). Es la resolución puntual de comandos/play; el tick no
    /// la usa.
    pub fn resolve_retarget_source_asset(
        &mut self,
        source_key: &str,
        allow_disk: bool,
    ) -> Option<Arc<ModelAsset>> {
        if let Some(asset) = self.cached_retarget_source_asset(source_key) {
            return Some(asset);
        }
        if allow_disk {
            let key = self.model_cache_key(source_key);
            if self.ensure_model_anim_assets_from_raiasset(&key, false)
                && let Some(asset) = self.cached_retarget_source_asset(&key)
            {
                return Some(asset);
            }
        }
        None
    }

    /// Refresca la caché `Arc` de cada fuente de retarget del binding desde
    /// su `source_model_id` cuando difiere de la entrada viva de
    /// `model_assets` (asset recargado o cargado después que el binding).
    /// Devuelve `true` si cambió la caché. Sin disco: para el tick.
    pub fn resolve_binding_retarget_source(&mut self, id: EntityId) -> bool {
        let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
            return false;
        };
        let mut keys: Vec<String> = binding
            .retarget_source_model_ids()
            .map(str::to_string)
            .collect();
        keys.sort();
        keys.dedup();
        let mut updates: Vec<(String, Arc<ModelAsset>)> = Vec::new();
        for key in keys {
            let Some(current) = self.cached_retarget_source_asset(&key) else {
                continue;
            };
            let stale = binding.retarget_model_wide.as_ref().is_some_and(|wide| {
                wide.source_model_id == key
                    && wide
                        .source_asset
                        .as_ref()
                        .is_none_or(|asset| !Arc::ptr_eq(asset, &current))
            }) || binding.retarget_clips.iter().any(|entry| {
                entry.source_model_id == key
                    && entry
                        .source_asset
                        .as_ref()
                        .is_none_or(|asset| !Arc::ptr_eq(asset, &current))
            });
            if stale {
                updates.push((key, current));
            }
        }
        if updates.is_empty() {
            return false;
        }
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            for (key, asset) in updates {
                if let Some(wide) = binding
                    .retarget_model_wide
                    .as_mut()
                    .filter(|wide| wide.source_model_id == key)
                {
                    wide.source_asset = Some(Arc::clone(&asset));
                }
                for entry in binding
                    .retarget_clips
                    .iter_mut()
                    .filter(|entry| entry.source_model_id == key)
                {
                    entry.source_asset = Some(Arc::clone(&asset));
                }
            }
        }
        true
    }

    /// Current retarget configuration of an entity (session map first, then
    /// the live binding as fallback).
    pub(super) fn current_entity_retarget(&self, id: EntityId) -> EntityRetarget {
        if let Some(state) = self.retarget_source_by_entity.get(&id) {
            return state.clone();
        }
        self.model_animation_bindings
            .get(&id)
            .map(ModelAnimationBinding::retarget_state)
            .unwrap_or_default()
    }

    /// Mirrors `state` into the live binding of `id` (if any), resolving
    /// every source key from `model_assets` plus an optional freshly
    /// resolved `(key, asset)` override from the validated command path.
    pub(super) fn apply_retarget_state_to_binding(
        &mut self,
        id: EntityId,
        state: &EntityRetarget,
        resolved: Option<(&str, Arc<ModelAsset>)>,
    ) {
        let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
            return;
        };
        let mut assets: HashMap<String, Arc<ModelAsset>> = HashMap::new();
        if let Some(wide) = &binding.retarget_model_wide
            && let Some(asset) = &wide.source_asset
        {
            assets.insert(wide.source_model_id.clone(), Arc::clone(asset));
        }
        for entry in &binding.retarget_clips {
            if let Some(asset) = &entry.source_asset {
                assets
                    .entry(entry.source_model_id.clone())
                    .or_insert_with(|| Arc::clone(asset));
            }
        }
        if let Some((key, asset)) = resolved {
            assets.insert(key.to_string(), asset);
        }
        let mut keys: Vec<String> = state.model_wide.iter().cloned().collect();
        keys.extend(
            state
                .clips
                .iter()
                .map(|entry| entry.source_model_id.clone()),
        );
        keys.sort();
        keys.dedup();
        for key in keys {
            if !assets.contains_key(&key)
                && let Some(asset) = self.cached_retarget_source_asset(&key)
            {
                assets.insert(key, asset);
            }
        }
        let retarget_model_wide = state
            .model_wide
            .as_ref()
            .map(|key| RetargetModelWideBinding {
                source_model_id: key.clone(),
                source_asset: assets.get(key).cloned(),
            });
        let retarget_clips = state
            .clips
            .iter()
            .map(|entry| RetargetClipBinding {
                clip: entry.clip.clone(),
                source_model_id: entry.source_model_id.clone(),
                source_asset: assets.get(&entry.source_model_id).cloned(),
            })
            .collect();
        if let Some(binding) = self.model_animation_bindings.get_mut(&id) {
            binding.retarget_model_wide = retarget_model_wide;
            binding.retarget_clips = retarget_clips;
        }
    }

    /// Fija/añade una fuente de retarget en una entidad (comando del editor
    /// y restore del proyecto). Cada envío con `retarget_clip = Some(clip)`
    /// añade (o actualiza por nombre) una entrada acumulada, preservando los
    /// envíos anteriores; `None` fija la fuente model-wide legacy. Con
    /// `validate = true` exige binding skinned y gate de retarget (camino
    /// del comando); el restore registra el estado completo sin fallar la
    /// carga si la fuente aún no está disponible.
    ///
    /// Errores del camino validado (códigos estables para el editor):
    /// `entity_not_found`, `target_not_skinned`, `source_unavailable`,
    /// `clip_not_found`, `incompatible_rigs`. No state is modified on error.
    pub fn set_entity_retarget_source(
        &mut self,
        id: EntityId,
        source_key: &str,
        retarget_clip: Option<&str>,
        validate: bool,
    ) -> Result<String, String> {
        let key = self.model_cache_key(source_key);
        // `None` (o vacío) = model-wide, solo compat legacy: el editor
        // siempre envía el nombre del clip confirmado.
        let retarget_clip = retarget_clip
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let mut resolved_asset: Option<Arc<ModelAsset>> = None;
        if validate {
            if self.world.get::<Transform>(id).is_none() {
                return Err("entity_not_found".to_string());
            }
            let Some(binding) = self.model_animation_bindings.get(&id).cloned() else {
                return Err("target_not_skinned".to_string());
            };
            let Some(source_asset) = self.resolve_retarget_source_asset(&key, true) else {
                return Err("source_unavailable".to_string());
            };
            validate_retarget_clip(&source_asset, retarget_clip.as_deref())?;
            let Some(target_asset) = self.get_model_asset_for_entity(&binding.asset_path, id)
            else {
                return Err("target_not_skinned".to_string());
            };
            if !can_retarget(&source_asset, &target_asset) {
                let diag = retarget_diagnostics(&source_asset, &target_asset);
                log::warn!(
                    "[retarget] rigs incompatibles para entidad {id}: {:?} (fuente {} huesos, target {} huesos, faltan origen {:?}, faltan destino {:?})",
                    diag.rejection_reason,
                    diag.source_missing_required.len(),
                    diag.target_missing_required.len(),
                    diag.source_missing_required,
                    diag.target_missing_required,
                );
                return Err("incompatible_rigs".to_string());
            }
            resolved_asset = Some(source_asset);
        }
        let mut state = self.current_entity_retarget(id);
        match retarget_clip.as_deref() {
            Some(clip) => state.upsert_clip(&key, clip),
            None => state.model_wide = Some(key.clone()),
        }
        self.retarget_source_by_entity.insert(id, state.clone());
        let resolved = resolved_asset.map(|asset| (key.as_str(), asset));
        self.apply_retarget_state_to_binding(id, &state, resolved);
        Ok(key)
    }

    /// Removes one retarget transfer (`clip_name = Some(clip)`) or every
    /// retarget transfer (`None`/empty) from `id`, updates session + live
    /// binding, and returns the removed source key (if any) for the IPC
    /// result. Re-emits `model_clips_ready` without the removed source-only
    /// clips.
    pub fn remove_entity_retarget_source(
        &mut self,
        id: EntityId,
        clip_name: Option<&str>,
    ) -> Result<Option<String>, String> {
        if self.world.get::<Transform>(id).is_none() {
            return Err("entity_not_found".to_string());
        }
        let clip_name = clip_name.map(str::trim).filter(|name| !name.is_empty());
        let mut state = self.entity_retarget_state(id);
        if state.is_empty()
            && !self.retarget_source_by_entity.contains_key(&id)
            && !self.model_animation_bindings.contains_key(&id)
        {
            return Ok(None);
        }
        let removed_source = state.remove_transfer(clip_name);
        if state.is_empty() {
            self.retarget_source_by_entity.remove(&id);
        } else {
            self.retarget_source_by_entity.insert(id, state.clone());
        }
        self.apply_retarget_state_to_binding(id, &state, None);
        let target_asset = self
            .model_animation_bindings
            .get(&id)
            .and_then(|binding| self.get_model_asset_for_entity(&binding.asset_path, id));
        match clip_name {
            Some(clip) => {
                // Drop a stale root-motion flag for the removed source-only clip
                // (target's own clip flags for homonyms are preserved).
                let target_has_clip = target_asset
                    .as_deref()
                    .is_some_and(|asset| asset.clips.iter().any(|c| c.name == clip));
                if !target_has_clip && let Some(by_name) = self.root_motion_by_clip.get_mut(&id) {
                    by_name.remove(clip);
                    if by_name.is_empty() {
                        self.root_motion_by_clip.remove(&id);
                    }
                }
                if !target_has_clip && self.model_clip_defaults.get(&id).is_some_and(|d| d == clip)
                {
                    self.model_clip_defaults.remove(&id);
                }
            }
            None => {
                // Removing every transfer: prune root-motion flags and default
                // clip that only belonged to removed source-only clips.
                if let Some(asset) = target_asset.as_deref() {
                    let target_names: std::collections::HashSet<&str> =
                        asset.clips.iter().map(|c| c.name.as_str()).collect();
                    if let Some(by_name) = self.root_motion_by_clip.get_mut(&id) {
                        by_name.retain(|name, _| target_names.contains(name.as_str()));
                        if by_name.is_empty() {
                            self.root_motion_by_clip.remove(&id);
                        }
                    }
                    if self
                        .model_clip_defaults
                        .get(&id)
                        .is_some_and(|d| !target_names.contains(d.as_str()))
                    {
                        self.model_clip_defaults.remove(&id);
                    }
                }
            }
        }
        self.resend_model_clips_ready(id);
        Ok(removed_source)
    }

    /// Aplica el estado de retarget persistido tras un restore: registra la
    /// lista acumulada (o la pareja legacy de clip único) para que el
    /// binding que se cierre después la recoja y, si el binding ya existe y
    /// alguna fuente resolvió en caché, re-emite la lista de clips con la
    /// unión. Un estado guardado vacío limpia cualquier retarget/estado stale
    /// de la entidad. Las fuentes aún no cargadas se calientan de forma
    /// asíncrona desde disco (sin bloquear el hilo del motor).
    pub fn apply_retarget_source_from_restore(
        &mut self,
        id: EntityId,
        source_key: Option<&str>,
        retarget_clip: Option<&str>,
        retarget_clips: &[RetargetClipSource],
        model_wide_source: Option<&str>,
    ) {
        let state = EntityRetarget::from_saved(
            source_key,
            retarget_clip,
            retarget_clips,
            model_wide_source,
        );
        if state.is_empty() {
            self.retarget_source_by_entity.remove(&id);
            let had_retarget = self
                .model_animation_bindings
                .get_mut(&id)
                .is_some_and(reset_binding_retarget);
            if had_retarget {
                self.resend_model_clips_ready(id);
            }
            return;
        }
        self.retarget_source_by_entity.insert(id, state.clone());
        self.apply_retarget_state_to_binding(id, &state, None);
        if self
            .model_animation_bindings
            .get(&id)
            .is_some_and(|binding| !binding.retarget_pairs().is_empty())
        {
            self.resend_model_clips_ready(id);
        }
        self.request_retarget_sources_warmup(&state);
    }

    /// Effective retarget state for saving: the live binding when it carries
    /// retarget configuration, else the session state (mirrors the old
    /// snapshot fallback for deferred swaps/restores).
    pub fn entity_retarget_state(&self, id: EntityId) -> EntityRetarget {
        match self.model_animation_bindings.get(&id) {
            Some(binding) if binding.has_retarget() => binding.retarget_state(),
            _ => self
                .retarget_source_by_entity
                .get(&id)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn unbind_model_animations(&mut self, id: EntityId) {
        if let Some(binding) = self.model_animation_bindings.remove(&id) {
            self.release_skinned_gpu_indices(&binding.part_gpu_indices);
        }
        self.active_model_clips.remove(&id);
        self.model_clip_defaults.remove(&id);
        self.root_motion_by_clip.remove(&id);
        self.bind_pose_uploaded.remove(&id);
    }

    pub(super) fn release_skinned_gpu_indices(&mut self, indices: &[usize]) {
        for &gpu_idx in indices {
            if let Some(entry) = self.skinned_gpu_meshes.get_mut(gpu_idx) {
                entry.release();
            }
            self.rt_skinned_vertices.remove(&gpu_idx);
        }
        self.rt_skinned_instances
            .retain(|instance| !indices.contains(&instance.gpu_mesh_idx));
    }

    /// Releases every skinned GPU mesh and RT buffer (full scene reset/load clear).
    pub fn release_all_skinned_gpu_meshes(&mut self) {
        for entry in &mut self.skinned_gpu_meshes {
            entry.release();
        }
        self.skinned_gpu_meshes.clear();
        self.rt_skinned_vertices.clear();
        self.rt_skinned_instances.clear();
        self.rt_skinned_triangles.clear();
        self.rt_skinned_materials.clear();
    }

    /// Releases skinned GPU meshes no live binding owns and prunes stale RT buffers.
    pub fn prune_unreferenced_skinned_gpu_meshes(&mut self) {
        let mut live_slots = std::collections::HashSet::new();
        for binding in self.model_animation_bindings.values() {
            live_slots.extend(binding.part_gpu_indices.iter().copied());
        }
        for (gpu_idx, entry) in self.skinned_gpu_meshes.iter_mut().enumerate() {
            if !live_slots.contains(&gpu_idx) && entry.is_live() {
                entry.release();
            }
        }
        let skinned_gpu_meshes = &self.skinned_gpu_meshes;
        self.rt_skinned_vertices.retain(|gpu_idx, _| {
            skinned_gpu_meshes
                .get(*gpu_idx)
                .is_some_and(GpuSkinnedMeshEntry::is_live)
        });
        self.rt_skinned_instances
            .retain(|instance| live_slots.contains(&instance.gpu_mesh_idx));
    }
}
