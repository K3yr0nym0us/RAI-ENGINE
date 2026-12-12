//! Precarga CPU/GPU por pasos y colas de modelos pendientes.

use super::*;

use crate::engine3d::assets::texture_work::WorkKey;
use crate::engine3d::texture::MaterialTextureKind;

impl State {
    /// Variante `::play_character` en GPU para `replace_entity_model` instantáneo.
    pub fn ensure_play_character_model_cache_warmed(&mut self, canonical_path: &str) {
        let play_key = play_character_cache_key(canonical_path);
        if self.static_model_cache.contains_key(&play_key) {
            return;
        }
        self.try_warm_play_character_model_cache(canonical_path);
    }

    /// Tras precarga/import GPU, sube la variante jugador si falta en caché.
    pub fn try_warm_play_character_model_cache(&mut self, cache_key: &str) {
        let play_key = play_character_cache_key(cache_key);
        if self.static_model_cache.contains_key(&play_key) {
            return;
        }
        let Some(parts) = self.load_play_character_cpu_parts_from_raiasset(cache_key) else {
            return;
        };
        self.sync_upload_play_character_cache(cache_key, parts);
    }

    pub fn load_play_character_cpu_parts_from_raiasset(
        &self,
        cache_key: &str,
    ) -> Option<Vec<CpuModelMeshPart>> {
        let entry = self.imported_model_registry.get(cache_key)?;
        if !entry.state.is_usable() {
            return None;
        }
        load_raiasset_cpu(&entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()))
            .ok()
            .and_then(|loaded| loaded.play_parts)
    }

    pub fn ensure_play_character_model_cached(&mut self, path: &str) -> Result<(), String> {
        let cache_key = self.model_cache_key(path);
        let play_key = play_character_cache_key(&cache_key);
        if self.static_model_cache.contains_key(&play_key) {
            return Ok(());
        }
        if self.model_preload_inflight.contains(&cache_key) {
            return Err(format!(
                "El modelo aún se está importando: {cache_key}. Espera a que termine en Recursos."
            ));
        }
        self.try_warm_play_character_model_cache(&cache_key);
        if self.static_model_cache.contains_key(&play_key) {
            Ok(())
        } else {
            Err(format!(
                "No se pudo preparar el modelo del jugador: {cache_key}"
            ))
        }
    }

    pub fn poll_model_preloads(&mut self) {
        let mut results = Vec::new();
        while let Ok(result) = self.model_preload_rx.try_recv() {
            results.push(result);
        }
        for result in results {
            match result {
                Ok(data) => {
                    if data.path.starts_with("model_") && !data.play_only {
                        let import_meta =
                            self.imported_model_registry.get(&data.path).map(|entry| {
                                (
                                    entry.source_path.clone(),
                                    entry.name.clone(),
                                    entry.raiasset_path.clone(),
                                )
                            });
                        if let Some((source, name, raiasset_path)) = import_meta {
                            self.cache_raiasset_material_tex_map(&data.path, &raiasset_path);
                            self.on_import_bake_finished(&data.path, &source, &name);
                        }
                    }
                    self.enqueue_model_preload_for_gpu(data);
                }
                Err((path, message)) => {
                    // Variante `::play_character` del jugador: no toca el registro
                    // de modelos; solo descarta el swap pendiente con el error.
                    if let Some(base_key) =
                        crate::engine3d::config_3d::static_model_cache::play_character_base_key(
                            &path,
                        )
                    {
                        self.play_character_variant_loads.remove(&path);
                        log::error!(
                            "[jugador] fallo preparando la variante del jugador: {message}"
                        );
                        let base_key = base_key.to_string();
                        self.drop_pending_play_character_swap_for_path(&base_key);
                        self.drain_texture_work_for_model(&path);
                        continue;
                    }
                    if path.starts_with("model_") {
                        self.imported_model_registry
                            .set_state(&path, rai_engine_core::assets::AssetState::Failed);
                    }
                    self.emit_model_asset_load_failed(&path, message);
                }
            }
        }
    }

    pub fn upload_mesh_for_cpu_part(
        &mut self,
        part: &CpuModelMeshPart,
        part_index: usize,
        label: &str,
    ) -> usize {
        let mesh_idx = self.meshes.len();
        self.meshes.push(crate::engine3d::mesh::upload(
            &self.vulkan,
            &part.vertices,
            &part.indices,
            &format!("{label}-{part_index}"),
            None,
        ));
        mesh_idx
    }

    /// Sube la malla LOD0 y sus variantes LOD1/LOD2 (si la parte las merece),
    /// registrándolas en `mesh_lod_variants` para la selección por distancia.
    pub fn upload_mesh_for_cpu_part_with_lod(
        &mut self,
        part: &CpuModelMeshPart,
        part_index: usize,
        label: &str,
    ) -> usize {
        let mesh_idx = self.upload_mesh_for_cpu_part(part, part_index, label);
        let mut variants: [Option<usize>; 2] = [None, None];
        for level in 1..=2 {
            // Preferencia: LOD horneado con meshopt. Respaldo: decimado en carga
            // para assets horneados antes de que existieran estos chunks.
            let baked = part.lods[level - 1]
                .as_ref()
                .map(|lod| (lod.vertices.as_slice(), lod.indices.as_slice()));
            let decimated;
            let (vertices, indices) = match baked {
                Some(pair) => pair,
                None => {
                    let Some(pair) = crate::engine3d::config_3d::model_lod::decimate_part_for_level(
                        &part.vertices,
                        &part.indices,
                        level,
                    ) else {
                        continue;
                    };
                    decimated = pair;
                    (decimated.0.as_slice(), decimated.1.as_slice())
                }
            };
            let lod_mesh_idx = self.meshes.len();
            self.meshes.push(crate::engine3d::mesh::upload(
                &self.vulkan,
                vertices,
                indices,
                &format!("{label}-{part_index}-lod{level}"),
                None,
            ));
            variants[level - 1] = Some(lod_mesh_idx);
        }
        self.register_mesh_lod_variants(mesh_idx, variants[0], variants[1]);
        mesh_idx
    }

    pub fn cache_raiasset_material_tex_map(
        &mut self,
        model_id: &str,
        raiasset_path: &std::path::Path,
    ) {
        if self.raiasset_material_tex.contains_key(model_id) {
            return;
        }
        let Ok(bytes) = std::fs::read(raiasset_path) else {
            return;
        };
        let Ok(file) = read_raiasset(bytes) else {
            return;
        };
        self.raiasset_material_tex
            .insert(model_id.to_string(), material_texture_chunk_map(&file));
    }

    /// Capas GPU de los materiales bakeados en `.raiasset` (clave
    /// `{model_id}::mat{N}`). Carga el CPU una sola vez por modelo: con texturas
    /// 2K/4K, cargarlo por material era decodificar todo el asset N veces.
    pub fn ensure_imported_material_texture_layers(
        &mut self,
        model_id: &str,
        material_indices: &[u32],
    ) -> Option<HashMap<u32, crate::engine3d::texture::TextureLayer>> {
        // Si el job de tier ya incluye este modelo, no releer el asset aquí: el
        // motor re-subirá en el frame correspondiente sin bloquear. Se consulta
        // la copia persistente porque el job está fuera de `self` mientras se
        // procesa (justo cuando corre el refresh diferido).
        if self.texture_tier_models.contains(model_id) {
            let mut current = HashMap::new();
            for &material_index in material_indices {
                let key = format!("{model_id}::mat{material_index}");
                if let Some(&layer) = self.texture_path_layers.get(&key) {
                    current.insert(material_index, layer);
                }
            }
            return Some(current);
        }
        let cap = self.texture_source_cap();
        let mut out = HashMap::new();
        let mut pending: Vec<(u32, String)> = Vec::new();
        for &material_index in material_indices {
            let tex_cache_key = format!("{model_id}::mat{material_index}");
            let desired = self
                .texture_cache_source_side
                .get(&tex_cache_key)
                .map(|source| (*source).min(cap));
            if let (Some(&layer), Some(desired)) =
                (self.texture_path_layers.get(&tex_cache_key), desired)
            {
                let effective = self
                    .texture_cache_effective_side
                    .get(&tex_cache_key)
                    .copied()
                    .unwrap_or(0);
                // Si el tier actual pide otra resolución, se re-sube (lazy).
                if effective == desired {
                    out.insert(material_index, layer);
                    continue;
                }
            }
            if !pending.iter().any(|(mi, _)| *mi == material_index) {
                pending.push((material_index, tex_cache_key));
            }
        }
        if pending.is_empty() {
            return Some(out);
        }

        let entry = self.imported_model_registry.get(model_id)?;
        if !entry.state.is_usable() {
            return None;
        }
        // Esta ruta es la única que puede decodificar el asset entero en el
        // hilo del motor: el repack ya subió los modelos que cubre y aquí solo
        // caen los que no iban en el job. Se mide para cazarlo en el log.
        let load_started = Instant::now();
        let loaded =
            load_raiasset_cpu(&entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension()))
                .ok()?;
        log::debug!(
            "[texturas] {model_id}: lectura síncrona del .raiasset en {:.1} ms ({} partes) — fuera del job del tier",
            load_started.elapsed().as_secs_f64() * 1000.0,
            loaded.editor_parts.len()
        );
        self.raiasset_material_tex
            .insert(model_id.to_string(), loaded.material_tex_chunks.clone());
        for (material_index, tex_cache_key) in pending {
            let Some(tex_part) = loaded
                .editor_parts
                .iter()
                .find(|p| p.material_index == material_index)
            else {
                continue;
            };
            let tex = std::sync::Arc::clone(&tex_part.texture);
            let mip0 = tex.effective_rgba();
            let layer = if tex.chain_source().is_some() {
                let layer = self.pack_cached_texture_chain(&tex_cache_key, &tex);
                if crate::engine3d::texture::untag_layer(layer)
                    >= crate::engine3d::texture::TextureArray::MAX_LAYERS - 1
                {
                    send_event(&EngineEvent::TextureArrayExhausted {
                        max_layers: crate::engine3d::texture::TextureArray::MAX_LAYERS,
                    });
                }
                layer
            } else {
                let side = tex.width.max(tex.height);
                self.texture_cache_source_side
                    .insert(tex_cache_key.clone(), side);
                self.texture_cache_effective_side
                    .insert(tex_cache_key.clone(), side.min(cap));
                self.pack_texture_layer(Some(&tex_cache_key), mip0, tex.width, tex.height)
            };
            out.insert(material_index, layer);
        }
        for &material_index in material_indices {
            let Some(tex_part) = loaded
                .editor_parts
                .iter()
                .find(|p| p.material_index == material_index)
            else {
                continue;
            };
            if let Some(tex) = tex_part.metallic_roughness_texture.as_ref() {
                let _ = self.upload_material_texture_slot(
                    &format!("{model_id}::mat{material_index}::mr"),
                    tex,
                    MaterialTextureKind::Color,
                );
            }
            if let Some(tex) = tex_part.occlusion_texture.as_ref() {
                let _ = self.upload_material_texture_slot(
                    &format!("{model_id}::mat{material_index}::ao"),
                    tex,
                    MaterialTextureKind::Color,
                );
            }
            if let Some(tex) = tex_part.emissive_texture.as_ref() {
                let _ = self.upload_material_texture_slot(
                    &format!("{model_id}::mat{material_index}::emissive"),
                    tex,
                    MaterialTextureKind::Color,
                );
            }
            if let Some(tex) = tex_part.normal_texture.as_ref() {
                let _ = self.upload_material_texture_slot(
                    &format!("{model_id}::mat{material_index}::normal"),
                    tex,
                    MaterialTextureKind::Normal,
                );
            }
        }
        Some(out)
    }

    fn upload_material_texture_slot(
        &mut self,
        tex_cache_key: &str,
        tex: &crate::engine3d::config_3d::model_asset::MaterialTextureCpu,
        kind: crate::engine3d::texture::MaterialTextureKind,
    ) -> usize {
        // La capa cacheada solo vale si su resolución efectiva es la del tier vivo:
        // tras un cambio de tier los arrays de bloques se reescalan (rellenando las
        // capas), así que hay que re-subir igual que hace el camino del albedo.
        let desired = tex.width.max(tex.height).min(self.texture_source_cap());
        if let Some(&layer) = self.texture_path_layers.get(tex_cache_key)
            && let Some(idx) = self.tex_layers.iter().position(|&l| l == layer)
            && self.texture_cache_effective_side.get(tex_cache_key) == Some(&desired)
        {
            return idx;
        }
        let tex_idx = self.tex_layers.len();
        let mip0 = tex.effective_rgba();
        if let Some(source) = tex.chain_source() {
            let layer = self.pack_cached_texture_chain_kind(
                tex_cache_key,
                tex,
                kind,
                crate::engine3d::texture::MaterialTextureRole::Map,
            );
            if crate::engine3d::texture::untag_layer(layer)
                >= crate::engine3d::texture::TextureArray::MAX_LAYERS - 1
            {
                send_event(&EngineEvent::TextureArrayExhausted {
                    max_layers: crate::engine3d::texture::TextureArray::MAX_LAYERS,
                });
            }
            self.tex_layers.push(layer);
            match crate::engine3d::texture::layer_block_array_slot(layer) {
                Some(crate::engine3d::texture::BlockArraySlot::Main) => {
                    self.hi_res_tex_indices.insert(tex_idx);
                }
                Some(crate::engine3d::texture::BlockArraySlot::Mid) => {
                    self.mid_res_tex_indices.insert(tex_idx);
                }
                None => {}
            }
            // Cadena codificada: se decodifica solo el mip de muestra (≤256²).
            let albedo_mip =
                crate::engine3d::texture::chain_albedo_linear(source).unwrap_or([0.75, 0.75, 0.75]);
            self.tex_layer_albedo.push(albedo_mip);
        } else {
            let side = tex.width.max(tex.height);
            self.texture_cache_source_side
                .insert(tex_cache_key.to_string(), side);
            self.texture_cache_effective_side.insert(
                tex_cache_key.to_string(),
                side.min(self.texture_source_cap()),
            );
            let _layer = self.pack_texture_layer_kind(
                Some(tex_cache_key),
                mip0,
                tex.width,
                tex.height,
                kind,
                crate::engine3d::texture::MaterialTextureRole::Map,
            );
        }
        tex_idx
    }

    fn upload_optional_material_texture_slot(
        &mut self,
        tex_cache_key: &str,
        tex: Option<&crate::engine3d::config_3d::model_asset::MaterialTextureCpu>,
        kind: crate::engine3d::texture::MaterialTextureKind,
    ) -> usize {
        let Some(tex) = tex else {
            return usize::MAX;
        };
        let idx = self.upload_material_texture_slot(tex_cache_key, tex, kind);
        if idx == usize::MAX {
            log::warn!("[model-preload] No se pudo subir textura de material: {tex_cache_key}");
        }
        idx
    }

    pub fn upload_texture_for_cpu_part(
        &mut self,
        cache_key: &str,
        part: &CpuModelMeshPart,
    ) -> usize {
        let tex_cache_key = format!("{cache_key}::mat{}", part.material_index);
        self.upload_material_texture_slot(&tex_cache_key, &part.texture, MaterialTextureKind::Color)
    }

    /// Pivote editor: base en Y=0, centrado en X/Z (misma idea que el cubo placeholder).
    pub fn pivot_static_mesh_for_editor(part: &mut CpuModelMeshPart) {
        let (min, max) = part.local_bounds;
        let cx = (min[0] + max[0]) * 0.5;
        let cy = min[1];
        let cz = (min[2] + max[2]) * 0.5;
        for v in part.vertices.iter_mut() {
            v.position[0] -= cx;
            v.position[1] -= cy;
            v.position[2] -= cz;
        }
        part.local_bounds = vertex_local_bounds(&part.vertices);
    }

    /// Sube la variante `::play_character` a GPU de forma síncrona (replace jugador inmediato).
    /// Reutiliza capas de textura ya empaquetadas bajo `canonical_path` (precarga Recursos).
    pub fn sync_upload_play_character_cache(
        &mut self,
        canonical_path: &str,
        mut parts: Vec<CpuModelMeshPart>,
    ) {
        let play_key = play_character_cache_key(canonical_path);
        if self.static_model_cache.contains_key(&play_key) {
            return;
        }
        if parts.is_empty() {
            return;
        }
        for part in parts.iter_mut() {
            Self::pivot_static_mesh_for_editor(part);
        }
        prepare_cpu_parts_textures_for_gpu(&mut parts);
        let cached: Vec<CachedStaticModelPart> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let mesh_idx = self.upload_mesh_for_cpu_part(part, i, "play-preload");
                let tex_idx = self.upload_texture_for_cpu_part(canonical_path, part);
                let mr_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{canonical_path}::mat{}::mr", part.material_index),
                    part.metallic_roughness_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let ao_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{canonical_path}::mat{}::ao", part.material_index),
                    part.occlusion_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let emissive_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{canonical_path}::mat{}::emissive", part.material_index),
                    part.emissive_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let normal_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{canonical_path}::mat{}::normal", part.material_index),
                    part.normal_texture.as_deref(),
                    MaterialTextureKind::Normal,
                );
                CachedStaticModelPart {
                    mesh_idx,
                    tex_idx,
                    mr_tex_idx,
                    ao_tex_idx,
                    emissive_tex_idx,
                    normal_tex_idx,
                    local_bounds: part.local_bounds,
                    forward_xz: part.forward_xz,
                    roughness: part.roughness,
                    metallic: part.metallic,
                    ior: part.ior,
                    base_color_factor: part.base_color_factor,
                    emissive_factor: part.emissive_factor,
                    normal_scale: part.normal_scale,
                    alpha_mode: part.alpha_mode,
                    alpha_cutoff: part.alpha_cutoff,
                }
            })
            .collect();
        // Instrumentación del contrato: al instalar un jugador nuevo las cinco
        // capas de cada material deben quedar con el lado efectivo del tier vivo.
        if log::log_enabled!(log::Level::Debug) {
            for (index, _part) in cached.iter().enumerate() {
                let material = parts.get(index).map_or(index as u32, |p| p.material_index);
                let base = format!("{canonical_path}::mat{material}");
                log::debug!(
                    "[texturas] jugador {canonical_path} mat{material}: albedo {} · mr {} · ao {} · emissive {} · normal {}",
                    crate::engine3d::config_3d::entity_textures::slot_side_debug(self, &base),
                    crate::engine3d::config_3d::entity_textures::slot_side_debug(
                        self,
                        &format!("{base}::mr")
                    ),
                    crate::engine3d::config_3d::entity_textures::slot_side_debug(
                        self,
                        &format!("{base}::ao")
                    ),
                    crate::engine3d::config_3d::entity_textures::slot_side_debug(
                        self,
                        &format!("{base}::emissive")
                    ),
                    crate::engine3d::config_3d::entity_textures::slot_side_debug(
                        self,
                        &format!("{base}::normal")
                    ),
                );
            }
        }
        self.static_model_cache.insert(play_key, cached);
    }

    pub fn finalize_gpu_model_preload(&mut self, pending: PendingGpuModelPreload) {
        if pending.play_character_warm_only {
            self.finalize_play_character_warm_on_gpu(pending);
            return;
        }
        self.finalize_model_preload_on_gpu(pending);
    }

    pub fn finalize_play_character_warm_on_gpu(&mut self, pending: PendingGpuModelPreload) {
        let play_key = pending.path;
        self.finish_texture_work(&WorkKey::gpu_upload(&play_key));
        if !pending.uploaded.is_empty() {
            log::info!(
                "[jugador] variante del jugador en GPU: {play_key} ({} piezas)",
                pending.uploaded.len()
            );
            self.static_model_cache
                .insert(play_key.clone(), pending.uploaded);
        }
        if let Some(flush_path) = pending.defer_flush_path {
            self.flush_pending_load_models_for_path(&flush_path);
            self.flush_pending_entity_model_replaces_for_path(&flush_path);
        }
    }

    pub fn finalize_model_preload_on_gpu(&mut self, pending: PendingGpuModelPreload) {
        let path = pending.path;
        let _display_name = self.model_display_label(&path);
        self.release_model_preload_inflight(&path);

        if pending.uploaded.is_empty() {
            self.emit_model_asset_load_failed(&path, format!("Modelo vacío: {path}"));
            return;
        }

        self.static_model_cache
            .insert(path.clone(), pending.uploaded);
        if let Some(asset) = pending.anim_asset {
            self.register_model_anim_assets(&path, asset, pending.warm_play_character);
        }

        let name = self.model_store_display_name(&path);
        let model_id = if path.starts_with("model_") {
            Some(path.clone())
        } else {
            self.imported_model_registry.model_id_for_path(&path)
        };
        let category = model_id
            .as_ref()
            .and_then(|id| self.imported_model_registry.get(id))
            .and_then(|entry| entry.category.clone());
        send_event(&EngineEvent::ModelAssetLoaded {
            path: path.clone(),
            name,
            model_id,
            category,
        });
        // GPU upload progress log suppressed
        if pending.warm_play_character {
            if let Some(play_parts) = pending.play_character_parts {
                self.sync_upload_play_character_cache(&path, play_parts);
            } else {
                self.try_warm_play_character_model_cache(&path);
            }
        }
        self.flush_pending_load_models_for_path(&path);
        self.flush_pending_entity_model_replaces_for_path(&path);
        self.finish_texture_work(&WorkKey::gpu_upload(&path));
    }

    pub fn wait_for_static_model_cache(&mut self, key: &str) -> Result<(), String> {
        let started = Instant::now();
        let timeout = Duration::from_secs(120);
        if !self.static_model_cache.contains_key(key) {
            log::debug!("[model-preload] esperando «{key}» en GPU…");
        }
        let mut last_report = started;
        while !self.static_model_cache.contains_key(key) {
            if started.elapsed() > timeout {
                return Err(format!("Tiempo agotado esperando modelo en GPU: {key}"));
            }
            if self
                .imported_model_registry
                .get(key)
                .is_some_and(|e| e.state == rai_engine_core::assets::AssetState::Failed)
            {
                return Err(format!("Carga del modelo falló: {key}"));
            }
            if !self.model_preload_inflight.contains(key)
                && self.model_preload_gpu_queue.iter().all(|p| p.path != key)
                && !self.static_model_cache.contains_key(key)
            {
                return Err(format!("Precarga GPU detenida sin completar caché: {key}"));
            }
            self.poll_and_advance_model_preloads(MODEL_GPU_PARTS_DURING_SAVE_LOAD);
            // Sin este aviso, una precarga atascada parece un cuelgue silencioso:
            // el hilo del motor no puede pintar ni responder mientras espera.
            if last_report.elapsed() >= Duration::from_secs(5) {
                last_report = Instant::now();
                log::warn!(
                    "[model-preload] «{key}» sin llegar a la caché GPU tras {}s (importando={} en cola={})",
                    started.elapsed().as_secs(),
                    self.model_preload_inflight.len(),
                    self.model_preload_gpu_queue.len()
                );
            }
            std::thread::yield_now();
        }
        Ok(())
    }

    pub fn enqueue_model_preload_for_gpu(&mut self, data: ModelPreloadCpuResult) {
        let path = data.path.clone();
        // Variante jugador preparada en un hilo: no repite `ModelAssetLoaded` ni
        // toca el asset normal, solo encola su subida con presupuesto por frame.
        if data.play_only {
            self.play_character_variant_loads.remove(&path);
            let base_key =
                crate::engine3d::config_3d::static_model_cache::play_character_base_key(&path)
                    .unwrap_or(&path)
                    .to_string();
            if let Some(asset) = data.anim_asset {
                self.register_model_anim_assets(&base_key, asset, true);
            }
            let Some(parts) = data.play_character_parts.filter(|parts| !parts.is_empty()) else {
                log::error!("[jugador] la variante del jugador quedó vacía: {path}");
                self.drop_pending_play_character_swap_for_path(&base_key);
                return;
            };
            self.begin_texture_work(WorkKey::gpu_upload(&path));
            self.model_preload_gpu_queue.push(PendingGpuModelPreload {
                path,
                parts,
                uploaded: Vec::new(),
                anim_asset: None,
                warm_play_character: true,
                pending_part_mesh_idx: None,
                defer_flush_path: None,
                play_character_warm_only: true,
                play_character_parts: None,
                texture_cache_key: Some(base_key),
            });
            return;
        }
        // Collider aproximado: huella del suelo + altura completa del modelo.
        // Se guarda con el modelo en caché para que cada instancia use el mismo
        // volumen (el AABB visual incluiría la copa y generaría muros falsos).
        if let Some(bounds) = ground_collision_bounds(&data.parts) {
            self.model_collision_bounds.insert(path.clone(), bounds);
        }

        if self.static_model_cache.contains_key(&path) {
            self.release_model_preload_inflight(&path);
            self.ensure_play_character_model_cache_warmed(&path);
            if path.starts_with("model_") {
                self.ensure_play_character_model_assets_cached(&path);
            }
            let model_id = if path.starts_with("model_") {
                Some(path.clone())
            } else {
                self.imported_model_registry.model_id_for_path(&path)
            };
            let category = model_id
                .as_ref()
                .and_then(|id| self.imported_model_registry.get(id))
                .and_then(|entry| entry.category.clone());
            send_event(&EngineEvent::ModelAssetLoaded {
                path: path.clone(),
                name: self.model_store_display_name(&path),
                model_id,
                category,
            });
            self.flush_pending_load_models_for_path(&path);
            self.flush_pending_entity_model_replaces_for_path(&path);
            return;
        }

        if data.parts.is_empty() {
            self.emit_model_asset_load_failed(&path, format!("Modelo vacío: {path}"));
            return;
        }

        self.begin_texture_work(WorkKey::gpu_upload(&path));
        self.model_preload_gpu_queue.push(PendingGpuModelPreload {
            path: data.path,
            parts: data.parts,
            uploaded: Vec::new(),
            anim_asset: data.anim_asset,
            warm_play_character: data.warm_play_character,
            pending_part_mesh_idx: None,
            defer_flush_path: None,
            play_character_warm_only: false,
            play_character_parts: data.play_character_parts,
            texture_cache_key: None,
        });
    }

    /// Sube hasta `max_steps` pasos GPU (malla o textura por paso; cola FIFO).
    pub fn advance_gpu_model_preloads(&mut self, max_steps: usize) {
        let mut budget = max_steps;
        while budget > 0 {
            if self.model_preload_gpu_queue.is_empty() {
                break;
            }
            let mut pending = self.model_preload_gpu_queue.remove(0);
            // El jugador reutiliza las capas de textura del modelo normal; la
            // entrada de malla se guarda bajo la clave `::play_character`.
            let tex_key = pending
                .texture_cache_key
                .clone()
                .unwrap_or_else(|| pending.path.clone());

            if let Some(mesh_idx) = pending.pending_part_mesh_idx.take() {
                let part_index = pending.uploaded.len();
                let part = &pending.parts[part_index];
                let tex_idx = self.upload_texture_for_cpu_part(&tex_key, part);
                let mr_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{}::mat{}::mr", tex_key, part.material_index),
                    part.metallic_roughness_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let ao_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{}::mat{}::ao", tex_key, part.material_index),
                    part.occlusion_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let emissive_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{}::mat{}::emissive", tex_key, part.material_index),
                    part.emissive_texture.as_deref(),
                    MaterialTextureKind::Color,
                );
                let normal_tex_idx = self.upload_optional_material_texture_slot(
                    &format!("{}::mat{}::normal", tex_key, part.material_index),
                    part.normal_texture.as_deref(),
                    MaterialTextureKind::Normal,
                );
                pending.uploaded.push(CachedStaticModelPart {
                    mesh_idx,
                    tex_idx,
                    mr_tex_idx,
                    ao_tex_idx,
                    emissive_tex_idx,
                    normal_tex_idx,
                    local_bounds: part.local_bounds,
                    forward_xz: part.forward_xz,
                    roughness: part.roughness,
                    metallic: part.metallic,
                    ior: part.ior,
                    base_color_factor: part.base_color_factor,
                    emissive_factor: part.emissive_factor,
                    normal_scale: part.normal_scale,
                    alpha_mode: part.alpha_mode,
                    alpha_cutoff: part.alpha_cutoff,
                });
                budget -= 1;

                if pending.uploaded.len() >= pending.parts.len() {
                    self.finalize_gpu_model_preload(pending);
                } else {
                    self.model_preload_gpu_queue.insert(0, pending);
                }
                continue;
            }

            let part_index = pending.uploaded.len();
            if part_index >= pending.parts.len() {
                self.finalize_gpu_model_preload(pending);
                continue;
            }

            let part = &pending.parts[part_index];
            let mesh_idx = self.upload_mesh_for_cpu_part_with_lod(part, part_index, "preload");
            pending.pending_part_mesh_idx = Some(mesh_idx);
            budget -= 1;
            self.model_preload_gpu_queue.insert(0, pending);
        }
    }

    pub fn poll_and_advance_model_preloads(&mut self, gpu_parts_budget: usize) {
        // Los mensajes del horneado se recogen antes de las precargas: `Started`
        // se envía antes de publicar el tier activo, así que un modelo con tiers
        // en vuelo nunca se marca `ready` al procesar su precarga.
        self.poll_tier_bakes();
        self.poll_model_preloads();
        self.advance_gpu_model_preloads(gpu_parts_budget);
        // El swap del jugador se reparte también por frame: nada de esperar la
        // malla en el hilo del motor mientras la ventana debe seguir pintando.
        self.advance_pending_play_character_swap();
        // El ghost de Quick Build pudo pedirse mientras la malla se precargaba:
        // se crea en cuanto está en caché, sin haber bloqueado ningún frame.
        self.try_spawn_deferred_quick_build_ghost();
    }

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
            self.enqueue_gpu_from_raiasset(&model_id, &raiasset_path, &entry_name, is_character);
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
            ModelCacheReadiness::Ready | ModelCacheReadiness::Unavailable => Err(format!(
                "Modelo «{}» no importado (requiere .raiasset). Importa el GLB/GLTF/FBX en Recursos.",
                self.model_display_label(path)
            )),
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
    /// ya: restaurar `.save`, worldgen, spawn inmediato). Los flujos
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
