use super::super::*;
use crate::engine3d::texture::MaterialTextureKind;

impl State {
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

    pub(super) fn upload_optional_material_texture_slot(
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
}
