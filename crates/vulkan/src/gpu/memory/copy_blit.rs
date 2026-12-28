use super::super::*;
use super::buffers::GpuImage;
use super::mip_chain::{MipChainLayer, record_mip_chain_cmd};

impl SharedGpu {
    /// Copia `layers` capas (desde la capa 0) y los niveles de mip `0..mips` de `src` a `dst`.
    ///
    /// Ambas imágenes deben permanecer en `GENERAL` (invariante de `transition_initial`) y
    /// haberse creado con `TRANSFER_SRC` en `src` y `TRANSFER_DST` en `dst`.
    pub fn copy_image_layers(
        &self,
        src: &GpuImage,
        dst: &GpuImage,
        layers: u32,
        mips: u32,
    ) -> Result<(), VulkanError> {
        if layers == 0 || mips == 0 {
            return Ok(());
        }
        if src.layers < layers {
            return Err(VulkanError::new(format!(
                "la imagen origen tiene {} capas, se pidieron {layers}",
                src.layers
            )));
        }
        if dst.layers < layers {
            return Err(VulkanError::new(format!(
                "la imagen destino tiene {} capas, se pidieron {layers}",
                dst.layers
            )));
        }
        if src.mips < mips {
            return Err(VulkanError::new(format!(
                "la imagen origen tiene {} mips, se pidieron {mips}",
                src.mips
            )));
        }
        if dst.mips < mips {
            return Err(VulkanError::new(format!(
                "la imagen destino tiene {} mips, se pidieron {mips}",
                dst.mips
            )));
        }
        if src.extent != dst.extent {
            return Err(VulkanError::new(format!(
                "extent distinto al copiar capas: origen {:?}, destino {:?}",
                src.extent, dst.extent
            )));
        }
        if src.format != dst.format {
            return Err(VulkanError::new(format!(
                "format distinto al copiar capas: origen {:?}, destino {:?}",
                src.format, dst.format
            )));
        }
        if src.aspect != dst.aspect || !src.aspect.contains(vk::ImageAspectFlags::COLOR) {
            return Err(VulkanError::new(format!(
                "aspect incompatible al copiar capas: origen {:?}, destino {:?}",
                src.aspect, dst.aspect
            )));
        }

        let src_handle = src.image;
        let dst_handle = dst.image;
        let src_aspect = src.aspect;
        let dst_aspect = dst.aspect;
        let base_extent = src.extent;

        self.one_shot(move |device, command| {
            cmd_image_barrier(
                device,
                command,
                src_handle,
                src_aspect,
                mips,
                layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::MEMORY_WRITE,
                vk::AccessFlags::TRANSFER_READ,
            );
            cmd_image_barrier(
                device,
                command,
                dst_handle,
                dst_aspect,
                mips,
                layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
                vk::AccessFlags::TRANSFER_WRITE,
            );

            let regions: Vec<vk::ImageCopy> = (0..mips)
                .map(|mip| vk::ImageCopy {
                    src_subresource: vk::ImageSubresourceLayers {
                        aspect_mask: src_aspect,
                        mip_level: mip,
                        base_array_layer: 0,
                        layer_count: layers,
                    },
                    src_offset: vk::Offset3D::default(),
                    dst_subresource: vk::ImageSubresourceLayers {
                        aspect_mask: dst_aspect,
                        mip_level: mip,
                        base_array_layer: 0,
                        layer_count: layers,
                    },
                    dst_offset: vk::Offset3D::default(),
                    extent: vk::Extent3D {
                        width: (base_extent.width >> mip).max(1),
                        height: (base_extent.height >> mip).max(1),
                        depth: 1,
                    },
                })
                .collect();
            unsafe {
                device.cmd_copy_image(
                    command,
                    src_handle,
                    vk::ImageLayout::GENERAL,
                    dst_handle,
                    vk::ImageLayout::GENERAL,
                    &regions,
                );
            }

            cmd_image_barrier(
                device,
                command,
                dst_handle,
                dst_aspect,
                mips,
                layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
        })
    }

    /// Genera los niveles 1..N de una capa con `vkCmdBlitImage` y deja la capa en
    /// `GENERAL`. Un único submit con su espera.
    pub fn record_mip_chain(&self, image: &GpuImage, layer: u32) -> Result<(), VulkanError> {
        if layer >= image.layers {
            return Err(VulkanError::new(format!(
                "capa fuera de rango al generar mips: {layer}/{}",
                image.layers
            )));
        }
        let levels = image.mips;
        if levels <= 1 {
            return Ok(());
        }
        let (handle, aspect, extent) = (image.image, image.aspect, image.extent);
        self.one_shot(move |device, command| {
            record_mip_chain_cmd(
                device,
                command,
                MipChainLayer {
                    image: handle,
                    aspect,
                    extent,
                    levels,
                    layer,
                },
            );
        })
    }

    /// Reescala las capas de `src` a `dst` (blit lineal del mip 0) y regenera sus
    /// mips en un **único** command buffer: un submit y una espera para todo el
    /// cambio de lado, en vez de dos por capa. `pairs` es
    /// `(capa origen, capa destino)` y la capa se conserva porque `tex_idx` y
    /// `tex_layers` siguen apuntando a los mismos índices.
    pub fn blit_layers_and_mips(
        &self,
        src: &GpuImage,
        dst: &GpuImage,
        pairs: &[(u32, u32)],
    ) -> Result<(), VulkanError> {
        if pairs.is_empty() {
            return Ok(());
        }
        if src.format != dst.format {
            return Err(VulkanError::new(format!(
                "format distinto al reescalar: origen {:?}, destino {:?}",
                src.format, dst.format
            )));
        }
        if src.aspect != dst.aspect || !src.aspect.contains(vk::ImageAspectFlags::COLOR) {
            return Err(VulkanError::new(
                "aspect incompatible al reescalar capas".to_string(),
            ));
        }
        for &(from, to) in pairs {
            if from >= src.layers || to >= dst.layers {
                return Err(VulkanError::new(format!(
                    "capa fuera de rango al reescalar: {from}/{} -> {to}/{}",
                    src.layers, dst.layers
                )));
            }
        }

        let (src_handle, dst_handle) = (src.image, dst.image);
        let (src_aspect, dst_aspect) = (src.aspect, dst.aspect);
        let (src_mips, dst_mips) = (src.mips, dst.mips);
        let (src_layers, dst_layers) = (src.layers, dst.layers);
        let (src_extent, dst_extent) = (src.extent, dst.extent);
        let pairs = pairs.to_vec();

        self.one_shot(move |device, command| {
            // Las dos imágenes siguen en GENERAL (invariante de `transition_initial`):
            // una barrera por imagen publica lo que hubiera en vuelo y deja el
            // acceso en TRANSFER para todos los blits.
            cmd_image_barrier(
                device,
                command,
                src_handle,
                src_aspect,
                src_mips,
                src_layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::MEMORY_WRITE,
                vk::AccessFlags::TRANSFER_READ,
            );
            cmd_image_barrier(
                device,
                command,
                dst_handle,
                dst_aspect,
                dst_mips,
                dst_layers,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
                vk::AccessFlags::TRANSFER_WRITE,
            );

            for &(from, to) in &pairs {
                let blit = vk::ImageBlit {
                    src_subresource: vk::ImageSubresourceLayers {
                        aspect_mask: src_aspect,
                        mip_level: 0,
                        base_array_layer: from,
                        layer_count: 1,
                    },
                    src_offsets: [
                        vk::Offset3D::default(),
                        vk::Offset3D {
                            x: src_extent.width as i32,
                            y: src_extent.height as i32,
                            z: 1,
                        },
                    ],
                    dst_subresource: vk::ImageSubresourceLayers {
                        aspect_mask: dst_aspect,
                        mip_level: 0,
                        base_array_layer: to,
                        layer_count: 1,
                    },
                    dst_offsets: [
                        vk::Offset3D::default(),
                        vk::Offset3D {
                            x: dst_extent.width as i32,
                            y: dst_extent.height as i32,
                            z: 1,
                        },
                    ],
                };
                unsafe {
                    device.cmd_blit_image(
                        command,
                        src_handle,
                        vk::ImageLayout::GENERAL,
                        dst_handle,
                        vk::ImageLayout::GENERAL,
                        &[blit],
                        vk::Filter::LINEAR,
                    );
                }
            }

            // La cadena de cada capa empieza con la barrera que cubre las
            // escrituras del blit (`GENERAL -> TRANSFER_SRC`, `TRANSFER_WRITE`) y
            // termina devolviéndola a GENERAL para el shader.
            for &(_, to) in &pairs {
                record_mip_chain_cmd(
                    device,
                    command,
                    MipChainLayer {
                        image: dst_handle,
                        aspect: dst_aspect,
                        extent: dst_extent,
                        levels: dst_mips,
                        layer: to,
                    },
                );
            }
        })
    }

    /// Graba, envía y espera un command buffer de un solo uso (uploads y builds).
    ///
    /// Reutiliza el fence y el command buffer del device: `one_shot_lock` serializa su uso y
    /// `wait_for_fences` deja el fence señalado antes de que la siguiente llamada lo reinicie.
    pub fn one_shot(
        &self,
        record: impl FnOnce(&ash::Device, vk::CommandBuffer),
    ) -> Result<(), VulkanError> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("gpu/one_shot_submit_wait");
        let _guard = self
            .inner
            .one_shot_lock
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let (fence, command) = self.one_shot_resources();
        unsafe {
            self.inner
                .device
                .reset_fences(&[fence])
                .map_err(|error| vk_error("reiniciar el fence de upload", error))?;
            self.inner
                .device
                .reset_command_buffer(command, vk::CommandBufferResetFlags::empty())
                .map_err(|error| vk_error("reiniciar el command buffer de upload", error))?;
            self.inner
                .device
                .begin_command_buffer(
                    command,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|error| vk_error("abrir un command buffer", error))?;
        }
        record(&self.inner.device, command);
        unsafe {
            self.inner
                .device
                .end_command_buffer(command)
                .map_err(|error| vk_error("cerrar un command buffer", error))?;
        }
        let buffers = [command];
        let submit = vk::SubmitInfo::default().command_buffers(&buffers);
        {
            let queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            unsafe {
                self.inner
                    .device
                    .queue_submit(*queue, &[submit], fence)
                    .map_err(|error| vk_error("enviar un upload a la cola", error))?;
                self.inner
                    .device
                    .wait_for_fences(&[fence], true, u64::MAX)
                    .map_err(|error| vk_error("esperar un upload", error))?;
            }
        }
        Ok(())
    }
}
