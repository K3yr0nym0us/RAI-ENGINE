use super::super::*;
use super::buffers::{GpuBuffer, GpuImage};
use super::mip_chain::{
    MipChainLayer, RgbaUploadStep, align_up, block_staging_plan, cmd_image_barrier_subresource,
    record_mip_chain_step, rgba_upload_and_chain_plan,
};

impl SharedGpu {
    /// Sube una cadena completa de mips de una capa con un único staging buffer y un único submit.
    ///
    /// Cada tupla de `mips` es `(ancho, alto, rgba)`; el nivel de mip es el índice de la tupla.
    pub fn upload_rgba_mips(
        &self,
        image: &GpuImage,
        layer: u32,
        mips: &[(u32, u32, &[u8])],
    ) -> Result<(), VulkanError> {
        self.upload_rgba_mips_at(image, 0, layer, mips)
    }

    fn upload_rgba_mips_at(
        &self,
        image: &GpuImage,
        first_mip: u32,
        layer: u32,
        mips: &[(u32, u32, &[u8])],
    ) -> Result<(), VulkanError> {
        if mips.is_empty() {
            return Ok(());
        }
        let (staging, regions, range) =
            self.build_rgba_mips_staging(image, first_mip, layer, mips)?;
        let image_handle = image.image;
        self.one_shot(move |device, command| {
            cmd_image_barrier_subresource(
                device,
                command,
                image_handle,
                range,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::SHADER_READ,
                vk::AccessFlags::TRANSFER_WRITE,
            );
            unsafe {
                device.cmd_copy_buffer_to_image(
                    command,
                    staging.buffer,
                    image_handle,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &regions,
                );
            }
            cmd_image_barrier_subresource(
                device,
                command,
                image_handle,
                range,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
        })?;
        Ok(())
    }

    /// Sube los mips RGBA de una capa y regenera su cadena (`mip 1..N`) en el
    /// **mismo** command buffer: un solo submit y una sola espera por textura.
    ///
    /// Antes el repack del tier hacía dos one-shot por capa (`upload_rgba_mips`
    /// seguido de `record_mip_chain`), y cada uno espera al fence: eran dos
    /// submits y dos bloqueos del hilo del motor por textura.
    pub fn upload_rgba_mips_and_chain(
        &self,
        image: &GpuImage,
        layer: u32,
        mips: &[(u32, u32, &[u8])],
    ) -> Result<(), VulkanError> {
        if mips.is_empty() {
            return Ok(());
        }
        if layer >= image.layers {
            return Err(VulkanError::new(format!(
                "capa fuera de rango al subir mips: {layer}/{}",
                image.layers
            )));
        }
        let (staging, regions, range) = self.build_rgba_mips_staging(image, 0, layer, mips)?;
        let image_handle = image.image;
        let aspect = image.aspect;
        let extent = image.extent;
        let levels = image.mips;
        let plan = rgba_upload_and_chain_plan(levels);
        self.one_shot(move |device, command| {
            for step in plan {
                match step {
                    RgbaUploadStep::UploadStart => cmd_image_barrier_subresource(
                        device,
                        command,
                        image_handle,
                        range,
                        vk::ImageLayout::GENERAL,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::AccessFlags::SHADER_READ,
                        vk::AccessFlags::TRANSFER_WRITE,
                    ),
                    RgbaUploadStep::Copy => unsafe {
                        device.cmd_copy_buffer_to_image(
                            command,
                            staging.buffer,
                            image_handle,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            &regions,
                        );
                    },
                    // Vuelta a GENERAL: la cadena de mips toma la capa entera
                    // como origen en `GENERAL` y su primer paso espera eso.
                    RgbaUploadStep::UploadEnd => cmd_image_barrier_subresource(
                        device,
                        command,
                        image_handle,
                        range,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::ImageLayout::GENERAL,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::AccessFlags::SHADER_READ,
                    ),
                    RgbaUploadStep::Chain(step) => record_mip_chain_step(
                        device,
                        command,
                        MipChainLayer {
                            image: image_handle,
                            aspect,
                            extent,
                            levels,
                            layer,
                        },
                        step,
                    ),
                }
            }
        })
    }

    /// Empaqueta en un staging host-visible los mips RGBA de una capa. Devuelve
    /// el buffer, las regiones de copia y el rango de la imagen que cubren.
    fn build_rgba_mips_staging(
        &self,
        image: &GpuImage,
        first_mip: u32,
        layer: u32,
        mips: &[(u32, u32, &[u8])],
    ) -> Result<
        (
            GpuBuffer,
            Vec<vk::BufferImageCopy>,
            vk::ImageSubresourceRange,
        ),
        VulkanError,
    > {
        let offset_align = (self.inner.limits.optimal_buffer_copy_offset_alignment as usize).max(1);
        let row_align = (self.inner.limits.optimal_buffer_copy_row_pitch_alignment as usize).max(4);
        let mut packed: Vec<u8> = Vec::new();
        let mut regions = Vec::with_capacity(mips.len());
        for (level, &(width, height, rgba)) in mips.iter().enumerate() {
            let w = width.max(1);
            let h = height.max(1);
            let row_bytes = (w as usize).checked_mul(4).ok_or_else(|| {
                VulkanError::new("mip demasiado ancho para el staging".to_string())
            })?;
            let needed = row_bytes.checked_mul(h as usize).ok_or_else(|| {
                VulkanError::new("mip demasiado grande para el staging".to_string())
            })?;
            if rgba.len() < needed {
                return Err(VulkanError::new(format!(
                    "mip {} incompleto: {} bytes, se esperaban {needed}",
                    first_mip as usize + level,
                    rgba.len()
                )));
            }
            let pitch = align_up(row_bytes, row_align);
            let offset = align_up(packed.len(), offset_align);
            if offset > packed.len() {
                packed.resize(offset, 0);
            }
            let start = packed.len();
            let total = pitch
                .checked_mul(h as usize)
                .ok_or_else(|| VulkanError::new("staging de mips desbordado".to_string()))?;
            let end = start
                .checked_add(total)
                .ok_or_else(|| VulkanError::new("staging de mips desbordado".to_string()))?;
            packed.resize(end, 0);
            for row in 0..h as usize {
                let src = row * row_bytes;
                let dst = start + row * pitch;
                packed[dst..dst + row_bytes].copy_from_slice(&rgba[src..src + row_bytes]);
            }
            regions.push(
                vk::BufferImageCopy::default()
                    .buffer_offset(offset as u64)
                    .buffer_row_length((pitch / 4) as u32)
                    .buffer_image_height(h)
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: image.aspect,
                        mip_level: first_mip + level as u32,
                        base_array_layer: layer,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: w,
                        height: h,
                        depth: 1,
                    }),
            );
        }
        let staging = self.create_buffer_with_data(
            &packed,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            "tex-mips-staging",
        )?;
        let range = vk::ImageSubresourceRange {
            aspect_mask: image.aspect,
            base_mip_level: first_mip,
            level_count: mips.len() as u32,
            base_array_layer: layer,
            layer_count: 1,
        };
        Ok((staging, regions, range))
    }

    /// Sube una cadena de mips comprimida (bloques 4×4 de 16 B: BC7 o BC5) a una
    /// capa del array. Todos los niveles deben ser múltiplos de 4 px: los formatos
    /// comprimidos no admiten blits, así que la cadena se sube completa y no se
    /// regenera en GPU.
    pub fn upload_block_mips(
        &self,
        image: &GpuImage,
        layer: u32,
        mips: &[(u32, u32, &[u8])],
    ) -> Result<(), VulkanError> {
        self.upload_block_mips_layers(image, &[layer], mips)
    }

    /// Sube la misma cadena de bloques a varias capas con un único staging y un
    /// solo submit. El relleno blanco de un array 4K deja de ser un
    /// `upload_block_mips` con su submit y su espera por capa.
    ///
    /// Un staging por regiones: los datos se escriben DIRECTOS en la memoria
    /// mapeada (sin `Vec` intermedio) y todos los niveles de todas las capas
    /// comparten los mismos offsets.
    pub fn upload_block_mips_layers(
        &self,
        image: &GpuImage,
        layers: &[u32],
        mips: &[(u32, u32, &[u8])],
    ) -> Result<(), VulkanError> {
        if mips.is_empty() || layers.is_empty() {
            return Ok(());
        }
        for &layer in layers {
            if layer >= image.layers {
                return Err(VulkanError::new(format!(
                    "capa fuera de rango al subir bloques: {layer}/{}",
                    image.layers
                )));
            }
        }
        let offset_align = (self.inner.limits.optimal_buffer_copy_offset_alignment as usize).max(1);
        let (staging_size, plan) = block_staging_plan(mips, offset_align)?;
        let mut staging = self.create_buffer(
            staging_size as u64,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            "tex-block-staging",
        )?;
        for (level, &(offset, needed)) in plan.iter().enumerate() {
            staging.write(offset, &mips[level].2[..needed])?;
        }

        let mut regions = Vec::with_capacity(layers.len() * mips.len());
        for &layer in layers {
            for (level, &(offset, _)) in plan.iter().enumerate() {
                let (width, height, _) = mips[level];
                regions.push(
                    vk::BufferImageCopy::default()
                        .buffer_offset(offset as u64)
                        // 0 = filas empaquetadas al ancho de `image_extent`, que en
                        // formatos comprimidos se mide en texels y debe ser múltiplo
                        // del bloque.
                        .buffer_row_length(0)
                        .buffer_image_height(0)
                        .image_subresource(vk::ImageSubresourceLayers {
                            aspect_mask: image.aspect,
                            mip_level: level as u32,
                            base_array_layer: layer,
                            layer_count: 1,
                        })
                        .image_extent(vk::Extent3D {
                            width,
                            height,
                            depth: 1,
                        }),
                );
            }
        }
        let image_handle = image.image;
        let aspect = image.aspect;
        let levels = mips.len() as u32;
        let layers = layers.to_vec();
        self.one_shot(move |device, command| {
            let range_of = |layer: u32| vk::ImageSubresourceRange {
                aspect_mask: aspect,
                base_mip_level: 0,
                level_count: levels,
                base_array_layer: layer,
                layer_count: 1,
            };
            for &layer in &layers {
                cmd_image_barrier_subresource(
                    device,
                    command,
                    image_handle,
                    range_of(layer),
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::TRANSFER_WRITE,
                );
            }
            unsafe {
                device.cmd_copy_buffer_to_image(
                    command,
                    staging.buffer,
                    image_handle,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &regions,
                );
            }
            for &layer in &layers {
                cmd_image_barrier_subresource(
                    device,
                    command,
                    image_handle,
                    range_of(layer),
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::GENERAL,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                );
            }
        })?;
        Ok(())
    }

    /// Sube un único nivel a una mip/capa concreta (API de compatibilidad).
    pub fn upload_rgba_layer(
        &self,
        image: &GpuImage,
        mip: u32,
        layer: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), VulkanError> {
        self.upload_rgba_mips_at(image, mip, layer, &[(width, height, rgba)])
    }

    /// Sube un subrectángulo RGBA a una imagen (atlas HUD).
    ///
    /// Las imágenes del motor se mantienen en `GENERAL`; el barrier de ida y vuelta
    /// deja la textura lista para muestreo tras la copia.
    pub fn upload_rgba_region(
        &self,
        image: &GpuImage,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), VulkanError> {
        self.upload_rgba_layer_region(image, 0, 0, x, y, width, height, rgba)
    }

    /// Sube un subrectángulo RGBA a una capa del array (atlas de splats).
    pub fn upload_rgba_layer_region(
        &self,
        image: &GpuImage,
        mip: u32,
        layer: u32,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), VulkanError> {
        let staging = self.create_buffer_with_data(
            rgba,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            "tex-atlas-staging",
        )?;
        let image_handle = image.image;
        let aspect = image.aspect;
        let mips = image.mips;
        let layers = image.layers;
        self.one_shot(move |device, command| {
            cmd_image_barrier(
                device,
                command,
                image_handle,
                aspect,
                mips,
                layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::SHADER_READ,
                vk::AccessFlags::TRANSFER_WRITE,
            );
            let region = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: aspect,
                    mip_level: mip,
                    base_array_layer: layer,
                    layer_count: 1,
                })
                .image_offset(vk::Offset3D {
                    x: x as i32,
                    y: y as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: width.max(1),
                    height: height.max(1),
                    depth: 1,
                });
            unsafe {
                device.cmd_copy_buffer_to_image(
                    command,
                    staging.buffer,
                    image_handle,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[region],
                );
            }
            cmd_image_barrier(
                device,
                command,
                image_handle,
                aspect,
                mips,
                layers,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
        })?;
        Ok(())
    }
}
