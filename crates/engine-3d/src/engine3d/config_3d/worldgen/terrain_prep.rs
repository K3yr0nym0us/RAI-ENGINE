use rai_engine_core::texture_library::{TERRAIN_LAYERS, TerrainLayer};

impl crate::engine3d::engine::State {
    /// Lanza (si no corre ya) el hilo `rai-terrain-prep`: decodifica las
    /// fotos 4K de la librería y las reduce al lado del array fuera del hilo principal.
    /// Con la base ya empaquetada en GPU (o el hilo en curso) no hace nada,
    /// así que generar dos veces en la sesión no repite el trabajo.
    pub(super) fn worldgen_launch_terrain_prep(&mut self) {
        if !terrain_prep_should_launch(
            self.worldgen.material_base,
            self.worldgen.terrain_prep_rx.is_some(),
        ) {
            return;
        }
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        self.worldgen.terrain_prep_token = self.worldgen.terrain_prep_token.wrapping_add(1);
        let token = self.worldgen.terrain_prep_token;
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-prep".into())
            .spawn(move || {
                let result = decode_terrain_layers(cap, side);
                let _ = tx.send((token, result));
            });
        match spawned {
            Ok(_) => {
                self.worldgen.terrain_prep_rx = Some(rx);
            }
            Err(error) => {
                log::warn!("[worldgen] no se pudo lanzar el hilo de texturas de terreno: {error}");
            }
        }
    }

    /// Descarta una preparación de texturas en curso: se suelta el receptor
    /// (el hilo de fondo termina al intentar enviar) y el token deja de
    /// coincidir con cualquier resultado aún en vuelo.
    pub(super) fn worldgen_invalidate_terrain_prep(&mut self) {
        self.worldgen.terrain_prep_token = self.worldgen.terrain_prep_token.wrapping_add(1);
        self.worldgen.terrain_prep_rx = None;
    }

    /// Recoge el resultado del hilo de texturas si ya está y lo sube a GPU.
    /// Sin resultado todavía no hace nada: nunca espera al hilo de fondo.
    pub(super) fn worldgen_poll_terrain_prep(&mut self) {
        let received = {
            let Some(rx) = self.worldgen.terrain_prep_rx.as_ref() else {
                return;
            };
            rx.try_recv()
        };
        match received {
            Ok((token, result)) => {
                self.worldgen.terrain_prep_rx = None;
                if token != self.worldgen.terrain_prep_token {
                    return;
                }
                match result {
                    Ok(layers) => self.pack_terrain_material_layers(layers),
                    Err(message) => log::warn!("[worldgen] {message}"),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.worldgen.terrain_prep_rx = None;
                log::warn!("[worldgen] el hilo de texturas de terreno terminó sin resultado");
            }
        }
    }

    /// Sube a GPU Grass, Dirt, Clay, Sand, Stone, Snow y Mud ya preparados
    /// en fondo, en ese orden y en un solo tick (las capas deben quedar
    /// seguidas: entre la de aislamiento y Forest no puede empaquetar nada más).
    /// El 4K ya se descartó al preparar: de lejos el GPU usa un mip pequeño.
    fn pack_terrain_material_layers(&mut self, layers: Vec<Vec<Vec<u8>>>) {
        if self.worldgen.material_base.is_some() || layers.len() != TERRAIN_LAYERS.len() {
            return;
        }
        // Capa 0 = checker del editor. Grass es la primera foto: si queda al lado,
        // un sampler LINEAR mezcla ambas y la pradera se ve a cuadros.
        if !self.pack_terrain_isolation_layer() {
            return;
        }
        let mut base_layers = [0u32; 8];
        for (index, prepared) in layers.iter().enumerate() {
            let name = TERRAIN_LAYERS[index].name;
            let Ok(layer) = self
                .texture_array
                .pack_prepared_mips(&self.vulkan, prepared)
            else {
                log::warn!("[worldgen] no se pudo subir {name}");
                return;
            };
            if index == 0 && layer == crate::engine3d::texture::TextureArray::fallback_layer() {
                log::warn!("[worldgen] Grass no puede usar la capa 0 (checker del editor)");
                return;
            }
            base_layers[index] = layer;
            log::info!(
                "[worldgen] {name} quedó en la capa {layer} (GPU {} + mips)",
                self.texture_array.side()
            );
        }
        let consecutive = base_layers.windows(2).all(|pair| pair[1] == pair[0] + 1);
        if !consecutive {
            log::warn!("[worldgen] las texturas de terreno no quedaron en capas seguidas");
            return;
        }
        self.worldgen.material_base = Some(base_layers[0]);
    }

    /// Lanza el hilo que prepara las fotos de terreno capa a capa para
    /// re-aplicar el tier: decodifica y reduce cada foto en fondo y entrega
    /// los resultados por un canal acotado (1) para que el hilo principal
    /// suba **una** capa por paso del job, sin decodificar las 7 en el frame.
    /// `None` si no hay base empaquetada
    /// (el terreno sigue como está, igual que antes).
    pub fn launch_terrain_tier_prep(
        &mut self,
    ) -> Option<std::sync::mpsc::Receiver<PreparedTerrainTierLayer>> {
        self.worldgen.material_base?;
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-tier-prep".to_string())
            .spawn(move || {
                for (index, layer) in TERRAIN_LAYERS.iter().enumerate() {
                    let mips = prepare_terrain_layer(layer, cap, side);
                    if tx.send(PreparedTerrainTierLayer { index, mips }).is_err() {
                        break;
                    }
                }
            });
        match spawned {
            Ok(_) => Some(rx),
            Err(error) => {
                log::warn!(
                    "[worldgen] no se pudo lanzar el hilo de preparación de terreno del tier: {error}"
                );
                None
            }
        }
    }

    /// Re-sube **una** capa de terreno ya preparada en fondo, reutilizando su
    /// capa del atlas (`material_base + index`) para no invalidar `tex_idx`
    /// ni agotar `tex_layers`. Consume la cadena completa por
    /// `reupload_chain`, que elige el mip según el tope vivo y lo reescala
    /// al lado vivo del array: una preparación lanzada con otro tier no se
    /// sube a ciegas. Si la capa falló al prepararse o al subirse se avisa
    /// y conserva su contenido anterior; las demás siguen.
    pub fn upload_prepared_terrain_tier_layer(&mut self, prepared: PreparedTerrainTierLayer) {
        let Some(base) = self.worldgen.material_base else {
            return;
        };
        let Some(name) = TERRAIN_LAYERS.get(prepared.index).map(|layer| layer.name) else {
            return;
        };
        let mips = match prepared.mips {
            Ok(mips) => mips,
            Err(message) => {
                log::warn!("[worldgen] no se pudo preparar {name} para el tier: {message}");
                return;
            }
        };
        if let Err(error) =
            self.texture_array
                .reupload_chain(&self.vulkan, base + prepared.index as u32, &mips)
        {
            log::warn!("[worldgen] no se pudo re-aplicar el tier a {name}: {error}");
        }
    }

    /// Reserva una capa verde entre el checker y Grass para que no sean vecinas.
    fn pack_terrain_isolation_layer(&mut self) -> bool {
        const PAD: [u8; 4] = [79, 133, 61, 255];
        let fallback = crate::engine3d::texture::TextureArray::fallback_layer();
        for _ in 0..2 {
            match self.texture_array.pack(&self.vulkan, &PAD, 1, 1) {
                Ok(layer) if layer != fallback => return true,
                Ok(_) => continue,
                Err(error) => {
                    log::warn!(
                        "[worldgen] no se pudo reservar el aislamiento del terreno: {error}"
                    );
                    return false;
                }
            }
        }
        log::warn!("[worldgen] no quedó capa libre para aislar Grass del checker");
        false
    }

    /// Textura de fallback compartida (checker) si la DLL no entrega albedo.
    pub(super) fn worldgen_ensure_fallback_texture(&mut self) -> usize {
        if let Some(tex_idx) = self.worldgen.fallback_tex_idx {
            return tex_idx;
        }
        let tex_idx = self.pack_scene_checker_texture();
        self.worldgen.fallback_tex_idx = Some(tex_idx);
        tex_idx
    }
}

/// Una foto de terreno preparada en fondo para re-aplicar el tier: su
/// índice en `TERRAIN_LAYERS` y su cadena de mips completa
/// (mip 0 → 1×1), lista para subir (o el motivo del fallo de esa capa).
pub struct PreparedTerrainTierLayer {
    pub index: usize,
    pub mips: Result<Vec<Vec<u8>>, String>,
}

/// ¿Hay que lanzar el hilo de preparación de texturas de terreno? Solo con
/// la base aún sin empaquetar y sin preparación en curso: con la base ya en
/// GPU, generar otra vez en la sesión no repite el trabajo.
pub(super) fn terrain_prep_should_launch(material_base: Option<u32>, loading: bool) -> bool {
    material_base.is_none() && !loading
}

/// ¿Siguen las texturas de terreno en preparación? Mientras tanto el tick
/// retiene las subidas de chunks: sin base en GPU el terreno saldría con el
/// sombreado de modelo en vez del splat del plugin.
pub(super) fn terrain_prep_pending(material_base: Option<u32>, loading: bool) -> bool {
    material_base.is_none() && loading
}

/// Deja una foto preparada como **cadena de mips completa** de `side`×`side`
/// hasta 1×1, graduada al color de la capa: réplica del trabajo CPU de
/// `TextureArray::pack` para el mip 0 (tope del tier + resize Triangle al lado
/// del array) más los niveles generados aquí, en fondo, con el mismo generador
/// 2×2 (`generate_mip_chain_owned`) que usa el camino comprimido. La cadena
/// completa es lo que el validador de `pack_prepared_mips` acepta sin entrar
/// en su rama de error; la subida regenera la cadena en GPU desde el mip 0.
pub(super) fn build_terrain_chain(
    image: &image::RgbaImage,
    layer: &TerrainLayer,
    cap: u32,
    side: u32,
) -> Vec<Vec<u8>> {
    let (width, height) = image.dimensions();
    let (clamped, clamped_w, clamped_h) = crate::engine3d::texture::clamp_rgba_to_max_source_dim(
        image.as_raw().clone(),
        width,
        height,
        cap,
    );
    let mut base = if clamped_w == side && clamped_h == side {
        clamped
    } else if let Some(img) = image::RgbaImage::from_raw(clamped_w, clamped_h, clamped) {
        image::imageops::resize(&img, side, side, image::imageops::FilterType::Triangle).into_raw()
    } else {
        vec![255; (side * side * 4) as usize]
    };
    layer.grade(&mut base);
    crate::engine3d::texture::generate_mip_chain_owned(base, side, side)
}

/// Colour map of a layer's library material, ready to resize.
pub(super) fn decode_library_colour(layer: &TerrainLayer) -> Result<image::RgbaImage, String> {
    let path = layer
        .library_material()
        .and_then(|material| material.color_path())
        .ok_or_else(|| format!("falta la textura de librería {}", layer.material))?;
    crate::engine3d::assets::image_decode::decode_image_file(&path)
        .map(|image| image.to_rgba8())
        .ok_or_else(|| {
            format!(
                "no se pudo abrir {}: imagen inválida o fuera de los límites de decodificación",
                path.display()
            )
        })
}

pub(super) fn prepare_terrain_layer(
    layer: &TerrainLayer,
    cap: u32,
    side: u32,
) -> Result<Vec<Vec<u8>>, String> {
    Ok(build_terrain_chain(
        &decode_library_colour(layer)?,
        layer,
        cap,
        side,
    ))
}

/// Las capas de terreno en el orden de `TERRAIN_LAYERS`. Corre en el hilo
/// `rai-terrain-prep`: cada material se decodifica una vez (en paralelo) y
/// las capas que lo comparten se preparan también en paralelo.
pub(crate) fn decode_terrain_layers(cap: u32, side: u32) -> Result<Vec<Vec<Vec<u8>>>, String> {
    fn join<T>(handle: std::thread::ScopedJoinHandle<'_, Result<T, String>>) -> Result<T, String> {
        handle
            .join()
            .unwrap_or_else(|_| Err("pánico al decodificar el terreno".to_string()))
    }
    let images = std::thread::scope(|scope| {
        let mut sources = std::collections::HashMap::new();
        for layer in &TERRAIN_LAYERS {
            sources
                .entry(layer.material)
                .or_insert_with(|| scope.spawn(move || decode_library_colour(layer)));
        }
        sources
            .into_iter()
            .map(|(material, handle)| Ok((material, join(handle)?)))
            .collect::<Result<std::collections::HashMap<_, _>, String>>()
    })?;
    let images = &images;
    std::thread::scope(|scope| {
        let handles: Vec<_> = TERRAIN_LAYERS
            .iter()
            .map(|layer| {
                scope.spawn(move || {
                    let image = images
                        .get(layer.material)
                        .ok_or("material de terreno sin decodificar")?;
                    Ok(build_terrain_chain(image, layer, cap, side))
                })
            })
            .collect();
        handles.into_iter().map(join).collect()
    })
}
