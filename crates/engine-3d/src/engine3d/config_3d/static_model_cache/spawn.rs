//! Spawn y reemplazo de entidades desde el caché, invalidación y limpieza.

use super::*;

impl State {
    pub fn cached_static_model_parts(&self, path: &str) -> Option<&[CachedStaticModelPart]> {
        let key = self.model_cache_key(path);
        self.static_model_cache.get(&key).map(|v| v.as_slice())
    }

    /// Registra todas las piezas del modelo en la entidad. `MeshComponent`
    /// conserva la pieza 0 (picking/compatibilidad) y `StaticModelParts` lista el
    /// resto, para que el render dibuje el modelo completo sin crear N entidades.
    pub fn set_static_model_parts(&mut self, id: EntityId, parts: &[CachedStaticModelPart]) {
        // Un modelo skinned se dibuja por el pase de animación con todas sus
        // piezas; añadir las estáticas duplicaría geometría.
        if self.model_animation_bindings.contains_key(&id) {
            self.world.remove_component::<StaticModelParts>(id);
            return;
        }
        self.world.insert(
            id,
            StaticModelParts {
                parts: parts
                    .iter()
                    .map(|part| StaticModelPart {
                        mesh_idx: part.mesh_idx,
                        tex_idx: part.tex_idx,
                        mr_tex_idx: part.mr_tex_idx,
                        ao_tex_idx: part.ao_tex_idx,
                        emissive_tex_idx: part.emissive_tex_idx,
                        normal_tex_idx: part.normal_tex_idx,
                        roughness: part.roughness,
                        metallic: part.metallic,
                        ior: part.ior,
                        base_color_factor: part.base_color_factor,
                        emissive_factor: part.emissive_factor,
                        normal_scale: part.normal_scale,
                        alpha_mode: part.alpha_mode,
                        alpha_cutoff: part.alpha_cutoff,
                    })
                    .collect(),
            },
        );
    }

    pub fn default_model_spawn_position(&self) -> [f32; 3] {
        let forward = self.camera.view_forward();
        let spawn = self.camera.target + forward * 2.5;
        [spawn.x, spawn.y.max(0.0), spawn.z]
    }

    /// Instancia una entidad con **todas** las piezas cacheadas del modelo.
    /// Es la vía genérica de «Crear entidad», restauración y worldgen: la pieza 0
    /// define malla/textura y el resto viaja en `StaticModelParts`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_cached_model_entity_at(
        &mut self,
        path: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
        entity_name: &str,
        kind: &str,
        blueprint_id: Option<String>,
        entity_category: Option<String>,
        physics_enabled: bool,
        physics_type: &str,
        desired_id: Option<EntityId>,
        track_undo: bool,
    ) -> Option<EntityId> {
        // Si el tier cambió desde que se cacheó el modelo, re-sube sus texturas.
        let cache_model_id = self.model_cache_key(path);
        self.refresh_cached_model_textures(&cache_model_id);
        let parts: Vec<CachedStaticModelPart> = self.cached_static_model_parts(path)?.to_vec();
        let part = *parts.first()?;
        // El snapshot de undo debe incluir `StaticModelParts`, así que se toma
        // después de registrar todas las piezas.
        let id = self.spawn_cached_model_part_at(
            part.mesh_idx,
            part.tex_idx,
            path,
            position,
            rotation,
            scale,
            entity_name,
            kind,
            blueprint_id,
            entity_category,
            physics_enabled,
            physics_type,
            part.local_bounds,
            desired_id,
            part.roughness,
            part.metallic,
            part.ior,
            false,
        );
        self.set_static_model_parts(id, &parts);
        if track_undo {
            self.push_remove_entity_undo(id);
        }
        Some(id)
    }

    /// Misma lógica que el acordeón Entidades (`load_model` → primera malla en caché),
    /// con transform y metadatos explícitos.
    pub fn spawn_cached_model_part_at(
        &mut self,
        mesh_idx: usize,
        tex_idx: usize,
        path: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
        entity_name: &str,
        kind: &str,
        blueprint_id: Option<String>,
        entity_category: Option<String>,
        physics_enabled: bool,
        physics_type: &str,
        local_bounds: ([f32; 3], [f32; 3]),
        desired_id: Option<EntityId>,
        roughness: f32,
        metallic: f32,
        ior: f32,
        track_undo: bool,
    ) -> EntityId {
        let key = self.model_path_key(path);
        let resolved_category = entity_category.clone().or_else(|| {
            if kind == "character" {
                Some("character".to_string())
            } else {
                None
            }
        });
        let id = if let Some(desired) = desired_id.filter(|&d| d != 0) {
            if self.world.spawn_with_id(desired, Some(entity_name)) {
                desired
            } else {
                log::warn!("[restore] id guardado {desired} en uso; generando id nuevo");
                self.world.spawn(Some(entity_name))
            }
        } else {
            self.world.spawn(Some(entity_name))
        };
        self.world.insert(id, MeshComponent { mesh_idx, tex_idx });
        if roughness >= 0.0 {
            self.world.insert(
                id,
                SurfacePbr {
                    roughness,
                    metallic,
                    ior,
                    opacity: 1.0,
                },
            );
        }
        if kind == "character" && !self.character_entities.contains(&id) {
            self.character_entities.push(id);
        }
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = glam::Vec3::from_array(position);
            t.rotation = glam::Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
            t.scale = glam::Vec3::from_array(scale);
        }
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: kind.to_string(),
                path: key.clone(),
                visual_model_path: None,
                entity_category: resolved_category.clone(),
            },
        );
        if physics_enabled && self.play_character_entity != Some(id) {
            if let Some(t) = self.world.get::<Transform>(id).cloned() {
                // Estáticos: huella del suelo (tronco), no el AABB visual con copa.
                let bounds = if physics_type == "static" {
                    self.model_collision_bounds(&key)
                } else {
                    self.cached_model_bounds(&key)
                }
                .unwrap_or(local_bounds);
                let half = physics_half_extents_for_model(t.scale.abs().to_array(), Some(bounds));
                let body_pos = physics_body_world_center(&t, Some(bounds), path, half);
                self.physics
                    .set_entity_physics(id, true, physics_type, body_pos, half);
            }
            send_event(&EngineEvent::PhysicsChanged {
                entity_id: id,
                enabled: true,
                body_type: physics_type.to_string(),
            });
        }
        if let Some(bp) = blueprint_id.clone() {
            self.register_entity_blueprint_id(id, bp);
        }
        // «Crear entidad» debe enlazar el skinning igual que `replace_entity_model`:
        // un GLB con esqueleto se dibuja completo (todas las piezas, textura por
        // material). Sin esto solo se sube la primera malla estática del `.raiasset`.
        if self.model_uses_skinned_render(&key) {
            self.try_bind_model_animations_with_gltf(id, &key, None);
        }
        if track_undo {
            self.push_remove_entity_undo(id);
        }
        id
    }

    pub fn spawn_cached_model_from_save(
        &mut self,
        path: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
        entity_name: Option<&str>,
        entity_category: Option<String>,
        blueprint_id: Option<String>,
        physics_enabled: bool,
        physics_type: &str,
        desired_id: Option<EntityId>,
        track_undo: bool,
    ) -> Result<EntityId, String> {
        self.ensure_static_model_cached(path)?;
        if self
            .cached_static_model_parts(path)
            .is_none_or(|parts| parts.is_empty())
        {
            let key = self.model_cache_key(path);
            return Err(format!("Modelo vacío: {key}"));
        }
        let kind = if entity_category.as_deref() == Some("character") {
            "character"
        } else {
            "model"
        };
        let name = entity_name
            .filter(|n| !n.is_empty())
            .map(|n| n.to_string())
            .unwrap_or_else(|| {
                self.next_numbered_entity_name(entity_label_for_spawn(
                    kind,
                    entity_category.as_deref(),
                ))
            });
        self.spawn_cached_model_entity_at(
            path,
            position,
            rotation,
            scale,
            &name,
            kind,
            blueprint_id,
            entity_category,
            physics_enabled,
            physics_type,
            desired_id,
            track_undo,
        )
        .ok_or_else(|| format!("Modelo vacío: {}", self.model_cache_key(path)))
    }

    /// Instancia el modelo completo frente a la cámara, con el centro visual del
    /// AABB unido de todas las piezas en la posición por defecto.
    pub fn spawn_cached_model_centered(
        &mut self,
        path: &str,
        entity_category: Option<&str>,
        kind: &str,
    ) -> Option<EntityId> {
        let key = self.model_path_key(path);
        let bounds = self.cached_model_bounds(&key);
        let label = self.next_numbered_entity_name(entity_label_for_spawn(kind, entity_category));
        let position = transform_position_for_visual_center(
            glam::Vec3::from_array(self.default_model_spawn_position()),
            glam::Quat::IDENTITY,
            glam::Vec3::ONE,
            &key,
            bounds,
        )
        .to_array();
        self.spawn_cached_model_entity_at(
            &key,
            position,
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            &label,
            kind,
            None,
            entity_category.map(str::to_string),
            false,
            "static",
            None,
            true,
        )
    }

    pub fn invalidate_static_model_cache(&mut self, path: &str) {
        let key = self.model_cache_key(path);
        self.static_model_cache.remove(&key);
        self.static_model_cache
            .remove(&play_character_cache_key(&key));
        self.model_collision_bounds.remove(&key);
        self.model_assets.remove(&key);
        self.release_model_preload_inflight(&key);
        if let Some(source) = self.imported_model_registry.get(&key) {
            let source_key = self.model_path_key(&source.source_path);
            self.release_model_preload_inflight(&source_key);
        }
    }

    /// Elimina un modelo de la biblioteca Resources (`model_store` + registro importado + caché GPU).
    /// Devuelve la clave canónica (`model_id`) si se eliminó algo.
    pub fn remove_model_from_library(&mut self, path: &str) -> Option<String> {
        let key = self.model_path_key(path);
        let model_id = if key.starts_with("model_") {
            Some(key.clone())
        } else {
            self.imported_model_registry.model_id_for_path(&key)
        };

        let store_keys: Vec<String> = self
            .model_store
            .iter()
            .filter(|(store_key, entry)| {
                **store_key == key
                    || entry
                        .model_id
                        .as_deref()
                        .is_some_and(|id| model_id.as_deref() == Some(id))
            })
            .map(|(store_key, _)| store_key.clone())
            .collect();

        if store_keys.is_empty() && model_id.is_none() {
            return None;
        }

        if let Some(ref id) = model_id {
            self.imported_model_registry.remove(id);
            self.invalidate_static_model_cache(id);
            // Sin rastro de alcance por escena ni override global.
            self.model_scene_ids.remove(id);
            self.globalized_models.remove(id);
            // Tampoco puede quedar trabajo de texturas colgado del modelo.
            self.drain_texture_work_for_model(id);
        }

        let canonical = model_id
            .or_else(|| store_keys.iter().find(|k| k.starts_with("model_")).cloned())
            .unwrap_or_else(|| key.clone());

        for store_key in store_keys {
            self.invalidate_static_model_cache(&store_key);
            self.model_store.remove(&store_key);
            self.model_preload_gpu_queue.retain(|p| p.path != store_key);
            self.drop_pending_load_models_for_path(&store_key);
        }

        Some(canonical)
    }

    /// Convierte un modelo de la biblioteca en global: deja de pertenecer a su
    /// escena (`model_scene_ids`) y se marca para que el manifest no lo enrute a
    /// `scene-{id}/assets/` aunque solo lo use una escena. Así queda disponible
    /// y cargado en todas las escenas (categoría intacta).
    pub fn globalize_model_asset(&mut self, path: &str) -> bool {
        let key = self.model_path_key(path);
        let model_id = if key.starts_with("model_") {
            Some(key.clone())
        } else {
            self.imported_model_registry.model_id_for_path(&key)
        };
        let Some(model_id) = model_id else {
            send_event(&EngineEvent::Error {
                message: format!("Modelo no registrado en recursos: {path}"),
            });
            return false;
        };
        self.model_scene_ids.remove(&model_id);
        self.model_scene_ids.remove(&key);
        self.globalized_models.insert(model_id.clone());
        log::info!("[model] modelo globalizado: {model_id}");
        // El modelo puede venir de otra escena (caché liberada): carga GPU desde
        // el `.raiasset` y reemite `models_list` sin `scene_id`.
        self.warm_scene_model(&model_id);
        true
    }
}
