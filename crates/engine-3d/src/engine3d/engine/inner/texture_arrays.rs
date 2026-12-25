use std::collections::HashSet;

use super::State;

impl State {
    pub fn texture_layer_for(&self, tex_idx: usize) -> crate::engine3d::texture::TextureLayer {
        self.tex_layers
            .get(tex_idx)
            .copied()
            .unwrap_or(self.fallback_layer)
    }

    /// Array del que lee el albedo un `tex_idx`: principal (lado del tier),
    /// intermedio (2048) o estándar.
    pub fn albedo_array_for(&self, tex_idx: usize) -> crate::engine3d::texture::AlbedoArray {
        use crate::engine3d::texture::AlbedoArray;
        if self.hi_res_tex_indices.contains(&tex_idx) {
            AlbedoArray::Main
        } else if self.mid_res_tex_indices.contains(&tex_idx) {
            AlbedoArray::Mid
        } else {
            AlbedoArray::Standard
        }
    }

    /// Tope de resolución de origen para TODAS las texturas del motor
    /// (modelos GLB, `.raiasset`, procedurales y terreno del worldgen).
    pub fn texture_source_cap(&self) -> u32 {
        self.graphics_texture_tier.max_dimension()
    }

    /// Propaga el tier global a los arrays de texturas. Los arrays ajustan su
    /// **lado** al tope del tier: tenerlo fijo obligaba a escalar hacia arriba
    /// cada textura (una fuente de 512 en un array de 1024 ocupa 4× de VRAM y no
    /// gana detalle).
    ///
    /// El array estándar conserva el contenido con un blit y se sustituye en el
    /// acto: todos los blits y mips van en un único submit. Los arrays de bloques
    /// (BC7/BC5) no admiten blit: `resize_side` deja la imagen nueva en espera y
    /// la anterior sigue enlazada hasta que el repack del tier termine
    /// (`activate_staged_block_arrays`).
    pub fn apply_texture_source_cap(&mut self) {
        let started = std::time::Instant::now();
        let cap = self.texture_source_cap();
        self.texture_array.set_max_source_dim(cap);
        let side = crate::engine3d::texture::standard_array_side_for_cap(cap);
        if let Err(error) = self.texture_array.resize_side(&self.vulkan, side) {
            log::error!("[textura] no se pudo ajustar el array estándar a {side} px: {error}");
        }
        // Los arrays de bloques se recrean al cambiar de lado y sus capas hay que
        // re-subirlas aunque el lado pedido coincida con el que tenían (un asset
        // cacheado en 2K en un tier de 4K). `resize_side` dice si cambió.
        let mut block_rebuilt = false;
        if let Some(array) = self.model_texture_array.as_mut() {
            array.set_max_source_dim(cap);
            match array.resize_side(&self.vulkan, cap) {
                Ok(changed) => block_rebuilt |= changed,
                Err(error) => {
                    log::error!(
                        "[textura] no se pudo ajustar el array de modelos a {cap} px: {error}"
                    )
                }
            }
        }
        // El intermedio es de 2048 fijo: su razón de ser es no escalar hacia
        // arriba cuando el tier pide 4K y la fuente trae 2K.
        for array in [
            self.mid_model_texture_array.as_mut(),
            self.mid_normal_texture_array.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            array.set_max_source_dim(cap);
            match array.resize_side(&self.vulkan, crate::engine3d::texture::MID_TEXTURE_SIZE) {
                Ok(changed) => block_rebuilt |= changed,
                Err(error) => {
                    log::error!(
                        "[textura] no se pudo ajustar el array intermedio a 2048 px: {error}"
                    )
                }
            }
        }
        if let Some(array) = self.normal_texture_array.as_mut() {
            array.set_max_source_dim(cap);
            let side = crate::engine3d::texture::array_side_for_cap(cap);
            match array.resize_side(&self.vulkan, side) {
                Ok(changed) => block_rebuilt |= changed,
                Err(error) => {
                    log::error!(
                        "[textura] no se pudo ajustar el array de normales a {side} px: {error}"
                    )
                }
            }
        }
        // Un cambio de tope puede mover capas entre el array principal y el
        // intermedio aunque su lado efectivo no cambie (2K en ambos): se olvida
        // la resolución efectiva siempre para que el repack las reubique.
        self.invalidate_block_array_layer_cache();
        log::debug!(
            "[textura] arrays ajustados al tope {cap} px en {:.1} ms (blits+mips del array \
             estándar en un submit, bloques re-subidos={block_rebuilt})",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    /// Capas que el render puede muestrear ahora mismo: `tex_layers` (todas las
    /// mallas llegan por su `tex_idx`), las capas directas de cada binding y las
    /// de la caché (el re-apuntado posterior al enlace las puede volver a usar).
    /// Es la lista con la que `activate_staged` decide qué capas merecen relleno.
    fn live_texture_layers(&self) -> HashSet<crate::engine3d::texture::TextureLayer> {
        let mut live: HashSet<_> = self.tex_layers.iter().copied().collect();
        live.extend(self.texture_path_layers.values().copied());
        live.extend(
            [self.parkour_wall_layer, self.ball_layer]
                .into_iter()
                .flatten(),
        );
        for binding in self.model_animation_bindings.values() {
            live.insert(binding.tex_layer);
            live.extend(binding.part_tex_layers.iter().copied());
            for layers in [
                &binding.part_mr_tex_layers,
                &binding.part_ao_tex_layers,
                &binding.part_emissive_tex_layers,
                &binding.part_normal_tex_layers,
            ] {
                live.extend(layers.iter().copied().filter(|&layer| layer != u32::MAX));
            }
        }
        live
    }

    /// Enlaza las imágenes nuevas de los arrays de bloques cuando el repack ya
    /// subió las capas del tier. Hasta aquí seguía enlazada la imagen del tier
    /// anterior: no se vio ni blanco ni contenido mezclado. Las capas vivas que
    /// el job no cubre se dejan en blanco al enlazar (mismo aspecto que antes).
    pub fn activate_staged_block_arrays(&mut self) {
        use crate::engine3d::texture::{
            BlockArraySlot, MaterialTextureKind, NORMAL_ARRAY_LAYER_TAG, layer_block_array_slot,
            untag_layer,
        };
        // `SharedGpu` es un `Arc`: se copia para liberar el préstamo de `self`.
        let gpu = self.vulkan.clone();
        let live = self.live_texture_layers();
        // Una capa viva de un array concreto: su marca de slot coincide y, en
        // los normales, también la de semántica (el número real es único dentro
        // de cada array).
        let live_for = |kind: MaterialTextureKind, slot: BlockArraySlot| {
            live.iter()
                .filter(|&&layer| {
                    layer_block_array_slot(layer) == Some(slot)
                        && (kind == MaterialTextureKind::Normal)
                            == (layer & NORMAL_ARRAY_LAYER_TAG != 0)
                })
                .map(|&layer| untag_layer(layer))
                .collect::<HashSet<u32>>()
        };
        for (name, kind, slot, array) in [
            (
                "modelos",
                MaterialTextureKind::Color,
                BlockArraySlot::Main,
                self.model_texture_array.as_mut(),
            ),
            (
                "modelos intermedio",
                MaterialTextureKind::Color,
                BlockArraySlot::Mid,
                self.mid_model_texture_array.as_mut(),
            ),
            (
                "normales",
                MaterialTextureKind::Normal,
                BlockArraySlot::Main,
                self.normal_texture_array.as_mut(),
            ),
            (
                "normales intermedio",
                MaterialTextureKind::Normal,
                BlockArraySlot::Mid,
                self.mid_normal_texture_array.as_mut(),
            ),
        ] {
            let Some(array) = array else { continue };
            let live_layers = live_for(kind, slot);
            if let Err(error) = array.activate_staged(&gpu, &live_layers) {
                log::error!("[textura] no se pudo enlazar el array de {name}: {error}")
            }
        }
    }

    /// Libera las imágenes sustituidas cuando ya no puede quedar ninguna cola en
    /// vuelo leyéndolas. Se llama una vez por frame.
    pub fn tick_texture_array_retirement(&mut self) {
        self.texture_array.tick_retired();
        for array in [
            self.model_texture_array.as_mut(),
            self.mid_model_texture_array.as_mut(),
            self.normal_texture_array.as_mut(),
            self.mid_normal_texture_array.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            array.tick_retired();
        }
    }

    /// Olvida la resolución efectiva de las capas que viven en los arrays de
    /// bloques: la imagen de trabajo se acaba de recrear y `pack_cached_chain`
    /// debe volver a subirlas desde el asset del tier (si no, las daría por
    /// buenas y se quedarían sin definir).
    fn invalidate_block_array_layer_cache(&mut self) {
        use crate::engine3d::texture::layer_block_array_slot;
        let stale: Vec<String> = self
            .texture_path_layers
            .iter()
            .filter(|&(_, &layer)| layer_block_array_slot(layer).is_some())
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.texture_cache_effective_side.remove(key);
        }
    }

    /// Crea bajo demanda el array de modelos con el lado del tier aplicado.
    pub(super) fn ensure_model_texture_array(&mut self) {
        if self.model_texture_array.is_some() {
            return;
        }
        let side = crate::engine3d::texture::array_side_for_cap(self.texture_source_cap());
        // BC7 ACTIVO: el array de modelos vive en `BC7_UNORM_BLOCK` (16 B por
        // bloque 4×4, un cuarto de VRAM que RGBA8). La subida se verificó leyendo
        // de vuelta con `vkCmdCopyImageToBuffer`: los bloques en la imagen eran
        // idénticos a los comprimidos (0 bytes distintos en los 5 mips). Ojo al
        // depurar un modelo invisible: el pipeline opaque descarta todo fragmento
        // con `alpha < 0.98` (forward.frag), así que una subida corrupta no se ve
        // "mal", no se ve nada.
        // El `.raiasset` también guarda BC7 (5.1), que da el −68 % en disco.
        match crate::engine3d::texture::TextureArray::new_with_format(
            &self.vulkan,
            side,
            4,
            crate::engine3d::texture::TextureArray::preferred_model_block_format(),
        ) {
            Ok(mut array) => {
                array.set_max_source_dim(self.texture_source_cap());
                self.model_texture_array = Some(array);
            }
            Err(error) => {
                log::error!(
                    "[textura] no se pudo crear el array 4K ({error}); se usa el array estándar"
                );
            }
        }
    }

    /// Crea bajo demanda el array de normales en BC5, con el mismo lado que el de
    /// modelos. Solo lo piden los normal maps por encima de `TEXTURE_SIZE`: con
    /// tier Low (≤ 1024) no se crea y todo sigue en el array estándar RGBA.
    pub(super) fn ensure_normal_texture_array(&mut self) {
        if self.normal_texture_array.is_some() {
            return;
        }
        use crate::engine3d::texture::TextureArray;
        let side = crate::engine3d::texture::array_side_for_cap(self.texture_source_cap());
        match TextureArray::new_with_format(
            &self.vulkan,
            side,
            4,
            TextureArray::preferred_normal_block_format(),
        ) {
            Ok(mut array) => {
                array.set_max_source_dim(self.texture_source_cap());
                self.normal_texture_array = Some(array);
            }
            Err(error) => {
                log::error!(
                    "[textura] no se pudo crear el array de normales ({error}); \
                     los normal maps se quedan en el array estándar"
                );
            }
        }
    }

    /// Crea bajo demanda el array intermedio BC7 (2048) para las cadenas que no
    /// caben en el principal del tier sin escalarlas hacia arriba.
    pub(super) fn ensure_mid_model_texture_array(&mut self) {
        if self.mid_model_texture_array.is_some() {
            return;
        }
        let side = crate::engine3d::texture::MID_TEXTURE_SIZE;
        match crate::engine3d::texture::TextureArray::new_with_format(
            &self.vulkan,
            side,
            4,
            crate::engine3d::texture::TextureArray::preferred_model_block_format(),
        ) {
            Ok(mut array) => {
                array.set_max_source_dim(self.texture_source_cap());
                self.mid_model_texture_array = Some(array);
            }
            Err(error) => {
                log::error!(
                    "[textura] no se pudo crear el array intermedio 2K ({error}); \
                     la cadena se queda en el array estándar"
                );
            }
        }
    }

    /// Crea bajo demanda el array intermedio BC5 (2048) de normal maps.
    pub(super) fn ensure_mid_normal_texture_array(&mut self) {
        if self.mid_normal_texture_array.is_some() {
            return;
        }
        use crate::engine3d::texture::TextureArray;
        let side = crate::engine3d::texture::MID_TEXTURE_SIZE;
        match TextureArray::new_with_format(
            &self.vulkan,
            side,
            4,
            TextureArray::preferred_normal_block_format(),
        ) {
            Ok(mut array) => {
                array.set_max_source_dim(self.texture_source_cap());
                self.mid_normal_texture_array = Some(array);
            }
            Err(error) => {
                log::error!(
                    "[textura] no se pudo crear el array intermedio de normales ({error}); \
                     el normal map se queda en el array estándar"
                );
            }
        }
    }

    /// Array de bloques de una semántica de material y un slot, si ya existe.
    pub(super) fn block_array_mut(
        &mut self,
        kind: crate::engine3d::texture::MaterialTextureKind,
        slot: crate::engine3d::texture::BlockArraySlot,
    ) -> Option<&mut crate::engine3d::texture::TextureArray> {
        use crate::engine3d::texture::{BlockArraySlot, MaterialTextureKind};
        match (kind, slot) {
            (MaterialTextureKind::Color, BlockArraySlot::Main) => self.model_texture_array.as_mut(),
            (MaterialTextureKind::Color, BlockArraySlot::Mid) => {
                self.mid_model_texture_array.as_mut()
            }
            (MaterialTextureKind::Normal, BlockArraySlot::Main) => {
                self.normal_texture_array.as_mut()
            }
            (MaterialTextureKind::Normal, BlockArraySlot::Mid) => {
                self.mid_normal_texture_array.as_mut()
            }
        }
    }

    /// Asegura el array del slot y lo devuelve.
    pub(super) fn block_array_mut_ensured(
        &mut self,
        kind: crate::engine3d::texture::MaterialTextureKind,
        slot: crate::engine3d::texture::BlockArraySlot,
    ) -> Option<&mut crate::engine3d::texture::TextureArray> {
        use crate::engine3d::texture::{BlockArraySlot, MaterialTextureKind};
        match (kind, slot) {
            (MaterialTextureKind::Color, BlockArraySlot::Main) => self.ensure_model_texture_array(),
            (MaterialTextureKind::Color, BlockArraySlot::Mid) => {
                self.ensure_mid_model_texture_array()
            }
            (MaterialTextureKind::Normal, BlockArraySlot::Main) => {
                self.ensure_normal_texture_array()
            }
            (MaterialTextureKind::Normal, BlockArraySlot::Mid) => {
                self.ensure_mid_normal_texture_array()
            }
        }
        self.block_array_mut(kind, slot)
    }
}
