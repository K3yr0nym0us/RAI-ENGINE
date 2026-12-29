use rai_engine_core::texture_library::{TERRAIN_LAYERS, TerrainLayer};

use super::surface::SurfaceTextures;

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
        let normals = terrain_normals_enabled(self.graphics_texture_tier);
        self.worldgen.terrain_prep_token = self.worldgen.terrain_prep_token.wrapping_add(1);
        let token = self.worldgen.terrain_prep_token;
        let own = self.worldgen.surface_textures.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-prep".into())
            .spawn(move || {
                let result = decode_terrain_layers(cap, side, normals, &own);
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
                    // El tier subió mientras se preparaban: faltan los normales.
                    Ok(layers)
                        if terrain_normals_enabled(self.graphics_texture_tier)
                            && layers.iter().any(|layer| layer.normal.is_none()) =>
                    {
                        self.worldgen_launch_terrain_prep();
                    }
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
    /// Cada capa de color lleva la rugosidad en alfa. Los normales, si el tier
    /// los pide, ocupan otras ocho capas seguidas (`normal_base`).
    fn pack_terrain_material_layers(&mut self, layers: Vec<TerrainLayerChains>) {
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
                .pack_prepared_mips(&self.vulkan, &prepared.colour)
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
        if layers.iter().all(|layer| layer.normal.is_some()) && self.reserve_terrain_normal_layers()
        {
            for (index, prepared) in layers.iter().enumerate() {
                if let Some(mips) = &prepared.normal {
                    self.reupload_terrain_normal(index, mips);
                }
            }
        }
    }

    /// Reserva ocho capas seguidas para los normales, planas hasta recibir su
    /// mapa. `false` si el array no las puede dar: el terreno queda sin relieve.
    fn reserve_terrain_normal_layers(&mut self) -> bool {
        if self.worldgen.normal_base.is_some() {
            return true;
        }
        const FLAT: [u8; 4] = [128, 128, 255, 255];
        let mut first = None;
        for index in 0..TERRAIN_LAYERS.len() as u32 {
            match self.texture_array.pack(&self.vulkan, &FLAT, 1, 1) {
                Ok(layer) if layer != 0 && layer == *first.get_or_insert(layer) + index => {}
                _ => {
                    log::warn!("[worldgen] sin capas para el relieve del terreno");
                    return false;
                }
            }
        }
        self.worldgen.normal_base = first;
        true
    }

    fn reupload_terrain_normal(&mut self, index: usize, mips: &[Vec<u8>]) {
        let Some(base) = self.worldgen.normal_base else {
            return;
        };
        if let Err(error) =
            self.texture_array
                .reupload_chain(&self.vulkan, base + index as u32, mips)
        {
            log::warn!("[worldgen] no se pudo subir un normal del terreno: {error}");
        }
    }

    /// Lanza el hilo que prepara las fotos de terreno capa a capa para
    /// re-aplicar el tier: decodifica y reduce cada foto en fondo y entrega
    /// los resultados por un canal acotado (1) para que el hilo principal
    /// suba **una** capa por paso del job. Devuelve también cuántas entregas
    /// esperar (color y, si el tier los pide, normales).
    /// `None` si no hay base empaquetada
    /// (el terreno sigue como está, igual que antes).
    pub fn launch_terrain_tier_prep(
        &mut self,
    ) -> Option<(std::sync::mpsc::Receiver<PreparedTerrainTierLayer>, usize)> {
        self.worldgen.material_base?;
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        let normals = terrain_normals_enabled(self.graphics_texture_tier)
            && self.reserve_terrain_normal_layers();
        let count = TERRAIN_LAYERS.len() * if normals { 2 } else { 1 };
        let own = self.worldgen.surface_textures.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("rai-terrain-tier-prep".to_string())
            .spawn(move || {
                for (index, layer) in TERRAIN_LAYERS.iter().enumerate() {
                    let prepared = prepare_surface_layer(layer, &own, cap, side, normals);
                    let (colour, normal) = match prepared {
                        Ok(chains) => (Ok(chains.colour), chains.normal.map(Ok)),
                        Err(error) => (Err(error.clone()), normals.then_some(Err(error))),
                    };
                    let normal = normal.map(|mips| (index + TERRAIN_LAYERS.len(), mips));
                    for (index, mips) in std::iter::once((index, colour)).chain(normal) {
                        if tx.send(PreparedTerrainTierLayer { index, mips }).is_err() {
                            return;
                        }
                    }
                }
            });
        match spawned {
            Ok(_) => Some((rx, count)),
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
        let layers = TERRAIN_LAYERS.len();
        if prepared.index >= layers * 2 {
            return;
        }
        let name = TERRAIN_LAYERS[prepared.index % layers].name;
        let mips = match prepared.mips {
            Ok(mips) => mips,
            Err(message) => {
                log::warn!("[worldgen] no se pudo preparar {name} para el tier: {message}");
                return;
            }
        };
        if prepared.index >= layers {
            self.reupload_terrain_normal(prepared.index - layers, &mips);
        } else if let Err(error) =
            self.texture_array
                .reupload_chain(&self.vulkan, base + prepared.index as u32, &mips)
        {
            log::warn!("[worldgen] no se pudo re-aplicar el tier a {name}: {error}");
        }
    }

    /// Cambia las fotos propias de nieve y lodo. Con las capas ya en GPU (o
    /// en preparación) las vuelve a decodificar en fondo.
    pub fn set_surface_textures(&mut self, snow: Option<String>, mud: Option<String>) {
        let own = SurfaceTextures::new(snow, mud);
        if own == self.worldgen.surface_textures {
            return;
        }
        self.worldgen.surface_textures = own;
        // El re-aplicado del tier en curso lleva las fotos anteriores.
        if let Some(job) = self.texture_tier_job.as_mut() {
            job.restart_terrain_phase();
        }
        if self.worldgen.terrain_prep_rx.is_some() {
            self.worldgen_invalidate_terrain_prep();
            self.worldgen_launch_terrain_prep();
            return;
        }
        if self.worldgen.material_base.is_none() {
            return;
        }
        let cap = self.texture_source_cap();
        let side = self.texture_array.side();
        let normals = self.worldgen.normal_base.is_some();
        let own = self.worldgen.surface_textures.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("rai-surface-prep".into())
            .spawn(move || {
                for (index, layer) in TERRAIN_LAYERS.iter().enumerate() {
                    if !SurfaceTextures::covers(layer.name) {
                        continue;
                    }
                    let (colour, normal) =
                        match prepare_surface_layer(layer, &own, cap, side, normals) {
                            Ok(chains) => (Ok(chains.colour), chains.normal.map(Ok)),
                            Err(error) => (Err(error), None),
                        };
                    let normal = normal.map(|mips| (index + TERRAIN_LAYERS.len(), mips));
                    for (index, mips) in std::iter::once((index, colour)).chain(normal) {
                        if tx.send(PreparedTerrainTierLayer { index, mips }).is_err() {
                            return;
                        }
                    }
                }
            });
        match spawned {
            Ok(_) => self.worldgen.surface_prep_rx = Some(rx),
            Err(error) => {
                log::warn!("[worldgen] no se pudo preparar la nieve y el lodo: {error}");
            }
        }
    }

    /// Sube las capas de nieve y lodo que ya estén, sin esperar al hilo.
    pub(super) fn worldgen_poll_surface_prep(&mut self) {
        let Some(rx) = self.worldgen.surface_prep_rx.take() else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(prepared) => self.upload_prepared_terrain_tier_layer(prepared),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
        self.worldgen.surface_prep_rx = Some(rx);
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
/// índice en `TERRAIN_LAYERS` (los normales van a continuación de los
/// colores) y su cadena de mips completa (mip 0 → 1×1), lista para subir (o el motivo del fallo de esa capa).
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

/// Cadenas de mips completas (mip 0 → 1×1) de una capa de terreno.
pub(crate) struct TerrainLayerChains {
    /// RGB: color de la capa; alfa: rugosidad.
    pub colour: Vec<Vec<u8>>,
    /// Normal tangente (OpenGL); `None` si el tier no usa relieve.
    pub normal: Option<Vec<Vec<u8>>>,
}

/// El relieve es lo único que el nivel ligero (textura `Low` o Android) deja
/// fuera: la rugosidad viaja en el alfa del color y no cuesta memoria.
pub(crate) const fn terrain_normals_enabled(
    tier: crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier,
) -> bool {
    !cfg!(target_os = "android")
        && !matches!(
            tier,
            crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier::Low
        )
}

/// Capas base de color y de normales en un solo `f32` para `depth_plane.w`
/// (`color + 256 * normal`; las capas del array no pasan de 255). `forward.frag`
/// lo separa; normal 0 = sin relieve.
pub(crate) fn terrain_layer_code(colour: Option<u32>, normal: Option<u32>) -> f32 {
    match colour {
        Some(colour) => (colour + 256 * normal.unwrap_or(0)) as f32,
        None => 0.0,
    }
}

/// Distancias (inicio, fin) entre las que el relieve del terreno se desvanece:
/// las del LOD. Con el LOD apagado no hay desvanecido (`[0, 0]`).
pub(crate) fn terrain_detail_fade(lod_enabled: bool, lod1_m: f32, lod2_m: f32) -> [f32; 2] {
    match lod_enabled {
        true => [lod1_m, lod2_m.max(lod1_m + 10.0)],
        false => [0.0, 0.0],
    }
}

/// Lleva una imagen al lado del array: tope del tier y resize Triangle, igual
/// que `TextureArray::pack`.
fn fit_to_layer(image: image::RgbaImage, cap: u32, side: u32) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let (clamped, clamped_w, clamped_h) = crate::engine3d::texture::clamp_rgba_to_max_source_dim(
        image.into_raw(),
        width,
        height,
        cap,
    );
    if clamped_w == side && clamped_h == side {
        clamped
    } else if let Some(img) = image::RgbaImage::from_raw(clamped_w, clamped_h, clamped) {
        image::imageops::resize(&img, side, side, image::imageops::FilterType::Triangle).into_raw()
    } else {
        vec![255; (side * side * 4) as usize]
    }
}

fn decode_map(path: &std::path::Path) -> Result<image::RgbaImage, String> {
    crate::engine3d::assets::image_decode::decode_image_file(path)
        .map(|image| image.into_rgba8())
        .ok_or_else(|| {
            format!(
                "no se pudo abrir {}: imagen inválida o fuera de los límites de decodificación",
                path.display()
            )
        })
}

/// Decodifica y reduce los mapas de una capa, uno cada vez para acotar la
/// memoria. Los mips se generan aquí, en fondo, con el generador 2×2 del camino
/// comprimido; la cadena completa es lo que `pack_prepared_mips` acepta sin
/// entrar en su rama de error.
pub(super) fn prepare_terrain_layer(
    layer: &TerrainLayer,
    cap: u32,
    side: u32,
    normals: bool,
) -> Result<TerrainLayerChains, String> {
    let sources = layer
        .library_material()
        .and_then(|material| material.sources())
        .ok_or_else(|| format!("falta la textura de librería {}", layer.material))?;
    let chain = |base| crate::engine3d::texture::generate_mip_chain_owned(base, side, side);
    let mut colour = fit_to_layer(decode_map(&sources.color)?, cap, side);
    layer.grade(&mut colour);
    let roughness = fit_to_layer(decode_map(&sources.roughness)?, cap, side);
    for (pixel, rough) in colour
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(roughness.as_chunks::<4>().0)
    {
        pixel[3] = rough[0];
    }
    let normal = match normals {
        true => Some(chain(fit_to_layer(decode_map(&sources.normal)?, cap, side))),
        false => None,
    };
    Ok(TerrainLayerChains {
        colour: chain(colour),
        normal,
    })
}

/// Como [`prepare_terrain_layer`], con la foto propia de la capa si la tiene:
/// sin graduar, con la rugosidad de la librería y sin su relieve. Si no se
/// puede abrir, queda la de la librería.
pub(super) fn prepare_surface_layer(
    layer: &TerrainLayer,
    own: &SurfaceTextures,
    cap: u32,
    side: u32,
    normals: bool,
) -> Result<TerrainLayerChains, String> {
    let mut chains = prepare_terrain_layer(layer, cap, side, normals)?;
    let Some(path) = own.path(layer.name) else {
        return Ok(chains);
    };
    let mut colour = match decode_map(path) {
        Ok(image) => fit_to_layer(image, cap, side),
        Err(error) => {
            log::warn!(
                "[worldgen] {} usa la textura de librería: {error}",
                layer.name
            );
            return Ok(chains);
        }
    };
    let chain = |base| crate::engine3d::texture::generate_mip_chain_owned(base, side, side);
    if let Some(library) = chains.colour.first() {
        for (pixel, rough) in colour
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(library.as_chunks::<4>().0)
        {
            pixel[3] = rough[3];
        }
    }
    chains.colour = chain(colour);
    if chains.normal.is_some() {
        let flat = [128, 128, 255, 255].repeat((side * side) as usize);
        chains.normal = Some(chain(flat));
    }
    Ok(chains)
}

/// Las capas de terreno en el orden de `TERRAIN_LAYERS`, preparadas en
/// paralelo. Corre en el hilo `rai-terrain-prep`.
pub(crate) fn decode_terrain_layers(
    cap: u32,
    side: u32,
    normals: bool,
    own: &SurfaceTextures,
) -> Result<Vec<TerrainLayerChains>, String> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = TERRAIN_LAYERS
            .iter()
            .map(|layer| scope.spawn(move || prepare_surface_layer(layer, own, cap, side, normals)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err("pánico al decodificar el terreno".to_string()))
            })
            .collect()
    })
}
