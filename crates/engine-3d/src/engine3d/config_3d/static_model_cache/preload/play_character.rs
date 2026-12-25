use super::super::*;
use crate::engine3d::texture::MaterialTextureKind;

impl State {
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
        &mut self,
        cache_key: &str,
    ) -> Option<Vec<CpuModelMeshPart>> {
        let entry = self.imported_model_registry.get(cache_key)?;
        if !entry.state.is_usable() {
            return None;
        }
        let raiasset_path = entry.raiasset_for_tier(self.graphics_texture_tier.max_dimension());
        match load_raiasset_cpu(&raiasset_path) {
            Ok(loaded) => loaded.play_parts,
            Err(error) => {
                log::error!(
                    "[jugador] no se pudo leer el .raiasset para la malla base «{cache_key}» ({}): {error}",
                    raiasset_path.display()
                );
                self.imported_model_registry
                    .set_state(cache_key, rai_engine_core::assets::AssetState::Failed);
                None
            }
        }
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
}
