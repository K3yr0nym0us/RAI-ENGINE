use super::{ChainPackMode, State, uploaded_effective_side};

impl State {
    /// Empaqueta en el array estándar (lado del tier, hasta 1024) sin panicar si
    /// Vulkan falla.
    fn pack_standard_texture_layer(&mut self, rgba: &[u8], w: u32, h: u32) -> u32 {
        match self.texture_array.pack(&self.vulkan, rgba, w, h) {
            Ok(layer) => layer,
            Err(error) => {
                log::error!("[textura] no se pudo subir la textura ({error}); se usa el fallback");
                self.fallback_layer
            }
        }
    }

    /// Empaqueta una cadena de mips RGBA (1K, 2K o 4K) en el array que le
    /// corresponde según su lado y el tope del tier. Devuelve la capa (marcada si es 4K).
    pub fn pack_mip_chain_layer(&mut self, mips: &[Vec<u8>]) -> u32 {
        self.pack_texture_chain_layer(crate::engine3d::texture::TextureChainSource::Rgba(mips))
    }

    /// Como `pack_mip_chain_layer`, admitiendo la cadena BC7/BC5 del `.raiasset`.
    /// Es el camino de los mapas de color (albedo, MR, AO, emisivo).
    pub fn pack_texture_chain_layer(
        &mut self,
        source: crate::engine3d::texture::TextureChainSource<'_>,
    ) -> u32 {
        self.pack_texture_chain_layer_kind(
            source,
            crate::engine3d::texture::MaterialTextureKind::Color,
        )
    }

    /// Empaqueta una cadena de material en el array de su semántica: el de modelos
    /// (BC7) para los mapas de color y el de normales (BC5) para los normal maps
    /// hi-res. Los bloques del `.raiasset` van tal cual cuando el lado coincide.
    /// Devuelve la capa, marcada si vive en un array de bloques.
    pub fn pack_texture_chain_layer_kind(
        &mut self,
        source: crate::engine3d::texture::TextureChainSource<'_>,
        kind: crate::engine3d::texture::MaterialTextureKind,
    ) -> u32 {
        self.pack_texture_chain_layer_role(
            source,
            kind,
            crate::engine3d::texture::MaterialTextureRole::Albedo,
        )
    }

    /// Como `pack_texture_chain_layer_kind`, distinguiendo albedo de mapa: los
    /// mapas comparten el array intermedio en los tiers > 2048 (ver
    /// `block_array_slot_for_texture`).
    pub fn pack_texture_chain_layer_role(
        &mut self,
        source: crate::engine3d::texture::TextureChainSource<'_>,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
    ) -> u32 {
        use crate::engine3d::texture::{
            MaterialArrayTarget, TextureArray, block_array_slot_for_texture, material_array_target,
            tag_block_layer,
        };
        let side = source.side().unwrap_or(TextureArray::TEXTURE_SIZE);
        let cap = self.texture_source_cap();
        let target = material_array_target(kind, side, cap);
        if target != MaterialArrayTarget::Standard {
            match block_array_slot_for_texture(role, side, cap) {
                Some(slot) => {
                    // `SharedGpu` es un `Arc`: se copia para liberar el préstamo de
                    // `self` mientras `array` está prestado en exclusiva.
                    let gpu = self.vulkan.clone();
                    if let Some(array) = self.block_array_mut_ensured(kind, slot) {
                        match array.pack_prepared_chain(&gpu, source) {
                            // El fallback del array de bloques no es una capa válida:
                            // marcarlo daría un `0x8000_0000` que choca con el blanco.
                            Ok(layer) if layer != TextureArray::fallback_layer() => {
                                return tag_block_layer(kind, slot, layer);
                            }
                            Ok(_) => {
                                log::warn!(
                                    "[textura] el array de bloques no tiene capas libres; \
                                     se usa el estándar"
                                );
                            }
                            Err(error) => {
                                log::error!(
                                    "[textura] no se pudo subir la cadena al array {slot:?} \
                                     ({error}); se usa el array estándar"
                                );
                            }
                        }
                    }
                }
                None => {
                    log::warn!(
                        "[textura] la cadena de {side}px no tiene array de bloques de su lado; \
                         se usa el estándar"
                    );
                }
            }
        }
        match self.texture_array.pack_prepared_chain(&self.vulkan, source) {
            Ok(layer) => layer,
            Err(error) => {
                log::error!("[textura] no se pudo subir la cadena de mips ({error})");
                self.fallback_layer
            }
        }
    }

    /// Sustituye una capa por otra en todos los sitios que guardan capas.
    /// Los `tex_idx` no cambian: solo se actualiza el valor dentro de
    /// `tex_layers`, así mallas y cachés siguen apuntando al mismo índice.
    fn swap_texture_layer(&mut self, old: u32, new: u32) {
        if old == new {
            return;
        }
        let mut replaced = 0usize;
        for slot in self.tex_layers.iter_mut() {
            if *slot == old {
                *slot = new;
                replaced += 1;
            }
        }
        for layer in self.texture_path_layers.values_mut() {
            if *layer == old {
                *layer = new;
                replaced += 1;
            }
        }
        for binding in self.model_animation_bindings.values_mut() {
            for layers in [
                &mut binding.part_tex_layers,
                &mut binding.part_mr_tex_layers,
                &mut binding.part_ao_tex_layers,
                &mut binding.part_emissive_tex_layers,
                &mut binding.part_normal_tex_layers,
            ] {
                for layer in layers.iter_mut() {
                    if *layer == old {
                        *layer = new;
                        replaced += 1;
                    }
                }
            }
            if binding.tex_layer == old {
                binding.tex_layer = new;
                replaced += 1;
            }
        }
        if replaced == 0 {
            log::warn!(
                "[textura] la capa {old} ya no estaba referenciada; \
                 {new:#010x} no se enlaza a ningún modelo"
            );
        }
        // El set de batching del array de bloques sigue al valor nuevo: una capa
        // que baja al array estándar (asset viejo servido a ≤1K) no puede quedarse
        // marcada leyendo un array de bloques, y una que pasa del principal al
        // intermedio debe leer el set correcto.
        let new_slot = crate::engine3d::texture::layer_block_array_slot(new);
        for (idx, &layer) in self.tex_layers.iter().enumerate() {
            if layer == new {
                match new_slot {
                    Some(crate::engine3d::texture::BlockArraySlot::Main) => {
                        self.hi_res_tex_indices.insert(idx);
                        self.mid_res_tex_indices.remove(&idx);
                    }
                    Some(crate::engine3d::texture::BlockArraySlot::Mid) => {
                        self.mid_res_tex_indices.insert(idx);
                        self.hi_res_tex_indices.remove(&idx);
                    }
                    None => {
                        self.hi_res_tex_indices.remove(&idx);
                        self.mid_res_tex_indices.remove(&idx);
                    }
                }
            }
        }
    }

    /// Empaqueta o re-sube una cadena de mips RGBA bajo una clave de caché según
    /// el tier actual. Mantiene la misma capa si la resolución efectiva ya
    /// coincide; re-sube en el mismo array o cruza al 4K solo cuando el tier lo exige.
    pub fn pack_cached_mip_chain(
        &mut self,
        cache_key: &str,
        mips: &[Vec<u8>],
    ) -> crate::engine3d::texture::TextureLayer {
        self.pack_cached_chain(
            cache_key,
            crate::engine3d::texture::TextureChainSource::Rgba(mips),
            crate::engine3d::texture::MaterialTextureKind::Color,
            crate::engine3d::texture::MaterialTextureRole::Albedo,
            ChainPackMode::Load,
        )
    }

    /// Como `pack_cached_mip_chain`, pero acepta la textura completa: si trae la
    /// cadena BC7/BC5 del `.raiasset` no se decodifica; si no, usa sus mips RGBA.
    pub fn pack_cached_texture_chain(
        &mut self,
        cache_key: &str,
        tex: &crate::engine3d::config_3d::model_asset::MaterialTextureCpu,
    ) -> crate::engine3d::texture::TextureLayer {
        self.pack_cached_texture_chain_kind(
            cache_key,
            tex,
            crate::engine3d::texture::MaterialTextureKind::Color,
            crate::engine3d::texture::MaterialTextureRole::Albedo,
        )
    }

    /// Como `pack_cached_texture_chain`, con la semántica de la textura: los
    /// normal maps hi-res se empaquetan en el array BC5.
    pub fn pack_cached_texture_chain_kind(
        &mut self,
        cache_key: &str,
        tex: &crate::engine3d::config_3d::model_asset::MaterialTextureCpu,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
    ) -> crate::engine3d::texture::TextureLayer {
        self.pack_cached_texture_chain_with_mode(cache_key, tex, kind, role, ChainPackMode::Load)
    }

    /// Igual que `pack_cached_texture_chain_kind`, pero para el repack de un
    /// cambio de tier: una cadena que no cubre el array de bloques se sirve del
    /// array estándar en vez de recodificarse (BC7 a 4K son segundos por textura
    /// en el hilo del motor).
    pub fn pack_cached_texture_chain_for_tier_switch(
        &mut self,
        cache_key: &str,
        tex: &crate::engine3d::config_3d::model_asset::MaterialTextureCpu,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
    ) -> crate::engine3d::texture::TextureLayer {
        self.pack_cached_texture_chain_with_mode(
            cache_key,
            tex,
            kind,
            role,
            ChainPackMode::TierSwitch,
        )
    }

    fn pack_cached_texture_chain_with_mode(
        &mut self,
        cache_key: &str,
        tex: &crate::engine3d::config_3d::model_asset::MaterialTextureCpu,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
        mode: ChainPackMode,
    ) -> crate::engine3d::texture::TextureLayer {
        match tex.chain_source() {
            Some(source) => self.pack_cached_chain(cache_key, source, kind, role, mode),
            // Imagen suelta sin mips (1×1 o preview): camino RGBA de siempre.
            None => self.pack_texture_layer_kind(
                Some(cache_key),
                tex.effective_rgba(),
                tex.width,
                tex.height,
                kind,
                role,
            ),
        }
    }

    pub(crate) fn pack_cached_chain(
        &mut self,
        cache_key: &str,
        source: crate::engine3d::texture::TextureChainSource<'_>,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
        mode: ChainPackMode,
    ) -> crate::engine3d::texture::TextureLayer {
        use crate::engine3d::texture::{
            MaterialArrayTarget, TextureArray, block_array_slot_for_texture,
            layer_block_array_slot, material_array_target,
        };
        let source_side = source.side().unwrap_or(TextureArray::TEXTURE_SIZE);
        let cap = self.texture_source_cap();
        let desired = source_side.min(cap);
        // Slot de array de bloques que pide la cadena. `None` = array estándar.
        let mut desired_slot =
            if material_array_target(kind, source_side, cap) != MaterialArrayTarget::Standard {
                block_array_slot_for_texture(role, source_side, cap)
            } else {
                None
            };
        // Una cadena que no cubre el array elegido no se recodifica jamás: en el
        // cambio de tier es el congelón de segundos por textura y en una carga es
        // el mismo trabajo caro. Solo un import en caliente con RGBA puede
        // comprimir (hacia ABAJO, al lado del array) una vez.
        let block_fits = desired_slot.is_some_and(|slot| self.chain_fits_block_array(source, slot));
        let may_encode = mode == ChainPackMode::Load
            && matches!(
                source,
                crate::engine3d::texture::TextureChainSource::Rgba(_)
            );
        if desired_slot.is_some() && !block_fits && !may_encode {
            log::warn!(
                "[textura] {cache_key}: la cadena de {source_side}px no cubre el array de bloques; \
                 se sirve del array estándar (re-importa el modelo para recuperar la resolución)"
            );
            desired_slot = None;
        }
        if let Some(layer) = self.texture_path_layers.get(cache_key).copied() {
            let current_slot = layer_block_array_slot(layer);
            let current_effective = self
                .texture_cache_effective_side
                .get(cache_key)
                .copied()
                .unwrap_or(0);
            if current_effective == desired && current_slot == desired_slot {
                return layer;
            }
            if current_slot.is_some() && desired_slot.is_none() && !block_fits {
                // Baja al array estándar sin recodificar: la cadena no cubre
                // ningún array de bloques y comprimirla aquí congela el motor.
                match self.texture_array.pack_prepared_chain(&self.vulkan, source) {
                    Ok(new_layer) => {
                        self.swap_texture_layer(layer, new_layer);
                        self.texture_path_layers
                            .insert(cache_key.to_string(), new_layer);
                        self.texture_cache_source_side
                            .insert(cache_key.to_string(), source_side);
                        // El array estándar sigue al tier: su lado es
                        // `standard_array_side_for_cap(cap)`, así que la
                        // resolución efectiva es `desired`, no `min(origen, 1024)`.
                        // Registrar 1024 con tope 512 marcaba la capa como
                        // incompleta para siempre (y el repack la rebajaba en
                        // cada cambio de tier).
                        self.texture_cache_effective_side
                            .insert(cache_key.to_string(), desired);
                        return new_layer;
                    }
                    Err(error) => {
                        log::error!(
                            "[textura] no se pudo bajar {cache_key} al array estándar ({error})"
                        );
                        return layer;
                    }
                }
            }
            if let Some(current_slot) = current_slot
                && Some(current_slot) == desired_slot
            {
                // La capa cacheada solo se re-sube en su sitio si sigue dentro
                // de las empaquetadas del array: tras recrear la imagen (o si el
                // valor vino de otro array) el número de capa ya no existe.
                let packed = self
                    .block_array_mut(kind, current_slot)
                    .map(|array| array.packed_layers());
                if !packed
                    .is_some_and(|packed| crate::engine3d::texture::layer_is_packed(layer, packed))
                {
                    let new_layer = self.pack_texture_chain_layer_role(source, kind, role);
                    self.swap_texture_layer(layer, new_layer);
                    self.texture_path_layers
                        .insert(cache_key.to_string(), new_layer);
                    self.texture_cache_source_side
                        .insert(cache_key.to_string(), source_side);
                    self.texture_cache_effective_side.insert(
                        cache_key.to_string(),
                        uploaded_effective_side(new_layer, desired),
                    );
                    return new_layer;
                }
                // Misma imagen: re-subir en el mismo array sin tocar índices.
                let gpu = self.vulkan.clone();
                let result = match self.block_array_mut(kind, current_slot) {
                    Some(array) => array.reupload_chain_source(
                        &gpu,
                        crate::engine3d::texture::untag_layer(layer),
                        source,
                    ),
                    None => Err(crate::engine3d::vulkan::VulkanError::new(
                        "el array de bloques ya no existe".to_string(),
                    )),
                };
                match result {
                    Ok(()) => {
                        self.texture_cache_source_side
                            .insert(cache_key.to_string(), source_side);
                        self.texture_cache_effective_side
                            .insert(cache_key.to_string(), desired);
                    }
                    Err(error) => {
                        // Se conserva el lado efectivo anterior para reintentar en el
                        // próximo cambio de tier en vez de dar el cambio por aplicado.
                        log::error!(
                            "[textura] no se pudo re-subir {cache_key} a {desired}px ({error})"
                        );
                    }
                }
                return layer;
            }
            if current_slot.is_none() && desired_slot.is_none() {
                // Sigue en el array estándar: re-subir ahí.
                let gpu = self.vulkan.clone();
                match self
                    .texture_array
                    .reupload_chain_source(&gpu, layer, source)
                {
                    Ok(()) => {
                        self.texture_cache_source_side
                            .insert(cache_key.to_string(), source_side);
                        self.texture_cache_effective_side
                            .insert(cache_key.to_string(), desired);
                    }
                    Err(error) => {
                        log::error!(
                            "[textura] no se pudo re-subir {cache_key} al array estándar ({error})"
                        );
                    }
                }
                return layer;
            }
            // Cruce entre arrays (estándar ↔ bloques, o principal ↔ intermedio):
            // capa nueva y recambio de referencias.
            let new_layer = self.pack_texture_chain_layer_role(source, kind, role);
            self.swap_texture_layer(layer, new_layer);
            self.texture_path_layers
                .insert(cache_key.to_string(), new_layer);
            self.texture_cache_source_side
                .insert(cache_key.to_string(), source_side);
            self.texture_cache_effective_side.insert(
                cache_key.to_string(),
                uploaded_effective_side(new_layer, desired),
            );
            return new_layer;
        }
        let layer = match desired_slot {
            Some(_) => self.pack_texture_chain_layer_role(source, kind, role),
            None => match self.texture_array.pack_prepared_chain(&self.vulkan, source) {
                Ok(layer) => layer,
                Err(error) => {
                    log::error!("[textura] no se pudo subir la cadena de mips ({error})");
                    self.fallback_layer
                }
            },
        };
        if layer != self.fallback_layer {
            self.texture_path_layers
                .insert(cache_key.to_string(), layer);
        }
        self.texture_cache_source_side
            .insert(cache_key.to_string(), source_side);
        self.texture_cache_effective_side.insert(
            cache_key.to_string(),
            uploaded_effective_side(layer, desired),
        );
        layer
    }

    /// ¿La cadena encaja tal cual en el array de bloques del slot? Solo las
    /// codificadas pueden hacerlo: una cadena RGBA habría que comprimirla.
    fn chain_fits_block_array(
        &self,
        source: crate::engine3d::texture::TextureChainSource<'_>,
        slot: crate::engine3d::texture::BlockArraySlot,
    ) -> bool {
        use crate::engine3d::texture::{
            TextureChainSource, block_array_mip_levels, encoded_window_for_array,
        };
        let TextureChainSource::Encoded(chain) = source else {
            return false;
        };
        let side = match slot {
            crate::engine3d::texture::BlockArraySlot::Main => {
                crate::engine3d::texture::array_side_for_cap(self.texture_source_cap())
            }
            crate::engine3d::texture::BlockArraySlot::Mid => {
                crate::engine3d::texture::MID_TEXTURE_SIZE
            }
        };
        let block_dim = match chain.format {
            rai_engine_core::assets::TextureFormat::Astc6x6Unorm => 6,
            _ => 4,
        };
        encoded_window_for_array(
            chain.side,
            chain.levels(),
            side,
            block_array_mip_levels(side, block_dim),
        )
        .is_some()
    }

    /// Empaqueta RGBA en el array GPU; reutiliza capa si `cache_key` ya existe.
    pub fn pack_texture_layer(
        &mut self,
        cache_key: Option<&str>,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> crate::engine3d::texture::TextureLayer {
        self.pack_texture_layer_kind(
            cache_key,
            rgba,
            w,
            h,
            crate::engine3d::texture::MaterialTextureKind::Color,
            crate::engine3d::texture::MaterialTextureRole::Albedo,
        )
    }

    /// Como `pack_texture_layer`, con la semántica de la textura: un normal map
    /// hi-res sin cadena de mips también va al array BC5.
    pub fn pack_texture_layer_kind(
        &mut self,
        cache_key: Option<&str>,
        rgba: &[u8],
        w: u32,
        h: u32,
        kind: crate::engine3d::texture::MaterialTextureKind,
        role: crate::engine3d::texture::MaterialTextureRole,
    ) -> crate::engine3d::texture::TextureLayer {
        use crate::engine3d::texture::{
            MaterialArrayTarget, TextureArray, block_array_slot_for_texture,
            layer_block_array_slot, material_array_target, tag_block_layer,
        };
        if let Some(key) = cache_key
            && let Some(&layer) = self.texture_path_layers.get(key)
        {
            let cap = self.texture_source_cap();
            let side = w.max(h);
            let desired_slot =
                if material_array_target(kind, side, cap) != MaterialArrayTarget::Standard {
                    block_array_slot_for_texture(role, side, cap)
                } else {
                    None
                };
            // La capa cacheada sigue valiendo si ya está en el estándar (no se
            // comprime RGBA a BC7 en caliente: sería el congelón que el cambio
            // de tier evita) o si su array de bloques sigue siendo el del tier.
            // Una capa de bloques que el tier ya no usa se bajaría con el array,
            // que se reescala y se rellena de blanco: se re-empaqueta aquí.
            if layer_block_array_slot(layer).is_none() || desired_slot.is_some() {
                return layer;
            }
            let new_layer = self.pack_standard_texture_layer(rgba, w, h);
            self.swap_texture_layer(layer, new_layer);
            self.texture_path_layers.insert(key.to_string(), new_layer);
            self.texture_cache_source_side.insert(key.to_string(), side);
            self.texture_cache_effective_side
                .insert(key.to_string(), side.min(self.texture_array.side()));
            return new_layer;
        }
        let tex_idx = self.tex_layers.len();
        // Con tope 512/1024 una fuente 4K ya entra en el array estándar.
        let cap = self.texture_source_cap();
        let side = w.max(h);
        let target = material_array_target(kind, side, cap);
        let layer = if target != MaterialArrayTarget::Standard {
            match block_array_slot_for_texture(role, side, cap) {
                Some(slot) => {
                    // `SharedGpu` es un `Arc`: se copia para liberar el préstamo de
                    // `self` mientras `array` está prestado en exclusiva.
                    let gpu = self.vulkan.clone();
                    let mut packed = None;
                    if let Some(array) = self.block_array_mut_ensured(kind, slot) {
                        match array.pack(&gpu, rgba, w, h) {
                            Ok(layer) if layer != TextureArray::fallback_layer() => {
                                // Se devuelve la capa MARCADA: viaja por `tex_layers`,
                                // `texture_path_layers` y `part_tex_layers`, donde debe ser
                                // única frente a las capas del estándar y a las de los otros arrays
                                // con el mismo número real.
                                packed = Some(tag_block_layer(kind, slot, layer));
                            }
                            Ok(_) => {
                                log::warn!(
                                    "[textura] el array {slot:?} no tiene capas libres; \
                                     se usa el estándar"
                                );
                            }
                            Err(error) => {
                                log::error!(
                                    "[textura] no se pudo subir la textura al array {slot:?} \
                                     ({error}); se usa el estándar"
                                );
                            }
                        }
                    }
                    packed.unwrap_or_else(|| self.pack_standard_texture_layer(rgba, w, h))
                }
                None => self.pack_standard_texture_layer(rgba, w, h),
            }
        } else {
            self.pack_standard_texture_layer(rgba, w, h)
        };
        match crate::engine3d::texture::layer_block_array_slot(layer) {
            Some(crate::engine3d::texture::BlockArraySlot::Main) => {
                self.hi_res_tex_indices.insert(tex_idx);
            }
            Some(crate::engine3d::texture::BlockArraySlot::Mid) => {
                self.mid_res_tex_indices.insert(tex_idx);
            }
            None => {}
        }
        // La marca no cuenta como capa Vulkan: se desenmascara para el chequeo.
        if crate::engine3d::texture::untag_layer(layer)
            >= crate::engine3d::texture::TextureArray::MAX_LAYERS - 1
        {
            crate::engine3d::ipc::send_event(
                &crate::engine3d::ipc::EngineEvent::TextureArrayExhausted {
                    max_layers: crate::engine3d::texture::TextureArray::MAX_LAYERS,
                },
            );
        }
        if let Some(key) = cache_key
            && layer != self.fallback_layer
        {
            self.texture_path_layers.insert(key.to_string(), layer);
        }
        self.tex_layers.push(layer);
        let albedo = crate::engine3d::texture::rgba_mip0_average_linear(rgba);
        self.tex_layer_albedo.push(albedo);
        layer
    }
}
