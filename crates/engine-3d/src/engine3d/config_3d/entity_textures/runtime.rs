use std::path::Path;
use std::time::{Duration, Instant};

use crate::engine3d::config_3d::texture_graphics::{
    self, DEFAULT_TEXTURE_DETAIL_NEAR_M, TextureGraphicsTier,
};
use crate::engine3d::ecs::{EntityId, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::is_model_3d_asset_path;
use crate::engine3d::ipc::{EngineEvent, send_event};

use super::catalog::{MaterialTexturesCatalog, catalog_gltf_embedded_textures};
use super::slots::slot_side_debug;

impl State {
    pub fn entity_model_path_for_textures(&self, id: EntityId) -> Option<String> {
        let visual = self.entity_asset_path_for_bounds(id)?;
        if is_model_3d_asset_path(&visual) {
            Some(visual)
        } else {
            None
        }
    }

    fn catalog_for_path(&mut self, path: &str) -> Result<Vec<MaterialTexturesCatalog>, String> {
        if let Some(cached) = self.glb_texture_catalog_cache.get(path) {
            return Ok(cached.clone());
        }
        let catalog = catalog_gltf_embedded_textures(Path::new(path))?;
        self.glb_texture_catalog_cache
            .insert(path.to_string(), catalog.clone());
        Ok(catalog)
    }

    pub(super) fn effective_texture_cap_for_entity(&self, entity_id: EntityId) -> u32 {
        let camera = self.camera_world_position();
        let distance = self
            .world
            .get::<Transform>(entity_id)
            .map(|t| (t.position - camera).length())
            .unwrap_or(0.0);
        let base = self.graphics_texture_tier.max_dimension();
        texture_graphics::distance_adjusted_cap(base, distance, self.texture_detail_near_m)
    }

    pub fn refresh_entity_textures_with_distance(&mut self, entity_id: EntityId) {
        let cap = self.effective_texture_cap_for_entity(entity_id);
        self.entity_texture_effective_cap.insert(entity_id, cap);
        self.apply_entity_textures_at_cap(entity_id, cap);
    }

    pub fn refresh_all_entity_textures(&mut self) {
        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        self.entity_texture_effective_cap.clear();
        for id in ids {
            self.refresh_entity_textures_with_distance(id);
        }
    }

    pub fn set_texture_detail_near_m(&mut self, distance_m: f32) {
        let clamped = distance_m.clamp(1.0, 500.0);
        if (self.texture_detail_near_m - clamped).abs() < f32::EPSILON {
            return;
        }
        self.texture_detail_near_m = clamped;
        send_event(&EngineEvent::TextureDetailDistanceChanged {
            distance_m: clamped,
        });
        self.refresh_all_entity_textures();
    }

    pub fn update_texture_distance_lod(&mut self) {
        const MIN_INTERVAL: Duration = Duration::from_millis(250);
        if self.texture_lod_last_update.elapsed() < MIN_INTERVAL {
            return;
        }
        self.texture_lod_last_update = Instant::now();

        let ids: Vec<EntityId> = self.model_animation_bindings.keys().copied().collect();
        for id in ids {
            if self.entity_model_path_for_textures(id).is_none() {
                continue;
            }
            let cap = self.effective_texture_cap_for_entity(id);
            if self.entity_texture_effective_cap.get(&id) == Some(&cap) {
                continue;
            }
            self.entity_texture_effective_cap.insert(id, cap);
            self.apply_entity_textures_at_cap(id, cap);
        }
    }

    pub fn apply_entity_textures_at_cap(&mut self, entity_id: EntityId, cap_px: u32) {
        let (asset_path, parts_len) = match self.model_animation_bindings.get(&entity_id) {
            Some(b) => (b.asset_path.clone(), b.part_gpu_indices.len()),
            None => return,
        };
        let cache_key_base = self.texture_model_id_for_asset(&asset_path);
        let imported_ready = self
            .imported_model_registry
            .get(&cache_key_base)
            .is_some_and(|e| e.state.is_usable());
        let library_path = self.model_library_path_for(&asset_path);
        let catalog_path = self.model_path_key(&library_path);
        let is_gltf_source = crate::engine3d::config_3d::is_gltf_model_path(&catalog_path)
            && Path::new(&library_path).is_file();

        let asset = match self.get_model_asset(&asset_path) {
            Some(a) => a,
            None => return,
        };
        if asset.parts.len() != parts_len {
            return;
        }

        let catalog = if is_gltf_source && !imported_ready {
            self.catalog_for_path(&catalog_path).ok()
        } else {
            None
        };

        // Un solo `load_raiasset_cpu` para todos los materiales del modelo.
        let imported_layers = if imported_ready {
            let indices: Vec<u32> = asset.parts.iter().map(|p| p.material_index).collect();
            self.ensure_imported_material_texture_layers(&cache_key_base, &indices)
        } else {
            None
        };

        let mut layer_updates: Vec<(
            usize,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
            crate::engine3d::texture::TextureLayer,
        )> = Vec::with_capacity(asset.parts.len());
        for (pi, part) in asset.parts.iter().enumerate() {
            let layer = if imported_ready {
                imported_layers
                    .as_ref()
                    .and_then(|layers| layers.get(&part.material_index).copied())
            } else if is_gltf_source {
                catalog
                    .as_ref()
                    .and_then(|catalog| {
                        self.resolve_gltf_material_texture_layer_for_cap(
                            &catalog_path,
                            part.material_index,
                            catalog,
                            cap_px,
                        )
                    })
                    .or_else(|| pack_skinned_part_embedded_texture(self, &catalog_path, pi, part))
            } else {
                pack_skinned_part_embedded_texture(self, &catalog_path, pi, part)
            };
            if let Some(layer) = layer {
                let (mr, ao, em, normal) = if imported_ready {
                    let base = format!("{cache_key_base}::mat{}", part.material_index);
                    (
                        self.texture_path_layers
                            .get(&format!("{base}::mr"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::ao"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::emissive"))
                            .copied()
                            .unwrap_or(u32::MAX),
                        self.texture_path_layers
                            .get(&format!("{base}::normal"))
                            .copied()
                            .unwrap_or(u32::MAX),
                    )
                } else {
                    (u32::MAX, u32::MAX, u32::MAX, u32::MAX)
                };
                layer_updates.push((pi, layer, mr, ao, em, normal));
            }
        }

        if let Some(binding) = self.model_animation_bindings.get_mut(&entity_id) {
            if binding.part_tex_layers.len() < asset.parts.len() {
                binding
                    .part_tex_layers
                    .resize(asset.parts.len(), self.fallback_layer);
                binding
                    .part_mr_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_ao_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_emissive_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
                binding
                    .part_normal_tex_layers
                    .resize(asset.parts.len(), u32::MAX);
            }
            for (pi, layer, mr, ao, em, normal) in layer_updates {
                binding.part_tex_layers[pi] = layer;
                if let Some(s) = binding.part_mr_tex_layers.get_mut(pi) {
                    *s = mr;
                }
                if let Some(s) = binding.part_ao_tex_layers.get_mut(pi) {
                    *s = ao;
                }
                if let Some(s) = binding.part_emissive_tex_layers.get_mut(pi) {
                    *s = em;
                }
                if let Some(s) = binding.part_normal_tex_layers.get_mut(pi) {
                    *s = normal;
                }
            }
            binding.tex_layer = binding
                .part_tex_layers
                .first()
                .copied()
                .unwrap_or(self.fallback_layer);
        }
        if let Some(layer) = self
            .model_animation_bindings
            .get(&entity_id)
            .and_then(|b| b.part_tex_layers.first())
            .copied()
        {
            let tex_idx = self.ensure_tex_idx_for_layer(layer);
            if let Some(mc) = self
                .world
                .get_mut::<crate::engine3d::ecs::MeshComponent>(entity_id)
            {
                mc.tex_idx = tex_idx;
            }
        }
        // Instrumentación del contrato del jugador: sus cinco capas por material
        // deben tener el lado efectivo del tier vivo en la instalación y tras
        // cada cambio (compara con una entidad normal en el mismo log).
        if self.play_character_entity == Some(entity_id) && log::log_enabled!(log::Level::Debug) {
            for part in &asset.parts {
                let base = format!("{cache_key_base}::mat{}", part.material_index);
                log::debug!(
                    "[texturas] jugador {cache_key_base} mat{}: albedo {} · mr {} · ao {} · emissive {} · normal {}",
                    part.material_index,
                    slot_side_debug(self, &base),
                    slot_side_debug(self, &format!("{base}::mr")),
                    slot_side_debug(self, &format!("{base}::ao")),
                    slot_side_debug(self, &format!("{base}::emissive")),
                    slot_side_debug(self, &format!("{base}::normal")),
                );
            }
        }
    }

    pub(super) fn ensure_tex_idx_for_layer(
        &mut self,
        layer: crate::engine3d::texture::TextureLayer,
    ) -> usize {
        if let Some(idx) = self.tex_layers.iter().position(|&l| l == layer) {
            return idx;
        }
        let idx = self.tex_layers.len();
        self.tex_layers.push(layer);
        match crate::engine3d::texture::layer_block_array_slot(layer) {
            Some(crate::engine3d::texture::BlockArraySlot::Main) => {
                self.hi_res_tex_indices.insert(idx);
            }
            Some(crate::engine3d::texture::BlockArraySlot::Mid) => {
                self.mid_res_tex_indices.insert(idx);
            }
            None => {}
        }
        idx
    }

    fn resolve_gltf_material_texture_layer_for_cap(
        &mut self,
        path: &str,
        material_index: u32,
        catalog: &[MaterialTexturesCatalog],
        cap_px: u32,
    ) -> Option<crate::engine3d::texture::TextureLayer> {
        let mat_catalog = catalog
            .iter()
            .find(|m| m.material_index == material_index)?;
        let image_index = texture_graphics::pick_image_index_for_cap(&mat_catalog.variants, cap_px)
            .or(mat_catalog.default_image_index)?;

        let cache_key = format!("{path}#m{material_index}#img{image_index}");
        if !self.texture_path_layers.contains_key(&cache_key) {
            let path_buf = Path::new(path);
            let gltf = gltf::Gltf::open(path_buf).ok()?;
            let doc = gltf.document;
            let buffers = gltf::import_buffers(&doc, path_buf.parent(), gltf.blob).ok()?;
            let img = crate::engine3d::config_3d::gltf_texture_load::decode_gltf_image_at_index(
                &doc,
                &buffers,
                path_buf.parent(),
                image_index as usize,
            )
            .map_err(|e| {
                send_event(&EngineEvent::Error { message: e });
            })
            .ok()?;
            let (rgba, w, h) =
                crate::engine3d::config_3d::model_asset::gltf_image_data_to_rgba(&img);
            let _ = self.pack_texture_layer(Some(&cache_key), &rgba, w, h);
        }
        self.texture_path_layers.get(&cache_key).copied()
    }
}

fn pack_skinned_part_embedded_texture(
    state: &mut State,
    catalog_path: &str,
    part_index: usize,
    part: &crate::engine3d::config_3d::model_asset::SkinnedMeshPart,
) -> Option<crate::engine3d::texture::TextureLayer> {
    if part.mesh.width <= 1 && part.mesh.height <= 1 {
        return None;
    }
    let cache_key = format!("{catalog_path}#part{part_index}");
    Some(state.pack_texture_layer(
        Some(&cache_key),
        &part.mesh.rgba,
        part.mesh.width,
        part.mesh.height,
    ))
}

pub fn apply_graphics_settings_from_world_wire(
    state: &mut State,
    tier: Option<&str>,
    detail_distance_m: Option<f32>,
) {
    if let Some(t) = tier.and_then(TextureGraphicsTier::from_wire) {
        let busy = state.texture_work_busy();
        // Restore del mundo con trabajo de texturas en marcha: se encola igual
        // que un cambio manual y se aplica cuando el último termine.
        if state.tier_bake_tracker.request_tier(t, busy).is_some() {
            state.apply_graphics_texture_tier(t, false);
        }
    }
    if let Some(d) = detail_distance_m {
        state.texture_detail_near_m = d.clamp(1.0, 500.0);
    }
}

pub fn default_texture_detail_near_m() -> f32 {
    DEFAULT_TEXTURE_DETAIL_NEAR_M
}
