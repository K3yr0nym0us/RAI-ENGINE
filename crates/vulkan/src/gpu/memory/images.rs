use super::super::*;
use super::buffers::GpuImage;

impl SharedGpu {
    pub fn create_image(
        &self,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        name: &str,
    ) -> Result<GpuImage, VulkanError> {
        self.create_image_with_samples(
            extent,
            format,
            vk::SampleCountFlags::TYPE_1,
            usage,
            aspect,
            name,
        )
    }

    /// Igual que `create_image` pero con `samples > 1` (adjuntos del G-buffer multisampleado).
    pub fn create_image_with_samples(
        &self,
        extent: vk::Extent2D,
        format: vk::Format,
        samples: vk::SampleCountFlags,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        name: &str,
    ) -> Result<GpuImage, VulkanError> {
        let image = unsafe {
            self.inner.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: extent.width.max(1),
                        height: extent.height.max(1),
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(samples)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la imagen {name}"), error))?;
        let requirements = unsafe { self.inner.device.get_image_memory_requirements(image) };
        let mut allocator = self
            .inner
            .allocator
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let allocation = allocator
            .allocate(&AllocationCreateDesc {
                name,
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })
            .map_err(|error| {
                unsafe { self.inner.device.destroy_image(image, None) };
                VulkanError::new(format!("Sin memoria GPU para la imagen {name}: {error}"))
            })?;
        unsafe {
            self.inner
                .device
                .bind_image_memory(image, allocation.memory(), allocation.offset())
                .map_err(|error| vk_error(&format!("asociar memoria a la imagen {name}"), error))?;
        }
        let view = unsafe {
            self.inner.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: aspect,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    }),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la vista {name}"), error))?;
        let image = GpuImage {
            gpu: self.clone(),
            image,
            allocation: Some(allocation),
            view,
            layer_views: Vec::new(),
            format,
            extent,
            aspect,
            layers: 1,
            mips: 1,
        };
        self.transition_initial(&image)?;
        Ok(image)
    }

    pub fn create_image_layers(
        &self,
        extent: vk::Extent2D,
        layers: u32,
        mips: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        name: &str,
    ) -> Result<GpuImage, VulkanError> {
        let layers = layers.max(1);
        let mips = mips.max(1);
        let image = unsafe {
            self.inner.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: extent.width.max(1),
                        height: extent.height.max(1),
                        depth: 1,
                    })
                    .mip_levels(mips)
                    .array_layers(layers)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .flags(if layers >= 6 && layers.is_multiple_of(6) {
                        vk::ImageCreateFlags::CUBE_COMPATIBLE
                    } else {
                        vk::ImageCreateFlags::empty()
                    }),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la imagen {name}"), error))?;
        let requirements = unsafe { self.inner.device.get_image_memory_requirements(image) };
        let mut allocator = self
            .inner
            .allocator
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let allocation = allocator
            .allocate(&AllocationCreateDesc {
                name,
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })
            .map_err(|error| {
                unsafe { self.inner.device.destroy_image(image, None) };
                VulkanError::new(format!("Sin memoria GPU para la imagen {name}: {error}"))
            })?;
        unsafe {
            self.inner
                .device
                .bind_image_memory(image, allocation.memory(), allocation.offset())
                .map_err(|error| vk_error(&format!("asociar memoria a la imagen {name}"), error))?;
        }
        let view_type = if layers == 6 {
            vk::ImageViewType::CUBE
        } else if layers > 6 && layers.is_multiple_of(6) {
            vk::ImageViewType::CUBE_ARRAY
        } else if layers > 1 {
            vk::ImageViewType::TYPE_2D_ARRAY
        } else {
            vk::ImageViewType::TYPE_2D
        };
        let view = unsafe {
            self.inner.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(view_type)
                    .format(format)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: aspect,
                        base_mip_level: 0,
                        level_count: mips,
                        base_array_layer: 0,
                        layer_count: layers,
                    }),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la vista {name}"), error))?;
        let image = GpuImage {
            gpu: self.clone(),
            image,
            allocation: Some(allocation),
            view,
            layer_views: Vec::new(),
            format,
            extent,
            aspect,
            layers,
            mips,
        };
        self.transition_initial(&image)?;
        Ok(image)
    }

    /// Crea una imagen 3D (volumen) con vista `TYPE_3D`, para `sampler3D`/`image3D`.
    ///
    /// `GpuImage.extent` sigue siendo 2D (ancho/alto); la resolución Z la conserva el llamador,
    /// que es quien conoce el volumen y la usa en barreras y descriptores. `layer_count` de las
    /// barreras sigue siendo 1: en una imagen 3D toda la profundidad es un único subrecurso.
    pub fn create_image_3d(
        &self,
        extent: vk::Extent3D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        name: &str,
    ) -> Result<GpuImage, VulkanError> {
        let extent = vk::Extent3D {
            width: extent.width.max(1),
            height: extent.height.max(1),
            depth: extent.depth.max(1),
        };
        let image = unsafe {
            self.inner.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_3D)
                    .format(format)
                    .extent(extent)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la imagen 3D {name}"), error))?;
        let requirements = unsafe { self.inner.device.get_image_memory_requirements(image) };
        let mut allocator = self
            .inner
            .allocator
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let allocation = allocator
            .allocate(&AllocationCreateDesc {
                name,
                requirements,
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })
            .map_err(|error| {
                unsafe { self.inner.device.destroy_image(image, None) };
                VulkanError::new(format!("Sin memoria GPU para el volumen {name}: {error}"))
            })?;
        unsafe {
            self.inner
                .device
                .bind_image_memory(image, allocation.memory(), allocation.offset())
                .map_err(|error| vk_error(&format!("asociar memoria al volumen {name}"), error))?;
        }
        let view = unsafe {
            self.inner.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_3D)
                    .format(format)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: aspect,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    }),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear la vista 3D {name}"), error))?;
        let image = GpuImage {
            gpu: self.clone(),
            image,
            allocation: Some(allocation),
            view,
            layer_views: Vec::new(),
            format,
            extent: vk::Extent2D {
                width: extent.width,
                height: extent.height,
            },
            aspect,
            layers: 1,
            mips: 1,
        };
        self.transition_initial(&image)?;
        Ok(image)
    }

    pub(super) fn transition_initial(&self, image: &GpuImage) -> Result<(), VulkanError> {
        let image_handle = image.image;
        let aspect = image.aspect;
        let mips = image.mips;
        let layers = image.layers;
        let (dst, dst_stage, dst_access) = if aspect.contains(vk::ImageAspectFlags::DEPTH) {
            (
                vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )
        } else {
            (
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::TRANSFER_WRITE,
            )
        };
        self.one_shot(move |device, command| {
            cmd_image_barrier(
                device,
                command,
                image_handle,
                aspect,
                mips,
                layers,
                vk::ImageLayout::UNDEFINED,
                dst,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                dst_stage,
                vk::AccessFlags::empty(),
                dst_access,
            );
        })
    }
}
