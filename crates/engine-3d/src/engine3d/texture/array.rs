use std::collections::HashSet;

use ash::vk;

use rai_engine_core::assets::TextureFormat;

use crate::engine3d::vulkan::{GpuImage, SharedGpu, VulkanError};

use super::mips::*;
use super::types::*;

/// Array GPU `texture_2d_array`: una capa por material, UV [0,1] en el mesh.
/// El array vive en un único `GpuImage` (Vista 2D_ARRAY, todas las capas + mips).
pub struct TextureArray {
    /// Imagen que leen los descriptores. En un array de bloques con cambio de
    /// lado pendiente sigue siendo la del tier anterior hasta que el repack
    /// termina (`staged` contiene la nueva).
    image: GpuImage,
    width: u32,
    height: u32,
    max_layers: u32,
    next_layer: u32,
    /// Tope global de resolución de origen (`TextureGraphicsTier`). Toda textura
    /// que entra al array se reduce a este lado como máximo antes del resize.
    max_source_dim: u32,
    /// `R8G8B8A8_UNORM` (array estándar), `BC7_UNORM_BLOCK` (modelos) o
    /// `BC5_UNORM_BLOCK` (normal maps).
    format: vk::Format,
    /// Imagen del lado nuevo que recibe las capas del repack mientras `image`
    /// sigue enlazada. Solo la usan los arrays comprimidos: no admiten blit, así
    /// que recrear en el sitio obligaría a pintar de blanco todas las capas.
    staged: Option<GpuImage>,
    /// Capas que el repack ya subió a `staged`. Las que falten al activar son
    /// texturas que el job no cubre (embebidas del glTF) y se dejan en blanco,
    /// como hacía `resize_side` antes de diferir el enlace.
    staged_uploaded: HashSet<TextureLayer>,
    /// Capas empaquetadas de `image` cuando se creó `staged`: `next_layer` cuenta
    /// las de la imagen nueva y no sirve para copiar la enlazada.
    staged_bound_layers: u32,
    /// Imágenes ya sustituidas que se liberan unos frames después: alguna cola
    /// en vuelo puede seguir leyéndolas al terminar el repack.
    retired: Vec<(GpuImage, u8)>,
}

/// Frames que se conserva una imagen sustituida antes de destruirla.
const RETIRED_FRAMES: u8 = 3;

impl TextureArray {
    pub const TEXTURE_SIZE: u32 = 1024;
    /// Capacidad inicial: el array crece bajo demanda hasta `MAX_LAYERS`.
    pub const INITIAL_LAYERS: u32 = 32;
    /// Tope duro: el evento `TextureArrayExhausted` sigue disparándose aquí.
    pub const MAX_LAYERS: u32 = 256;

    pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
    /// Array de modelos: BC7 (bloques 4x4 de 16 B, un cuarto de memoria que RGBA8).
    pub const BC7_FORMAT: vk::Format = vk::Format::BC7_UNORM_BLOCK;
    /// Array de normales: BC5 (dos canales, mismos bloques de 16 B que BC7).
    /// El hardware devuelve los bytes crudos (BC5_UNORM no tiene variante sRGB)
    /// y el shader reconstruye la z.
    pub const BC5_FORMAT: vk::Format = vk::Format::BC5_UNORM_BLOCK;
    /// Array de modelos en Android: ASTC 6x6 LDR (16 B por bloque 6x6).
    pub const ASTC6X6_SRGB_FORMAT: vk::Format = vk::Format::ASTC_6X6_SRGB_BLOCK;
    /// Array de normales en Android: ASTC 6x6 LDR lineal.
    pub const ASTC6X6_UNORM_FORMAT: vk::Format = vk::Format::ASTC_6X6_UNORM_BLOCK;

    /// Formato de bloque para albedo/modelo según plataforma objetivo.
    pub const fn preferred_model_block_format() -> vk::Format {
        if cfg!(target_os = "android") {
            Self::ASTC6X6_SRGB_FORMAT
        } else {
            Self::BC7_FORMAT
        }
    }

    /// Formato de bloque para normales según plataforma objetivo.
    pub const fn preferred_normal_block_format() -> vk::Format {
        if cfg!(target_os = "android") {
            Self::ASTC6X6_UNORM_FORMAT
        } else {
            Self::BC5_FORMAT
        }
    }

    pub fn new(gpu: &SharedGpu) -> Result<Self, VulkanError> {
        Self::new_sized(gpu, Self::TEXTURE_SIZE, Self::INITIAL_LAYERS)
    }

    /// Crea el array estándar con el lado que pide el tier global
    /// (`standard_array_side_for_cap`): con Low son 512² por capa en vez de
    /// 1024², que se gastaban solo en escalar hacia arriba fuentes de 512.
    pub fn new_for_cap(gpu: &SharedGpu, cap: u32) -> Result<Self, VulkanError> {
        Self::new_sized(gpu, standard_array_side_for_cap(cap), Self::INITIAL_LAYERS)
    }

    /// Crea un array con lado y capacidad inicial arbitrarios. `new()` corresponde
    /// a `(TEXTURE_SIZE, INITIAL_LAYERS)`; los modelos >1024 usan `MODEL_TEXTURE_SIZE`.
    pub fn new_sized(gpu: &SharedGpu, size: u32, initial_layers: u32) -> Result<Self, VulkanError> {
        Self::new_with_format(gpu, size, initial_layers, Self::FORMAT)
    }

    /// Crea un array con formato explícito. Los formatos de bloque (`BC7_FORMAT`,
    /// `BC5_FORMAT`) solo admiten la subida completa de la cadena de mips: no se
    /// pueden blitear para generarlos en GPU.
    pub fn new_with_format(
        gpu: &SharedGpu,
        size: u32,
        initial_layers: u32,
        format: vk::Format,
    ) -> Result<Self, VulkanError> {
        let started = std::time::Instant::now();
        // La capacidad inicial es también el tope de capas de la imagen y de los
        // descriptores: nunca puede quedar en 0 ni por encima del máximo del shader.
        let initial_layers = initial_layers.clamp(1, Self::MAX_LAYERS);
        let (extent, mip_levels) = array_geometry_for(size, format);
        let image = gpu.create_image_layers(
            extent,
            initial_layers,
            mip_levels,
            format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        let created = started.elapsed();

        let mut array = Self {
            image,
            width: size,
            height: size,
            max_layers: initial_layers,
            next_layer: 0,
            max_source_dim: u32::MAX,
            format,
            staged: None,
            staged_uploaded: HashSet::new(),
            staged_bound_layers: 0,
            retired: Vec::new(),
        };
        let fill_started = std::time::Instant::now();
        array.reset(gpu)?;
        log::debug!(
            "[TextureArray] nuevo array {size}×{size} ({initial_layers} capas, {mip_levels} mips): \
             imagen {:.1} ms, capa 0 {:.1} ms",
            created.as_secs_f64() * 1000.0,
            fill_started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(array)
    }

    fn is_bc7(&self) -> bool {
        self.format == Self::BC7_FORMAT
    }

    /// Formato de bloque del array (`None` si es RGBA). Fija qué cadenas del
    /// `.raiasset` se pueden subir tal cual.
    fn block_format(&self) -> Option<TextureFormat> {
        block_format_for(self.format)
    }

    fn is_compressed(&self) -> bool {
        self.block_format().is_some()
    }

    pub fn fallback_layer() -> TextureLayer {
        0
    }

    /// Fija el tope de resolución de origen del tier global. Las capas ya
    /// empaquetadas conservan su contenido; se aplica a los siguientes
    /// `pack`/`pack_prepared_mips`/`reupload_layer`.
    pub fn set_max_source_dim(&mut self, max_source_dim: u32) {
        self.max_source_dim = max_source_dim.max(1);
    }

    pub fn max_source_dim(&self) -> u32 {
        self.max_source_dim
    }

    /// Lado actual (potencia de 2) del array (el de la imagen de trabajo).
    pub fn side(&self) -> u32 {
        self.width
    }

    /// Imagen que leen los descriptores. Mientras hay un cambio de lado
    /// pendiente es la del tier anterior, no la que recibe el repack.
    pub fn image(&self) -> &GpuImage {
        &self.image
    }

    /// Capas empaquetadas de la imagen de trabajo: los números de capa válidos
    /// para re-subir en el sitio son `1..packed_layers`.
    pub fn packed_layers(&self) -> u32 {
        self.next_layer
    }

    /// Imagen que reciben las subidas: la del lado nuevo si hay un cambio
    /// pendiente.
    fn work_image(&self) -> &GpuImage {
        self.staged.as_ref().unwrap_or(&self.image)
    }

    fn work_mips(&self) -> u32 {
        self.staged
            .as_ref()
            .map_or(self.image.mips, |image| image.mips)
    }

    /// Espera a la GPU antes de que una subida one-shot escriba en la imagen de
    /// trabajo cuando esa imagen es la enlazada a los descriptores.
    ///
    /// Con `staged` presente, `work_image()` es la imagen nueva del cambio de
    /// lado y ningún frame la muestrea todavía: escribirla no necesita espera.
    /// Sin `staged`, la subida modifica la imagen que los frames ya enviados
    /// pueden estar muestreando; la barrera del command buffer one-shot no
    /// sincroniza con esos submits anteriores, así que hay que drenar la GPU.
    fn wait_before_work_image_write(&self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        if self.staged.is_some() {
            return Ok(());
        }
        unsafe { gpu.device().device_wait_idle() }.map_err(|error| {
            crate::engine3d::vulkan::error::vk_error(
                "esperar la GPU antes de escribir el array de texturas",
                error,
            )
        })
    }

    /// `true` mientras haya una imagen nueva pendiente de enlazar: las
    /// subidas van a `staged` y los descriptores siguen leyendo la imagen
    /// anterior (sus capas aún no re-subidas están sin definir).
    pub fn has_staged_image(&self) -> bool {
        self.staged.is_some()
    }

    /// Marca una capa como subida al `staged` (si hay cambio de lado pendiente).
    fn mark_staged_uploaded(&mut self, layer: TextureLayer) {
        if self.staged.is_some() {
            self.staged_uploaded.insert(layer);
        }
    }

    /// Enlaza la imagen nueva y jubila la anterior. Solo debe llamarse cuando el
    /// repack ha subido las capas del tier: antes, las que él rellena están sin
    /// definir y se verían como basura. Las capas vivas que el job no cubre
    /// (texturas embebidas del glTF) se dejan en blanco aquí, igual que hacía
    /// `resize_side` al recrear la imagen; las que ya no referencia nadie no se
    /// tocan (`live` son las capas que el render puede muestrear).
    pub fn activate_staged(
        &mut self,
        gpu: &SharedGpu,
        live: &HashSet<TextureLayer>,
    ) -> Result<bool, VulkanError> {
        let Some(staged) = self.staged.take() else {
            return Ok(false);
        };
        let pending = staged_layers_to_fill(self.next_layer, &self.staged_uploaded, live);
        if !pending.is_empty() {
            let fill_started = std::time::Instant::now();
            let chain = white_block_chain(self.block_format(), self.width, staged.mips);
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            // Una subida para todas las capas pendientes: un staging y un submit
            // en vez de uno con su espera por capa.
            if let Err(error) = gpu.upload_block_mips_layers(&staged, &pending, &regions) {
                // Sin relleno no se puede enlazar: se restaura el cambio
                // pendiente para reintentar en el próximo frame.
                self.staged = Some(staged);
                return Err(error);
            }
            log::debug!(
                "[TextureArray] {} capas sin repack quedaron en blanco al enlazar ({:.1} ms, 1 \
                 submit): texturas que el job del tier no re-sube",
                pending.len(),
                fill_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        let retired = std::mem::replace(&mut self.image, staged);
        self.retired.push((retired, RETIRED_FRAMES));
        self.staged_uploaded.clear();
        log::debug!(
            "[TextureArray] lado {} enlazado tras el repack ({} capas)",
            self.width,
            self.next_layer
        );
        Ok(true)
    }

    /// Envejece las imágenes ya sustituidas y libera las que ninguna cola en
    /// vuelo puede estar leyendo.
    pub fn tick_retired(&mut self) {
        for (_, frames) in &mut self.retired {
            *frames = frames.saturating_sub(1);
        }
        self.retired.retain(|(_, frames)| *frames > 0);
    }

    /// Recrea la imagen con otro lado conservando capas e índices.
    ///
    /// En RGBA la imagen nueva se rellena con un blit de cada capa y sus mips,
    /// y sustituye a la anterior en el acto: el contenido es el mismo reescalado.
    ///
    /// En un array comprimido (BC7/BC5) no hay blit posible. La imagen nueva
    /// queda en `staged` y la anterior **sigue enlazada** hasta que el repack
    /// del tier termine: las capas 1..N las rellena él, así que pintarlas de
    /// blanco antes es trabajo tirado (decenas de MiB y un submit con espera
    /// por capa). Solo se rellena la capa 0, que es el fallback.
    ///
    /// Las páginas del atlas de splats se reescalan con el resto de la imagen:
    /// su rejilla es fija (16×16 tiles por capa) y el tile absorbe el cambio de
    /// lado (`worldgen::types::splat_tile_px`), así que no hay que remapear
    /// tiles ni índices.
    ///
    /// Devuelve `true` si la imagen de trabajo cambió: el llamador invalida las
    /// resoluciones efectivas de las capas de bloques para que el repack las
    /// vuelva a subir.
    pub fn resize_side(&mut self, gpu: &SharedGpu, side: u32) -> Result<bool, VulkanError> {
        let side = side.clamp(4, MODEL_TEXTURE_SIZE);
        if side == self.width {
            return Ok(false);
        }
        let old_side = self.width;
        let packed = self.next_layer;
        let started = std::time::Instant::now();
        let (extent, mip_levels) = array_geometry_for(side, self.format);
        let new_image = gpu.create_image_layers(
            extent,
            self.max_layers,
            mip_levels,
            self.format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        let created = started.elapsed();
        if self.is_compressed() {
            let fill_started = std::time::Instant::now();
            let chain = white_block_chain(self.block_format(), side, mip_levels);
            let white_bytes: usize = chain.iter().map(|(_, _, blocks)| blocks.len()).sum();
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            let layers: Vec<TextureLayer> = resize_prefilled_layers(packed).collect();
            gpu.upload_block_mips_layers(&new_image, &layers, &regions)?;
            // Si ya había una imagen nueva a medias se descarta: sus capas se
            // vuelven a subir porque el llamador invalida las resoluciones.
            if self.staged.is_none() {
                self.staged_bound_layers = packed;
            }
            // Un ciclo de tiers puede volver al lado que ya está enlazado: en ese
            // caso las capas de la imagen vieja siguen siendo válidas y se copian
            // tal cual antes de que el repack re-escriba las suyas. Sin esto,
            // `activate_staged` pintaría de blanco contenido bueno.
            let copied = new_image.extent == self.image.extent
                && self.staged_bound_layers > 0
                && mip_levels <= self.image.mips;
            if copied {
                gpu.copy_image_layers(
                    &self.image,
                    &new_image,
                    self.staged_bound_layers,
                    mip_levels,
                )?;
            }
            self.staged_uploaded.clear();
            if copied {
                self.staged_uploaded.extend(1..self.staged_bound_layers);
                log::debug!(
                    "[TextureArray] lado {side} recreado con el mismo extent: {} capas \
                     copiadas de la imagen enlazada",
                    self.staged_bound_layers
                );
            }
            if let Some(previous) = self.staged.replace(new_image) {
                drop(previous);
            }
            log::debug!(
                "[TextureArray] trabajo: lado {old_side} → {side} ({packed} capas, BC): imagen \
                 {:.1} ms, capa 0 blanca {:.1} ms ({:.1} MiB); {} capas sin rellenar (sigue \
                 enlazada la de {} hasta que el repack termine)",
                created.as_secs_f64() * 1000.0,
                fill_started.elapsed().as_secs_f64() * 1000.0,
                white_bytes as f64 / (1024.0 * 1024.0),
                packed.saturating_sub(1),
                self.image.extent.width
            );
        } else {
            // Todos los blits y todas las cadenas de mips en un único command
            // buffer: un submit y una espera para el array entero. Antes eran dos
            // submits con su espera por capa (120 para 60 capas) en el hilo del
            // motor, justo cuando se aplica el tier.
            let pairs: Vec<(TextureLayer, TextureLayer)> = resize_layer_pairs(packed).collect();
            let batch_started = std::time::Instant::now();
            gpu.blit_layers_and_mips(&self.image, &new_image, &pairs)?;
            let batch = batch_started.elapsed();
            let old = std::mem::replace(&mut self.image, new_image);
            drop(old);
            log::debug!(
                "[TextureArray] lado {old_side} → {side} ({packed} capas, RGBA): imagen {:.1} ms, \
                 blits+mips en 1 submit {:.1} ms",
                created.as_secs_f64() * 1000.0,
                batch.as_secs_f64() * 1000.0
            );
        }
        self.width = side;
        self.height = side;
        Ok(true)
    }

    pub fn reset(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        // Un reset de escena descarta el cambio de lado a medias: no hay capas
        // que conservar y el repack pendiente ya no aplica.
        self.staged = None;
        self.staged_uploaded.clear();
        self.staged_bound_layers = 0;
        self.retired.clear();
        self.width = self.image.extent.width;
        self.height = self.image.extent.height;
        // La capa 0 queda reservada al fallback blanco: `pack*` reparte desde la 1.
        // Si empezara en 0, la primera textura pisaría el fallback y `pack` devolvería
        // `fallback_layer()`, perdiendo la capa (nunca se cachea y `reupload_chain` la
        // rechaza).
        self.next_layer = 1;
        if self.is_compressed() {
            // El fallback de un array de bloques se rellena con los bloques ya
            // codificados: `upload_layer` comprimiría un RGBA 4K en CPU y eso
            // costaba segundos al crear el array de modelos en Ultra.
            // `reset` escribe en la capa 0 de la imagen enlazada: espera antes.
            self.wait_before_work_image_write(gpu)?;
            let chain = white_block_chain(self.block_format(), self.width, self.image.mips);
            let regions: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(&self.image, 0, &regions)?;
        } else {
            // El fallback debe tener el lado de ESTE array: `upload_layer` sube el buffer
            // con `self.width`/`self.height`, y un blanco de 1024 en un array 4K dejaría
            // la capa 0 a medias.
            self.upload_layer(gpu, &solid_white_rgba(self.width), 0)?;
        }
        Ok(())
    }

    pub fn pack(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<TextureLayer, VulkanError> {
        // Tope del tier global antes de inflar al lado del array.
        let (rgba, w, h) = clamp_rgba_to_max_source_dim(rgba.to_vec(), w, h, self.max_source_dim);
        // Solo el mip 0 se genera en CPU; el resto lo produce la GPU con blits.
        let base = resize_rgba_vec_to_layer(rgba, w, h, self.width, self.height);
        self.upload_layer_from_mips(gpu, &[base])
    }

    /// Sube mips RGBA ya preparados en CPU (p. ej. hilo de precarga de modelos).
    /// Se conserva el mip 0 y se regenera la cadena en GPU.
    pub fn pack_prepared_mips(
        &mut self,
        gpu: &SharedGpu,
        mips: &[Vec<u8>],
    ) -> Result<TextureLayer, VulkanError> {
        if !layer_mip_chain_valid_for_array(mips) {
            log::error!(
                "[TextureArray] mip chain inválida ({} niveles) — reconstruyendo desde mip0",
                mips.len()
            );
        }
        self.pack_prepared_chain(gpu, TextureChainSource::Rgba(mips))
    }

    /// Sube una cadena de textura (RGBA o BC7 ya codificada).
    ///
    /// El camino codificado lleva los bloques del asset tal cual: solo se usa si
    /// el array es BC7 y la cadena cubre su lado. En cualquier otro caso se
    /// decodifica el mip que pide el tier y se sigue el camino RGBA (decode →
    /// resize → encode), que es el único que puede escalar.
    pub fn pack_prepared_chain(
        &mut self,
        gpu: &SharedGpu,
        source: TextureChainSource<'_>,
    ) -> Result<TextureLayer, VulkanError> {
        if let Some(layer) = self.upload_encoded_chain(gpu, source)? {
            return Ok(layer);
        }
        let base = self.base_layer_rgba(source);
        self.upload_layer_from_mips(gpu, &[base])
    }

    /// Re-sube una capa existente desde su origen RGBA (cambio de tier en
    /// caliente). Conserva el índice de capa para no invalidar `tex_idx`.
    pub fn reupload_layer(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<(), VulkanError> {
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        let (rgba, w, h) = clamp_rgba_to_max_source_dim(rgba.to_vec(), w, h, self.max_source_dim);
        let base = resize_rgba_vec_to_layer(rgba, w, h, self.width, self.height);
        // Subida del mip y cadena de mips en un solo submit (antes eran dos y
        // el repack del tier esperaba dos veces por textura).
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_rgba_mips_and_chain(
            self.work_image(),
            layer,
            &[(self.width, self.height, &base)],
        )?;
        self.mark_staged_uploaded(layer);
        Ok(())
    }

    /// Re-sube una cadena de mips completa en una capa existente eligiendo el
    /// mip que marca el tope actual (cambio de tier en caliente, sin mover la
    /// capa de array ni invalidar `tex_idx`).
    pub fn reupload_chain(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        mips: &[Vec<u8>],
    ) -> Result<(), VulkanError> {
        self.reupload_chain_source(gpu, layer, TextureChainSource::Rgba(mips))
    }

    /// Como `reupload_chain`, admitiendo una cadena ya codificada. En un array
    /// BC7 se suben los bloques del mip que coincide con el array, sin
    /// re-comprimir: es el mismo criterio que `pack_prepared_chain`.
    pub fn reupload_chain_source(
        &mut self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        source: TextureChainSource<'_>,
    ) -> Result<(), VulkanError> {
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        if let TextureChainSource::Encoded(chain) = source
            && let Some(regions) = self.encoded_regions(chain)
        {
            self.wait_before_work_image_write(gpu)?;
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
            self.mark_staged_uploaded(layer);
            return Ok(());
        }
        let base = self.base_layer_rgba(source);
        self.upload_layer(gpu, &base, layer)
    }

    /// Copia un tile RGBA en una capa ya empaquetada (mip 0). El shader de
    /// terreno lee el splat en LOD 0, así que no hace falta regenerar mips.
    pub fn blit_layer_tile(
        &self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        x: u32,
        y: u32,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<(), VulkanError> {
        if self.is_compressed() {
            return Err(VulkanError::new(
                "blit_layer_tile necesita un array RGBA (los comprimidos no admiten tiles)"
                    .to_string(),
            ));
        }
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        if w == 0 || h == 0 || x.saturating_add(w) > self.width || y.saturating_add(h) > self.height
        {
            return Err(VulkanError::new(format!(
                "tile {w}×{h} en ({x},{y}) fuera de {}×{}",
                self.width, self.height
            )));
        }
        if !tile_data_fits(rgba.len(), w, h) {
            return Err(VulkanError::new(format!(
                "datos RGBA insuficientes para el tile {w}×{h} ({} bytes)",
                rgba.len()
            )));
        }
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_rgba_layer_region(self.work_image(), 0, layer, x, y, w, h, rgba)
    }

    fn upload_layer_from_mips(
        &mut self,
        gpu: &SharedGpu,
        mips: &[Vec<u8>],
    ) -> Result<TextureLayer, VulkanError> {
        let Some(layer) = self.allocate_layer(gpu)? else {
            return Ok(Self::fallback_layer());
        };
        self.wait_before_work_image_write(gpu)?;
        if self.is_compressed() {
            // Los formatos de bloque no admiten blits de mips: la cadena se genera
            // en CPU y se sube entera, terminando en 4×4 (ver `array_geometry_for`).
            let encoded = self.encode_chain_for_array(mips);
            let regions: Vec<(u32, u32, &[u8])> = encoded
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        } else {
            let regions: Vec<_> = mips
                .iter()
                .enumerate()
                .map(|(level, data)| {
                    (
                        (self.width >> level).max(1),
                        (self.height >> level).max(1),
                        data.as_slice(),
                    )
                })
                .collect();
            gpu.upload_rgba_mips_and_chain(self.work_image(), layer, &regions)?;
        }
        self.next_layer += 1;
        self.mark_staged_uploaded(layer);
        Ok(layer)
    }

    /// Reserva la siguiente capa libre, ampliando el array si hace falta.
    /// `None` si el array está al tope: el llamador usa la capa de fallback.
    fn allocate_layer(&mut self, gpu: &SharedGpu) -> Result<Option<TextureLayer>, VulkanError> {
        while self.next_layer >= self.max_layers {
            if self.max_layers >= Self::MAX_LAYERS {
                log::error!(
                    "[TextureArray] array lleno ({} capas) — usando fallback",
                    self.max_layers
                );
                return Ok(None);
            }
            self.ensure_capacity(gpu)?;
        }
        Ok(Some(self.next_layer))
    }

    /// Sube la cadena codificada a una capa nueva si el array y el lado encajan.
    /// `None` cuando no aplica y hay que ir por el camino RGBA.
    fn upload_encoded_chain(
        &mut self,
        gpu: &SharedGpu,
        source: TextureChainSource<'_>,
    ) -> Result<Option<TextureLayer>, VulkanError> {
        let TextureChainSource::Encoded(chain) = source else {
            return Ok(None);
        };
        let Some(regions) = self.encoded_regions(chain) else {
            return Ok(None);
        };
        let Some(layer) = self.allocate_layer(gpu)? else {
            return Ok(Some(Self::fallback_layer()));
        };
        self.wait_before_work_image_write(gpu)?;
        gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        self.next_layer += 1;
        self.mark_staged_uploaded(layer);
        Ok(Some(layer))
    }

    /// Regiones `(lado, lado, bloques)` de la cadena codificada que encajan en
    /// este array: el mip cuyo lado coincide con el array y los siguientes hasta
    /// 4×4. `None` si el array es RGBA, el formato de la cadena no coincide con
    /// el del array o la cadena es más pequeña que el array (los bloques no se
    /// pueden escalar).
    fn encoded_regions<'a>(&self, chain: &'a EncodedMipChain) -> Option<Vec<(u32, u32, &'a [u8])>> {
        if self.block_format() != Some(chain.format) {
            return None;
        }
        let (start, levels) =
            encoded_window_for_array(chain.side, chain.levels(), self.width, self.work_mips())?;
        block_regions_for_window(chain, start, levels, self.width)
    }

    /// Mip base en RGBA a la resolución del array. Con una cadena codificada
    /// solo se decodifica el nivel que pide el tier, nunca la textura entera.
    fn base_layer_rgba(&self, source: TextureChainSource<'_>) -> Vec<u8> {
        match source {
            TextureChainSource::Rgba(mips) => {
                // El tier global elige el mip más grande que no supere el tope;
                // el array fija el lado final. Así el 512/1024 del tier se aplica
                // también a las texturas horneadas, que ya traen su cadena.
                let selected = select_mip_for_cap(mips, self.max_source_dim)
                    .cloned()
                    .unwrap_or_else(|| vec![255, 255, 255, 255]);
                let (w, h) = infer_base_dimensions_from_mip0(&selected);
                resize_rgba_vec_to_layer(selected, w, h, self.width, self.height)
            }
            TextureChainSource::Encoded(chain) => {
                let Some((level, side)) = encoded_sample_level(chain, self.max_source_dim) else {
                    log::error!(
                        "[TextureArray] cadena codificada {:?} sin decodificador — se usa blanco",
                        chain.format
                    );
                    return vec![255; (self.width * self.height * 4) as usize];
                };
                let rgba = decode_block_level(chain.format, &chain.mips[level], side);
                resize_rgba_vec_to_layer(rgba, side, side, self.width, self.height)
            }
        }
    }

    /// Genera la cadena de mips desde `mips[0]` y la comprime al formato de bloque
    /// del array (BC7 o BC5).
    fn encode_chain_for_array(&self, mips: &[Vec<u8>]) -> Vec<(u32, u32, Vec<u8>)> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        let base = mips
            .first()
            .filter(|mip| mip.len() >= expected)
            .cloned()
            .unwrap_or_else(|| vec![255u8; expected]);
        let chain = generate_mip_chain_owned(base, self.width, self.height);
        let levels = self.work_mips() as usize;
        let bc7_settings = intel_tex_2::bc7::alpha_basic_settings();
        let mut encoded = Vec::with_capacity(levels);
        let mut side = self.width;
        for mip in chain.iter().take(levels) {
            let dimension = side.max(4);
            let blocks = if self.is_bc7() {
                let surface = intel_tex_2::RgbaSurface {
                    data: mip,
                    width: dimension,
                    height: dimension,
                    stride: dimension * 4,
                };
                intel_tex_2::bc7::compress_blocks(&bc7_settings, &surface)
            } else {
                // BC5: dos canales (x/y). Mismo tamaño de bloque que BC7.
                crate::engine3d::assets::bcn::encode_bc5_level(mip, dimension, dimension)
            };
            encoded.push((dimension, dimension, blocks));
            side = (side / 2).max(4);
        }
        encoded
    }

    /// Capas empaquetadas de la imagen que leen los descriptores.
    fn bound_packed_layers(&self) -> u32 {
        if self.staged.is_some() {
            self.staged_bound_layers
        } else {
            self.next_layer
        }
    }

    /// Duplica la capacidad conservando todas las capas ya empaquetadas.
    /// La copia es 1:1 (capa `i` → capa `i`), así que los `tex_idx` del ECS siguen vigentes.
    fn ensure_capacity(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        let new_capacity = next_capacity(self.max_layers);
        let started = std::time::Instant::now();

        // Sin `device_wait_idle`: `copy_image_layers` envía su copia a la misma
        // cola (en orden) y espera su fence, así que todo el trabajo anterior ya
        // terminó cuando la imagen vieja se destruye.

        // La imagen enlazada también crece: los `tex_idx` ya en uso apuntan a sus
        // capas y no pueden quedar fuera del rango que ve el shader.
        let bound_packed = self.bound_packed_layers();
        let bound_mips = self.image.mips;
        let new_bound = gpu.create_image_layers(
            self.image.extent,
            new_capacity,
            bound_mips,
            self.format,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        gpu.copy_image_layers(&self.image, &new_bound, bound_packed, bound_mips)?;
        let old = std::mem::replace(&mut self.image, new_bound);
        drop(old);

        // La de trabajo (cambio de lado pendiente) crece igual y conserva lo que
        // el repack ya le haya subido.
        if let Some(staged) = self.staged.take() {
            let new_staged = gpu.create_image_layers(
                staged.extent,
                new_capacity,
                staged.mips,
                self.format,
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC,
                vk::ImageAspectFlags::COLOR,
                "texture-array",
            )?;
            gpu.copy_image_layers(&staged, &new_staged, self.next_layer, staged.mips)?;
            self.staged = Some(new_staged);
        }

        self.max_layers = new_capacity;
        log::debug!(
            "[TextureArray] array ampliado a {new_capacity} capas ({bound_packed} enlazadas, \
             {} de trabajo) en {:.1} ms",
            self.next_layer,
            started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(())
    }

    fn upload_layer(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        layer: TextureLayer,
    ) -> Result<(), VulkanError> {
        self.wait_before_work_image_write(gpu)?;
        if self.is_compressed() {
            let encoded = self.encode_chain_for_array(&[rgba.to_vec()]);
            let regions: Vec<(u32, u32, &[u8])> = encoded
                .iter()
                .map(|(width, height, blocks)| (*width, *height, blocks.as_slice()))
                .collect();
            gpu.upload_block_mips(self.work_image(), layer, &regions)?;
        } else {
            // El pixel blanco del fallback también genera sus mips en GPU, en el
            // mismo submit que la subida.
            gpu.upload_rgba_mips_and_chain(
                self.work_image(),
                layer,
                &[(self.width, self.height, rgba)],
            )?;
        }
        self.mark_staged_uploaded(layer);
        Ok(())
    }
}
