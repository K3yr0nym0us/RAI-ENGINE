use ash::vk;

use crate::engine3d::vulkan::{GpuImage, SharedGpu, VulkanError};

/// Índice de capa en el array de texturas compartido (group 1 del shader).
pub type TextureLayer = u32;

/// Lado del array GPU reservado para albedos de modelo que superan el tamaño estándar.
/// El shader sigue leyendo la capa directa (`v_tex.x`): se enlaza un segundo set de
/// descriptores con esta imagen, sin cambiar el shader ni el índice de capa.
pub const MODEL_TEXTURE_SIZE: u32 = 4096;

/// Bit alto usado como MARCA en los valores de capa que viajan por `tex_layers`,
/// `texture_path_layers` y `part_tex_layers`. Los números de capa Vulkan reales
/// caben en 8 bits (`MAX_LAYERS = 256`), así que marcar los del array 4K evita
/// que colisionen con los legacy en búsquedas por valor (`iter().position()`).
pub const HI_RES_LAYER_TAG: u32 = 0x8000_0000;

/// Etiqueta una capa del array 4K para que sea distinta de cualquier capa legacy.
pub fn tag_hi_res_layer(layer: u32) -> u32 {
    layer | HI_RES_LAYER_TAG
}

/// Recupera el número de capa Vulkan real (sin marca).
pub fn untag_layer(layer: u32) -> u32 {
    layer & !HI_RES_LAYER_TAG
}

/// Resultado de resize + mips en CPU (precarga de modelos).
pub struct LayerMipChain {
    pub mips: Vec<Vec<u8>>,
    /// Lado de la base (potencia de 2, ≤ `MODEL_TEXTURE_SIZE`).
    pub side: u32,
}

/// Array GPU `texture_2d_array`: una capa por material, UV [0,1] en el mesh.
/// El array vive en un único `GpuImage` (Vista 2D_ARRAY, todas las capas + mips).
pub struct TextureArray {
    image: GpuImage,
    width: u32,
    height: u32,
    max_layers: u32,
    next_layer: u32,
    /// Tope global de resolución de origen (`TextureGraphicsTier`). Toda textura
    /// que entra al array se reduce a este lado como máximo antes del resize.
    max_source_dim: u32,
}

impl TextureArray {
    pub const TEXTURE_SIZE: u32 = 1024;
    /// Capacidad inicial: el array crece bajo demanda hasta `MAX_LAYERS`.
    pub const INITIAL_LAYERS: u32 = 32;
    /// Tope duro: el evento `TextureArrayExhausted` sigue disparándose aquí.
    pub const MAX_LAYERS: u32 = 256;

    pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

    pub fn new(gpu: &SharedGpu) -> Result<Self, VulkanError> {
        Self::new_sized(gpu, Self::TEXTURE_SIZE, Self::INITIAL_LAYERS)
    }

    /// Crea un array con lado y capacidad inicial arbitrarios. `new()` corresponde
    /// a `(TEXTURE_SIZE, INITIAL_LAYERS)`; los modelos >1024 usan `MODEL_TEXTURE_SIZE`.
    pub fn new_sized(gpu: &SharedGpu, size: u32, initial_layers: u32) -> Result<Self, VulkanError> {
        let (extent, mip_levels) = array_geometry(size);
        let image = gpu.create_image_layers(
            extent,
            initial_layers,
            mip_levels,
            Self::FORMAT,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;

        let mut array = Self {
            image,
            width: size,
            height: size,
            max_layers: initial_layers,
            next_layer: 0,
            max_source_dim: u32::MAX,
        };
        array.reset(gpu)?;
        Ok(array)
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

    pub fn reset(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        // La capa 0 queda reservada al fallback blanco: `pack*` reparte desde la 1.
        // Si empezara en 0, la primera textura pisaría el fallback y `pack` devolvería
        // `fallback_layer()`, perdiendo la capa (nunca se cachea y `reupload_chain` la
        // rechaza).
        self.next_layer = 1;
        // El fallback debe tener el lado de ESTE array: `upload_layer` sube el buffer
        // con `self.width`/`self.height`, y un blanco de 1024 en un array 4K dejaría
        // la capa 0 a medias.
        self.upload_layer(gpu, &solid_white_rgba(self.width), 0)?;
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

    /// Sube mips ya preparados en CPU (p. ej. hilo de precarga de modelos).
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
        // El tier global elige el mip más grande que no supere el tope; el array
        // fija el lado final. Así el 512/1024 del tier se aplica también a las
        // texturas horneadas (.raiasset), que ya traen su cadena de mips.
        let source = select_mip_for_cap(mips, self.max_source_dim)
            .cloned()
            .unwrap_or_else(|| vec![255, 255, 255, 255]);
        let (w, h) = infer_base_dimensions_from_mip0(&source);
        let base = resize_rgba_vec_to_layer(source, w, h, self.width, self.height);
        self.upload_layer_from_mips(gpu, &[base])
    }

    /// Re-sube una capa existente desde su origen RGBA (cambio de tier en
    /// caliente). Conserva el índice de capa para no invalidar `tex_idx`.
    pub fn reupload_layer(
        &self,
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
        gpu.upload_rgba_mips(&self.image, layer, &[(self.width, self.height, &base)])?;
        record_mip_chain(gpu, &self.image, layer)
    }

    /// Re-sube una cadena de mips completa en una capa existente eligiendo el
    /// mip que marca el tope actual (cambio de tier en caliente, sin mover la
    /// capa de array ni invalidar `tex_idx`).
    pub fn reupload_chain(
        &self,
        gpu: &SharedGpu,
        layer: TextureLayer,
        mips: &[Vec<u8>],
    ) -> Result<(), VulkanError> {
        if layer == 0 || layer >= self.next_layer {
            return Err(VulkanError::new(format!(
                "capa {layer} fuera de las empaquetadas (next={})",
                self.next_layer
            )));
        }
        let source = select_mip_for_cap(mips, self.max_source_dim)
            .cloned()
            .unwrap_or_else(|| vec![255, 255, 255, 255]);
        let (w, h) = infer_base_dimensions_from_mip0(&source);
        let base = resize_rgba_vec_to_layer(source, w, h, self.width, self.height);
        gpu.upload_rgba_mips(&self.image, layer, &[(self.width, self.height, &base)])?;
        record_mip_chain(gpu, &self.image, layer)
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
        gpu.upload_rgba_layer_region(&self.image, 0, layer, x, y, w, h, rgba)
    }

    fn upload_layer_from_mips(
        &mut self,
        gpu: &SharedGpu,
        mips: &[Vec<u8>],
    ) -> Result<TextureLayer, VulkanError> {
        while self.next_layer >= self.max_layers {
            if self.max_layers >= Self::MAX_LAYERS {
                log::error!(
                    "[TextureArray] array lleno ({} capas) — usando fallback",
                    self.max_layers
                );
                return Ok(Self::fallback_layer());
            }
            self.ensure_capacity(gpu)?;
        }
        let layer = self.next_layer;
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
        gpu.upload_rgba_mips(&self.image, layer, &regions)?;
        record_mip_chain(gpu, &self.image, layer)?;
        self.next_layer += 1;
        Ok(layer)
    }

    /// Duplica la capacidad conservando todas las capas ya empaquetadas.
    /// La copia es 1:1 (capa `i` → capa `i`), así que los `tex_idx` del ECS siguen vigentes.
    fn ensure_capacity(&mut self, gpu: &SharedGpu) -> Result<(), VulkanError> {
        let new_capacity = next_capacity(self.max_layers);
        let mip_levels = self.image.mips;
        let extent = self.image.extent;

        unsafe { gpu.device().device_wait_idle() }.map_err(|error| {
            VulkanError::new(format!(
                "esperar a la GPU para agrandar el array de texturas (Vulkan {error:?})"
            ))
        })?;

        let new_image = gpu.create_image_layers(
            vk::Extent2D {
                width: extent.width,
                height: extent.height,
            },
            new_capacity,
            mip_levels,
            Self::FORMAT,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::TRANSFER_SRC,
            vk::ImageAspectFlags::COLOR,
            "texture-array",
        )?;
        gpu.copy_image_layers(&self.image, &new_image, self.next_layer, mip_levels)?;

        let old = std::mem::replace(&mut self.image, new_image);
        self.max_layers = new_capacity;
        drop(old);
        log::info!(
            "[TextureArray] array ampliado a {new_capacity} capas ({} copiadas)",
            self.next_layer
        );
        Ok(())
    }

    fn upload_layer(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        layer: TextureLayer,
    ) -> Result<(), VulkanError> {
        // El pixel blanco del fallback también genera sus mips en GPU.
        gpu.upload_rgba_mips(&self.image, layer, &[(self.width, self.height, rgba)])?;
        record_mip_chain(gpu, &self.image, layer)
    }

    pub fn image(&self) -> &GpuImage {
        &self.image
    }
}

/// Cadena de mips para el bake/precarga: reutiliza `imageops` en vez de un filtro propio.
fn generate_mip_chain_owned(base: Vec<u8>, base_w: u32, base_h: u32) -> Vec<Vec<u8>> {
    let level_count = mip_level_count(base_w.max(base_h)) as usize;
    let mut chain = Vec::with_capacity(level_count);
    let mut cw = base_w;
    let mut ch = base_h;
    let mut current = base;
    for _ in 0..level_count {
        chain.push(current.clone());
        if cw <= 1 && ch <= 1 {
            break;
        }
        let nw = (cw / 2).max(1);
        let nh = (ch / 2).max(1);
        current = resize_rgba_vec_to_layer(current, cw, ch, nw, nh);
        cw = nw;
        ch = nh;
    }
    chain
}

/// Genera los mips 1..N de una capa con `vkCmdBlitImage` y deja la imagen en GENERAL.
fn record_mip_chain(
    gpu: &SharedGpu,
    image: &GpuImage,
    layer: TextureLayer,
) -> Result<(), VulkanError> {
    let levels = image.mips;
    if levels <= 1 {
        return Ok(());
    }
    let handle = image.image;
    let aspect = image.aspect;
    let base_w = image.extent.width;
    let base_h = image.extent.height;

    gpu.one_shot(move |device, command| {
        let all = vk::ImageSubresourceRange {
            aspect_mask: aspect,
            base_mip_level: 0,
            level_count: levels,
            base_array_layer: layer,
            layer_count: 1,
        };
        let barrier = |old_layout, new_layout, src_access, dst_access, range| {
            vk::ImageMemoryBarrier::default()
                .old_layout(old_layout)
                .new_layout(new_layout)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(handle)
                .subresource_range(range)
                .src_access_mask(src_access)
                .dst_access_mask(dst_access)
        };

        // GENERAL (mip 0 ya subido) -> TRANSFER_SRC_OPTIMAL para toda la capa.
        let to_src = barrier(
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
            vk::AccessFlags::TRANSFER_READ,
            all,
        );
        unsafe {
            device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_src],
            );
        }

        for mip in 0..levels - 1 {
            let dst_range = vk::ImageSubresourceRange {
                aspect_mask: aspect,
                base_mip_level: mip + 1,
                level_count: 1,
                base_array_layer: layer,
                layer_count: 1,
            };
            let to_dst = barrier(
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::AccessFlags::TRANSFER_READ,
                vk::AccessFlags::TRANSFER_WRITE,
                dst_range,
            );
            unsafe {
                device.cmd_pipeline_barrier(
                    command,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[to_dst],
                );
            }

            let blit = vk::ImageBlit {
                src_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: aspect,
                    mip_level: mip,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                src_offsets: [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: (base_w >> mip).max(1) as i32,
                        y: (base_h >> mip).max(1) as i32,
                        z: 1,
                    },
                ],
                dst_subresource: vk::ImageSubresourceLayers {
                    aspect_mask: aspect,
                    mip_level: mip + 1,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                dst_offsets: [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: (base_w >> (mip + 1)).max(1) as i32,
                        y: (base_h >> (mip + 1)).max(1) as i32,
                        z: 1,
                    },
                ],
            };
            unsafe {
                device.cmd_blit_image(
                    command,
                    handle,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    handle,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }

            // El destino pasa a ser la fuente del siguiente blit.
            let back_to_src = barrier(
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::TRANSFER_READ,
                dst_range,
            );
            unsafe {
                device.cmd_pipeline_barrier(
                    command,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[back_to_src],
                );
            }
        }

        let to_general = barrier(
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::ImageLayout::GENERAL,
            vk::AccessFlags::TRANSFER_READ,
            vk::AccessFlags::SHADER_READ,
            all,
        );
        unsafe {
            device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_general],
            );
        }
    })
}

/// Valida una cadena de mips cuadrada de cualquier lado (≤ `MODEL_TEXTURE_SIZE`)
/// y devuelve el lado de la base.
pub fn layer_mip_chain_base_side(mips: &[Vec<u8>]) -> Option<u32> {
    let mip0 = mips.first()?;
    let pixels = mip0.len() / 4;
    if pixels == 0 {
        return None;
    }
    let side = (pixels as f64).sqrt().round() as u32;
    if side == 0
        || (side as usize) * (side as usize) != pixels
        || side > MODEL_TEXTURE_SIZE
        || mips.len() != mip_level_count(side) as usize
    {
        return None;
    }
    let mut current = side;
    for mip in mips {
        if mip.len() != (current as usize) * (current as usize) * 4 {
            return None;
        }
        current = (current / 2).max(1);
    }
    Some(side)
}

pub fn layer_mip_chain_valid_for_array(mips: &[Vec<u8>]) -> bool {
    layer_mip_chain_base_side(mips).is_some()
}

/// Reduce un RGBA para que su lado mayor no supere `max_dim` (aspecto intacto).
pub fn clamp_rgba_to_max_source_dim(
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    max_dim: u32,
) -> (Vec<u8>, u32, u32) {
    let max_dim = max_dim.max(1);
    let longest = w.max(h);
    if longest <= max_dim || w == 0 || h == 0 {
        return (rgba, w, h);
    }
    let scale = max_dim as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let out = image::RgbaImage::from_raw(w, h, rgba)
        .map(|img| {
            image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle).into_raw()
        })
        .unwrap_or_else(|| vec![255; (nw as usize * nh as usize * 4).max(4)]);
    (out, nw, nh)
}

/// Mip más grande cuya resolución no supera `cap`; el último si todos la superan.
fn select_mip_for_cap(mips: &[Vec<u8>], cap: u32) -> Option<&Vec<u8>> {
    let mut fallback = None;
    for mip in mips {
        let (w, h) = infer_base_dimensions_from_mip0(mip);
        fallback = Some(mip);
        if w.max(h) <= cap.max(1) {
            return Some(mip);
        }
    }
    fallback
}

fn infer_base_dimensions_from_mip0(mip0: &[u8]) -> (u32, u32) {
    let pixels = (mip0.len() / 4).max(1) as u32;
    let side = (pixels as f64).sqrt().round() as u32;
    if side * side * 4 == mip0.len() as u32 {
        (side, side)
    } else {
        (1, 1)
    }
}

fn mip_level_count(size: u32) -> u32 {
    (u32::BITS - size.leading_zeros()).max(1)
}

/// Geometría pura (sin GPU) de un array cuadrado: extent y niveles de mip.
/// La usa `new_sized` para crear la imagen y los tests para comprobar el tamaño.
fn array_geometry(size: u32) -> (vk::Extent2D, u32) {
    (
        vk::Extent2D {
            width: size,
            height: size,
        },
        mip_level_count(size),
    )
}

/// Siguiente capacidad del array (potencias de 2, tope duro `MAX_LAYERS`).
/// Duplica siempre: el array 4K arranca en 4 capas y saltar directo a 256
/// reservaría ~20 GiB de VRAM.
fn next_capacity(current: u32) -> u32 {
    let next = current.saturating_mul(2).max(2);
    next.min(TextureArray::MAX_LAYERS)
}

fn resize_rgba_vec_to_layer(rgba: Vec<u8>, w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let expected = (tw * th * 4) as usize;
    if w == tw && h == th && rgba.len() == expected {
        return rgba;
    }
    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
        let resized = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle);
        return resized.into_raw();
    }
    vec![255; expected]
}

/// Resize a la resolución de origen (cuadrada, hasta `MODEL_TEXTURE_SIZE`) + mips.
/// Conserva 2K/4K para que el tier global pueda elegir el mip al subir a GPU.
pub fn build_layer_mip_chain_timed(rgba: Vec<u8>, w: u32, h: u32) -> LayerMipChain {
    let started = std::time::Instant::now();
    let side = w.max(h).clamp(1, MODEL_TEXTURE_SIZE);
    let base = resize_rgba_vec_to_layer(rgba, w, h, side, side);
    let mips = generate_mip_chain_owned(base, side, side);
    log::info!(
        "[Textura] cadena de mips {side}×{side} ({} niveles) en {} ms",
        mips.len(),
        started.elapsed().as_millis()
    );
    LayerMipChain { mips, side }
}

/// Mip con lado ≤ 256 (o el último) para estimar el albedo medio sin recorrer 4K.
pub fn albedo_sample_mip(mips: &[Vec<u8>]) -> Option<&[u8]> {
    mips.iter()
        .find(|mip| (mip.len() / 4) <= 256 * 256)
        .or_else(|| mips.last())
        .map(Vec::as_slice)
}

fn solid_white_rgba(size: u32) -> Vec<u8> {
    resize_rgba_vec_to_layer(vec![255, 255, 255, 255], 1, 1, size, size)
}

/// Promedio RGB mip0 (sRGB bytes → linear aproximado).
pub fn rgba_mip0_average_linear(mip0: &[u8]) -> [f32; 3] {
    if mip0.len() < 4 {
        return [1.0, 1.0, 1.0];
    }
    let px = mip0.len() / 4;
    if px == 0 {
        return [1.0, 1.0, 1.0];
    }
    let mut r = 0u64;
    let mut g = 0u64;
    let mut b = 0u64;
    for i in 0..px {
        let o = i * 4;
        r += mip0[o] as u64;
        g += mip0[o + 1] as u64;
        b += mip0[o + 2] as u64;
    }
    let n = px as f64;
    [
        (r as f64 / n / 255.0) as f32,
        (g as f64 / n / 255.0) as f32,
        (b as f64 / n / 255.0) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_capacity_doubles_until_hard_cap() {
        assert_eq!(next_capacity(TextureArray::INITIAL_LAYERS), 64);
        assert_eq!(next_capacity(64), 128);
        assert_eq!(next_capacity(128), TextureArray::MAX_LAYERS);
        // Array 4K: nunca salta de 4 directo a 256 (≈20 GiB de VRAM).
        assert_eq!(next_capacity(4), 8);
        assert_eq!(next_capacity(8), 16);
        assert_eq!(next_capacity(16), 32);
    }

    #[test]
    fn layer_mip_chain_accepts_any_power_of_two_side() {
        for side in [64u32, 512, 1024, 2048, MODEL_TEXTURE_SIZE] {
            let mips = generate_mip_chain_owned(solid_white_rgba(side), side, side);
            assert_eq!(layer_mip_chain_base_side(&mips), Some(side));
            assert!(layer_mip_chain_valid_for_array(&mips));
        }
    }

    #[test]
    fn layer_mip_chain_rejects_incomplete_chains() {
        let mut mips = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
        assert_eq!(layer_mip_chain_base_side(&mips), Some(256));
        mips.pop();
        assert_eq!(layer_mip_chain_base_side(&mips), None);
        // Mip intermedio con tamaño incorrecto.
        let mut broken = generate_mip_chain_owned(solid_white_rgba(256), 256, 256);
        broken[2].push(0);
        assert_eq!(layer_mip_chain_base_side(&broken), None);
    }

    #[test]
    fn build_layer_mip_chain_preserves_native_side_up_to_4k() {
        let chain = build_layer_mip_chain_timed(vec![255u8; 2048 * 2048 * 4], 2048, 2048);
        assert_eq!(chain.side, 2048);
        assert_eq!(chain.mips[0].len(), 2048 * 2048 * 4);
        // Una fuente pequeña no se infla.
        let small = build_layer_mip_chain_timed(vec![255u8; 64 * 64 * 4], 64, 64);
        assert_eq!(small.side, 64);
    }

    #[test]
    fn albedo_sample_mip_avoids_walking_the_full_4k_mip() {
        let mips = generate_mip_chain_owned(solid_white_rgba(4096), 4096, 4096);
        let sample = albedo_sample_mip(&mips).expect("mip para albedo");
        let pixels = sample.len() / 4;
        let side = (pixels as f64).sqrt() as u32;
        assert!(side <= 256, "lado {side} > 256");
    }

    #[test]
    fn next_capacity_never_exceeds_max_layers() {
        assert_eq!(
            next_capacity(TextureArray::MAX_LAYERS),
            TextureArray::MAX_LAYERS
        );
        assert_eq!(next_capacity(256), 256);
        assert_eq!(next_capacity(300), TextureArray::MAX_LAYERS);
    }

    #[test]
    fn new_sized_model_array_geometry_is_4k_with_13_mips() {
        let (extent, mips) = array_geometry(MODEL_TEXTURE_SIZE);
        assert_eq!(MODEL_TEXTURE_SIZE, 4096);
        assert_eq!(extent.width, 4096);
        assert_eq!(extent.height, 4096);
        assert_eq!(mips, 13);
    }

    #[test]
    fn reset_white_pixel_uses_the_array_size() {
        let white = solid_white_rgba(MODEL_TEXTURE_SIZE);
        assert_eq!(
            white.len(),
            (MODEL_TEXTURE_SIZE * MODEL_TEXTURE_SIZE * 4) as usize
        );
        assert!(white.iter().all(|&b| b == 255));

        // El array por defecto sigue generando un blanco de 1024².
        let white = solid_white_rgba(TextureArray::TEXTURE_SIZE);
        assert_eq!(
            white.len(),
            (TextureArray::TEXTURE_SIZE * TextureArray::TEXTURE_SIZE * 4) as usize
        );
        assert!(white.iter().all(|&b| b == 255));
    }

    #[test]
    fn hi_res_layer_tag_is_inverse_and_unique() {
        let legacy_layer = 1u32;
        let tagged = tag_hi_res_layer(legacy_layer);
        assert_eq!(untag_layer(tagged), legacy_layer);
        assert_eq!(untag_layer(legacy_layer), legacy_layer);
        assert!(tagged & HI_RES_LAYER_TAG != 0);
        assert_eq!(legacy_layer & HI_RES_LAYER_TAG, 0);
        // Una capa 4K etiquetada nunca compara igual que una legacy con el mismo
        // número de capa real: los dos arrays empiezan a contar en 0.
        assert_ne!(tagged, legacy_layer);
        assert_ne!(tagged, 0);
        assert!(
            untag_layer(tagged) < TextureArray::MAX_LAYERS,
            "la capa desenmascarada debe seguir siendo un índice Vulkan válido"
        );
    }

    #[test]
    fn clamp_rgba_keeps_small_textures_untouched() {
        let rgba = vec![7u8; 64 * 32 * 4];
        let (out, w, h) = clamp_rgba_to_max_source_dim(rgba.clone(), 64, 32, 1024);
        assert_eq!((w, h), (64, 32));
        assert_eq!(out, rgba);
    }

    #[test]
    fn clamp_rgba_scales_the_longest_side_to_the_cap() {
        let rgba = vec![255u8; 2048 * 1024 * 4];
        let (out, w, h) = clamp_rgba_to_max_source_dim(rgba, 2048, 1024, 512);
        assert_eq!((w, h), (512, 256));
        assert_eq!(out.len(), (512 * 256 * 4) as usize);
    }

    #[test]
    fn select_mip_for_cap_picks_the_largest_mip_under_the_cap() {
        let mips = vec![
            vec![0u8; 1024 * 1024 * 4],
            vec![0u8; 512 * 512 * 4],
            vec![0u8; 256 * 256 * 4],
        ];
        assert_eq!(
            select_mip_for_cap(&mips, 2048).map(Vec::len),
            Some(1024 * 1024 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 1024).map(Vec::len),
            Some(1024 * 1024 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 512).map(Vec::len),
            Some(512 * 512 * 4)
        );
        assert_eq!(
            select_mip_for_cap(&mips, 128).map(Vec::len),
            Some(256 * 256 * 4)
        );
    }

    #[test]
    fn default_new_keeps_1024_geometry() {
        // `new()` delega en `new_sized` con estos dos valores.
        assert_eq!(TextureArray::TEXTURE_SIZE, 1024);
        assert_eq!(TextureArray::INITIAL_LAYERS, 32);
        let (extent, mips) = array_geometry(TextureArray::TEXTURE_SIZE);
        assert_eq!(extent.width, 1024);
        assert_eq!(extent.height, 1024);
        assert_eq!(mips, 11);
    }
}
