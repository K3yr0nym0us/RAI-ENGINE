use super::super::*;
use crate::engine3d::assets::texture_work::WorkKey;
use crate::engine3d::config_3d::mesh_impostor::IMPOSTOR_SIDE;
use crate::engine3d::config_3d::model_asset::MaterialTextureCpu;
use crate::engine3d::engine::scene_stream::FRAME_BUDGET;
use crate::engine3d::texture::MaterialTextureKind;

impl State {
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
        let mesh = crate::engine3d::mesh::upload(
            &self.vulkan,
            &part.vertices,
            &part.indices,
            &format!("{label}-{part_index}"),
            None,
        );
        self.install_static_model_mesh(mesh)
    }

    /// Uploads a part with its simplified meshes and, for the first part of
    /// vegetation, the billboard. All of them were prepared by the loader.
    pub fn upload_mesh_for_cpu_part_with_lod(
        &mut self,
        part: &CpuModelMeshPart,
        part_index: usize,
        label: &str,
        texture_key: &str,
    ) -> usize {
        let mesh_idx = self.upload_mesh_for_cpu_part(part, part_index, label);
        let mut variants: [Option<usize>; 3] = [None; 3];
        for (level, lod) in part.lods.iter().enumerate() {
            let Some(lod) = lod else {
                continue;
            };
            let mesh = crate::engine3d::mesh::upload(
                &self.vulkan,
                &lod.vertices,
                &lod.indices,
                &format!("{label}-{part_index}-lod{}", level + 1),
                None,
            );
            variants[level] = Some(self.install_static_model_mesh(mesh));
        }
        if let Some(impostor) = &part.impostor {
            let side = IMPOSTOR_SIDE as u32;
            let texture = MaterialTextureCpu {
                rgba: impostor.rgba.clone(),
                width: side,
                height: side,
                layer_mips: None,
                encoded_chain: None,
            };
            let tex_idx = self.upload_optional_material_texture_slot(
                &format!("{texture_key}::billboard"),
                Some(&texture),
                MaterialTextureKind::Color,
            );
            if tex_idx != usize::MAX {
                let mut mesh = crate::engine3d::mesh::upload(
                    &self.vulkan,
                    &impostor.vertices,
                    &impostor.indices,
                    &format!("{label}-billboard"),
                    None,
                );
                // Ray tracing ignores alpha: the cards would be solid squares.
                mesh.rt_indices = Vec::new();
                variants[2] = Some(self.install_static_model_mesh(mesh));
                self.billboard_tex.insert(mesh_idx, tex_idx);
            }
        }
        self.register_mesh_lod_variants(mesh_idx, variants);
        mesh_idx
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
            let mesh_idx =
                self.upload_mesh_for_cpu_part_with_lod(part, part_index, "preload", &tex_key);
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
        self.poll_raiasset_reloads();
        if self.scene_stream_active() {
            // The world is on screen: upload by time, not by step count.
            let started = Instant::now();
            while !self.model_preload_gpu_queue.is_empty() && started.elapsed() < FRAME_BUDGET {
                self.advance_gpu_model_preloads(1);
            }
        } else {
            self.advance_gpu_model_preloads(gpu_parts_budget);
        }
        // El swap del jugador se reparte también por frame: nada de esperar la
        // malla en el hilo del motor mientras la ventana debe seguir pintando.
        self.advance_pending_play_character_swap();
        // El ghost de Quick Build pudo pedirse mientras la malla se precargaba:
        // se crea en cuanto está en caché, sin haber bloqueado ningún frame.
        self.try_spawn_deferred_quick_build_ghost();
    }
}
