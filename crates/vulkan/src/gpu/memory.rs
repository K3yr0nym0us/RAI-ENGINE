use super::*;

pub struct GpuBuffer {
    gpu: SharedGpu,
    pub buffer: vk::Buffer,
    allocation: Option<Allocation>,
    pub size: u64,
    pub address: u64,
}

impl Drop for GpuBuffer {
    fn drop(&mut self) {
        unsafe {
            self.gpu.inner.device.destroy_buffer(self.buffer, None);
        }
        if let Some(allocation) = self.allocation.take() {
            let mut allocator = self
                .gpu
                .inner
                .allocator
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Err(error) = allocator.free(allocation) {
                log::error!("[vulkan] no se pudo liberar un buffer: {error}");
            }
        }
    }
}

pub struct GpuImage {
    gpu: SharedGpu,
    pub image: vk::Image,
    allocation: Option<Allocation>,
    pub view: vk::ImageView,
    /// Una vista `TYPE_2D` por capa del array, para dibujar una cascada por capa (CSM).
    /// Vacío salvo que se llame a `attach_layer_views`. `Drop` las destruye todas.
    layer_views: Vec<vk::ImageView>,
    #[allow(dead_code)]
    pub format: vk::Format,
    #[allow(dead_code)]
    pub extent: vk::Extent2D,
    pub aspect: vk::ImageAspectFlags,
    pub layers: u32,
    pub mips: u32,
}

impl GpuImage {
    /// Vista de la capa `index` del array, o `None` si no se crearon vistas por capa.
    ///
    /// No se cae a la vista completa a propósito: con la vista de array, `begin_rendering`
    /// escribiría SIEMPRE la capa 0 y las cascadas lejanas quedarían sin pintar.
    pub fn layer_view(&self, index: u32) -> Option<vk::ImageView> {
        self.layer_views.get(index as usize).copied()
    }

    /// Cuántas vistas por capa tiene el array (0 si nunca se llamó a `attach_layer_views`).
    pub fn layer_view_count(&self) -> usize {
        self.layer_views.len()
    }

    /// Crea una vista `TYPE_2D` por capa del array. Sin esto no se puede dirigir cada
    /// cascada a su capa: el rango de capas del adjunto sale del `ImageView`.
    pub fn attach_layer_views(&mut self, what: &str) -> Result<(), VulkanError> {
        let device = &self.gpu.inner.device;
        unsafe {
            for view in self.layer_views.drain(..) {
                device.destroy_image_view(view, None);
            }
        }
        let mut views = Vec::with_capacity(self.layers as usize);
        for layer in 0..self.layers {
            let created = unsafe {
                device.create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(self.image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(self.format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: self.aspect,
                            base_mip_level: 0,
                            level_count: self.mips,
                            base_array_layer: layer,
                            layer_count: 1,
                        }),
                    None,
                )
            };
            match created {
                Ok(view) => views.push(view),
                Err(error) => {
                    for view in views {
                        unsafe { device.destroy_image_view(view, None) };
                    }
                    return Err(vk_error(
                        &format!("crear la vista de la capa de {what}"),
                        error,
                    ));
                }
            }
        }
        self.layer_views = views;
        Ok(())
    }
}

impl Drop for GpuImage {
    fn drop(&mut self) {
        unsafe {
            for view in self.layer_views.drain(..) {
                self.gpu.inner.device.destroy_image_view(view, None);
            }
            self.gpu.inner.device.destroy_image_view(self.view, None);
            self.gpu.inner.device.destroy_image(self.image, None);
        }
        if let Some(allocation) = self.allocation.take() {
            let mut allocator = self
                .gpu
                .inner
                .allocator
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Err(error) = allocator.free(allocation) {
                log::error!("[vulkan] no se pudo liberar una imagen: {error}");
            }
        }
    }
}

impl GpuBuffer {
    /// Bytes ya mapeados del buffer, para leer el resultado de una copia GPU→CPU (sonda de
    /// sombras). Solo es válido después de que el trabajo que escribió el buffer terminó.
    pub fn mapped_bytes(&self) -> Option<&[u8]> {
        self.allocation.as_ref()?.mapped_slice()
    }

    /// Slice maestro del buffer para escribir DIRECTO en la memoria mapeada
    /// (sin `Vec` intermedio ni segunda copia). El llamador debe soltar el
    /// préstamo y llamar a [`Self::flush_mapped`] antes de que la GPU lea el
    /// buffer. Crecer el buffer (sustituirlo) invalida el slice: crecer antes.
    pub fn mapped_slice_mut(&mut self) -> Result<&mut [u8], VulkanError> {
        let Some(allocation) = self.allocation.as_mut() else {
            return Err(VulkanError::new(
                "El buffer no tiene memoria mapeable.".to_string(),
            ));
        };
        allocation.mapped_slice_mut().ok_or_else(|| {
            VulkanError::new("El buffer no está en memoria visible para la CPU.".to_string())
        })
    }

    /// Publica lo escrito vía [`Self::mapped_slice_mut`] en memoria no
    /// coherente (en coherente es un no-op). Vacía la asignación entera,
    /// igual que hacía [`Self::write`].
    pub fn flush_mapped(&self) -> Result<(), VulkanError> {
        let Some(allocation) = self.allocation.as_ref() else {
            return Err(VulkanError::new(
                "El buffer no tiene memoria mapeable.".to_string(),
            ));
        };
        if allocation
            .memory_properties()
            .contains(vk::MemoryPropertyFlags::HOST_COHERENT)
        {
            return Ok(());
        }
        let range = vk::MappedMemoryRange::default()
            .memory(unsafe { allocation.memory() })
            .offset(allocation.offset())
            .size(allocation.size());
        unsafe {
            self.gpu
                .inner
                .device
                .flush_mapped_memory_ranges(&[range])
                .map_err(|error| vk_error("vaciar la memoria mapeada", error))?;
        }
        Ok(())
    }

    pub fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), VulkanError> {
        let end = offset + data.len();
        {
            let mapped = self.mapped_slice_mut()?;
            if end > mapped.len() {
                return Err(VulkanError::new(format!(
                    "Escritura fuera del buffer ({end} > {}).",
                    mapped.len()
                )));
            }
            mapped[offset..end].copy_from_slice(data);
        }
        self.flush_mapped()
    }
}

/// Mayor número de muestras ≤ `desired` presente en `supported`.
///
/// Vulkan reporta el soporte de MSAA como banderas (`framebufferColorSampleCounts`,
/// `framebufferDepthSampleCounts`) con los bits 1/2/4/8/16/32/64; no existe un límite
/// `maxImageSampleCount` que consultar, así que estas banderas son la única fuente. MSAA solo
/// admite potencias de dos, por eso se recorre la tabla de menor a mayor y se conserva el último
/// valor soportado. Si no hay ninguno se devuelve 1 (sin multisampling) en lugar de un
/// `sample_count` que invalide el pipeline.
pub(super) fn pick_sample_count(supported: vk::SampleCountFlags, desired: u32) -> u32 {
    const CANDIDATES: [(u32, vk::SampleCountFlags); 6] = [
        (2, vk::SampleCountFlags::TYPE_2),
        (4, vk::SampleCountFlags::TYPE_4),
        (8, vk::SampleCountFlags::TYPE_8),
        (16, vk::SampleCountFlags::TYPE_16),
        (32, vk::SampleCountFlags::TYPE_32),
        (64, vk::SampleCountFlags::TYPE_64),
    ];
    let mut best = 1;
    for (count, flag) in CANDIDATES {
        if count > desired {
            break;
        }
        if supported.contains(flag) {
            best = count;
        }
    }
    best
}

/// Región de una subida dentro del staging común: `(offset alineado, bytes, buffer destino)`.
///
/// Se calcula antes de crear el staging para conocer su tamaño total; después se escribe cada
/// `data` directamente en la memoria mapeada, sin empaquetar en un `Vec` intermedio.
struct StagingSlice<'a> {
    offset: usize,
    data: &'a [u8],
    target: vk::Buffer,
}

impl SharedGpu {
    /// Buffer de vertices para trazado: posiciones ya poseadas de una malla skinned, leidas por el
    /// BLAS. Necesita `SHADER_DEVICE_ADDRESS` (el hit shader las carga por puntero) y
    /// `ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR`; esa combinacion vive aqui, en el modulo
    /// Vulkan, para que el resto del crate no maneje banderas de Ash.
    pub fn create_trace_vertex_buffer(
        &self,
        size: u64,
        name: &str,
    ) -> Result<GpuBuffer, VulkanError> {
        self.create_buffer(
            size,
            vk::BufferUsageFlags::VERTEX_BUFFER
                | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                | vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR
                | vk::BufferUsageFlags::TRANSFER_DST
                | vk::BufferUsageFlags::STORAGE_BUFFER,
            MemoryLocation::CpuToGpu,
            name,
        )
    }

    pub fn create_buffer(
        &self,
        size: u64,
        usage: vk::BufferUsageFlags,
        location: MemoryLocation,
        name: &str,
    ) -> Result<GpuBuffer, VulkanError> {
        let size = size.max(4);
        let buffer = unsafe {
            self.inner.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear el buffer {name}"), error))?;
        let requirements = unsafe { self.inner.device.get_buffer_memory_requirements(buffer) };
        let mut allocator = self
            .inner
            .allocator
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let allocation = allocator
            .allocate(&AllocationCreateDesc {
                name,
                requirements,
                location,
                linear: true,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })
            .map_err(|error| {
                unsafe { self.inner.device.destroy_buffer(buffer, None) };
                VulkanError::new(format!("Sin memoria GPU para {name}: {error}"))
            })?;
        unsafe {
            self.inner
                .device
                .bind_buffer_memory(buffer, allocation.memory(), allocation.offset())
                .map_err(|error| vk_error(&format!("asociar memoria a {name}"), error))?;
        }
        let address = if usage.contains(vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS) {
            unsafe {
                self.inner.device.get_buffer_device_address(
                    &vk::BufferDeviceAddressInfo::default().buffer(buffer),
                )
            }
        } else {
            0
        };
        Ok(GpuBuffer {
            gpu: self.clone(),
            buffer,
            allocation: Some(allocation),
            size,
            address,
        })
    }

    pub fn create_buffer_with_data(
        &self,
        data: &[u8],
        usage: vk::BufferUsageFlags,
        location: MemoryLocation,
        name: &str,
    ) -> Result<GpuBuffer, VulkanError> {
        let mut buffer = self.create_buffer(data.len() as u64, usage, location, name)?;
        buffer.write(0, data)?;
        Ok(buffer)
    }

    /// Sube datos a memoria **device-local** (VRAM) con un staging host-visible.
    /// Para buffers que se escriben una vez y solo lee la GPU: los vértices e
    /// índices estáticos. En `CpuToGpu` cada vertex fetch atraviesa el bus.
    ///
    /// Delega en la variante por lotes: una sola subida ya es la tanda mínima y
    /// se escribe directo en el staging (sin `Vec` intermedio).
    pub fn create_buffer_with_data_device_local(
        &self,
        data: &[u8],
        usage: vk::BufferUsageFlags,
        name: &str,
    ) -> Result<GpuBuffer, VulkanError> {
        self.create_buffers_with_data_device_local(&[(data, usage, name)])?
            .pop()
            .ok_or_else(|| VulkanError::new(format!("La subida de {name} no devolvió buffer.")))
    }

    /// Variante por lotes de [`Self::create_buffer_with_data_device_local`]: cada
    /// tupla es `(datos, uso, nombre)`.
    ///
    /// Todos los buffers se crean `GpuOnly` y se rellenan con **un solo** staging
    /// buffer y un único `one_shot`, con una región `cmd_copy_buffer` por buffer.
    /// Una malla (VBO + IBO + IBO de RT) pasa de 2-3 submits y esperas a 1. Los
    /// buffers se devuelven en el mismo orden que `uploads`.
    pub fn create_buffers_with_data_device_local(
        &self,
        uploads: &[(&[u8], vk::BufferUsageFlags, &str)],
    ) -> Result<Vec<GpuBuffer>, VulkanError> {
        let mut buffers = Vec::with_capacity(uploads.len());
        for &(data, usage, name) in uploads {
            buffers.push(self.create_buffer(
                data.len() as u64,
                usage | vk::BufferUsageFlags::TRANSFER_DST,
                MemoryLocation::GpuOnly,
                name,
            )?);
        }

        // Un único staging por regiones: `vkCmdCopyBuffer` exige el origen alineado a
        // `optimal_buffer_copy_offset_alignment`. Los datos se escriben DIRECTOS en la
        // memoria mapeada del staging; así una subida suelta no pasa por un `Vec` extra
        // (datos → `packed` → staging) y el camino por lotes se reutiliza tal cual.
        let offset_align = (self.inner.limits.optimal_buffer_copy_offset_alignment as usize).max(1);
        let mut slices: Vec<StagingSlice<'_>> = Vec::with_capacity(uploads.len());
        let mut staging_size = 0usize;
        for (&(data, _, _), buffer) in uploads.iter().zip(&buffers) {
            if data.len() < 4 {
                // `create_buffer` garantiza 4 B; con menos no hay copia que hacer.
                continue;
            }
            let offset = align_up(staging_size, offset_align);
            staging_size = offset + data.len();
            slices.push(StagingSlice {
                offset,
                data,
                target: buffer.buffer,
            });
        }
        if slices.is_empty() {
            return Ok(buffers);
        }
        let mut staging = self.create_buffer(
            staging_size as u64,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
            &format!("{}-staging", uploads[0].2),
        )?;
        for slice in &slices {
            staging.write(slice.offset, slice.data)?;
        }
        let regions: Vec<vk::BufferCopy> = slices
            .iter()
            .map(|slice| vk::BufferCopy {
                src_offset: slice.offset as u64,
                dst_offset: 0,
                size: slice.data.len() as u64,
            })
            .collect();
        let targets: Vec<vk::Buffer> = slices.into_iter().map(|slice| slice.target).collect();
        let src = staging.buffer;
        self.one_shot(move |device, command| {
            unsafe {
                for (region, dst) in regions.iter().zip(targets) {
                    device.cmd_copy_buffer(command, src, dst, std::slice::from_ref(region));
                }
                // Los vértices/índices los lee el pipeline gráfico (y el build de
                // BLAS) en submissions posteriores: sin esta barrera la escritura
                // del copy queda sin publicar.
                let barrier = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE);
                device.cmd_pipeline_barrier(
                    command,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::DependencyFlags::empty(),
                    &[barrier],
                    &[],
                    &[],
                );
            }
        })?;
        Ok(buffers)
    }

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

fn align_up(value: usize, align: usize) -> usize {
    value.div_ceil(align) * align
}

/// Imagen y rango (capa y niveles) cuya cadena de mips se graba. Junta los
/// parámetros que antes viajaban sueltos para que grabar un paso no acumule
/// argumentos.
#[derive(Clone, Copy, Debug)]
struct MipChainLayer {
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
    extent: vk::Extent2D,
    levels: u32,
    layer: u32,
}

/// Paso de la grabación de una cadena de mips: una barrera (de toda la capa o de
/// un nivel) o el blit de un nivel al siguiente. Se separa de la grabación para
/// poder comprobar el orden sin device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MipChainStep {
    Barrier {
        /// `None` = toda la capa (todos los niveles).
        level: Option<u32>,
        old_layout: vk::ImageLayout,
        new_layout: vk::ImageLayout,
        src_stage: vk::PipelineStageFlags,
        dst_stage: vk::PipelineStageFlags,
        src_access: vk::AccessFlags,
        dst_access: vk::AccessFlags,
    },
    /// Blit del nivel `mip` al `mip + 1` de la misma capa.
    Blit { mip: u32 },
}

/// Plan de barreras y blits de una cadena de mips, en el orden en que se graban:
/// la capa entera sale de `GENERAL` a `TRANSFER_SRC`, cada nivel destino va a
/// `TRANSFER_DST`, se blitea y vuelve a ser fuente del siguiente, y al final la
/// capa vuelve a `GENERAL` para el shader.
fn mip_chain_steps(levels: u32) -> Vec<MipChainStep> {
    if levels <= 1 {
        return Vec::new();
    }
    let per_level = (levels as usize - 1) * 3;
    let mut steps = Vec::with_capacity(per_level + 2);
    steps.push(MipChainStep::Barrier {
        level: None,
        old_layout: vk::ImageLayout::GENERAL,
        new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::TRANSFER,
        dst_stage: vk::PipelineStageFlags::TRANSFER,
        src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
        dst_access: vk::AccessFlags::TRANSFER_READ,
    });
    for mip in 0..levels - 1 {
        steps.push(MipChainStep::Barrier {
            level: Some(mip + 1),
            old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            new_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            src_stage: vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::TRANSFER_READ,
            dst_access: vk::AccessFlags::TRANSFER_WRITE,
        });
        steps.push(MipChainStep::Blit { mip });
        steps.push(MipChainStep::Barrier {
            level: Some(mip + 1),
            old_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            src_stage: vk::PipelineStageFlags::TRANSFER,
            dst_stage: vk::PipelineStageFlags::TRANSFER,
            src_access: vk::AccessFlags::TRANSFER_WRITE,
            dst_access: vk::AccessFlags::TRANSFER_READ,
        });
    }
    steps.push(MipChainStep::Barrier {
        level: None,
        old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        new_layout: vk::ImageLayout::GENERAL,
        src_stage: vk::PipelineStageFlags::TRANSFER,
        dst_stage: vk::PipelineStageFlags::FRAGMENT_SHADER,
        src_access: vk::AccessFlags::TRANSFER_READ,
        dst_access: vk::AccessFlags::SHADER_READ,
    });
    steps
}

/// Pasos del camino combinado de una capa RGBA: subir sus mips y regenerar la
/// cadena en el mismo command buffer (un solo submit). El rango subido vuelve a
/// `GENERAL` para que el plan de la cadena, que da la capa entera por `GENERAL`,
/// encaje sin casos especiales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RgbaUploadStep {
    /// El rango subido sale de `GENERAL` hacia `TRANSFER_DST`.
    UploadStart,
    /// Copia del staging a la imagen.
    Copy,
    /// El rango vuelve a `GENERAL`, el layout que espera la cadena de mips.
    UploadEnd,
    /// Un paso del plan de `mip_chain_steps`.
    Chain(MipChainStep),
}

/// Plan del submit único: subida primero y cadena de mips después.
fn rgba_upload_and_chain_plan(levels: u32) -> Vec<RgbaUploadStep> {
    let mut plan = Vec::with_capacity(3 + mip_chain_steps(levels).len());
    plan.push(RgbaUploadStep::UploadStart);
    plan.push(RgbaUploadStep::Copy);
    plan.push(RgbaUploadStep::UploadEnd);
    plan.extend(
        mip_chain_steps(levels)
            .into_iter()
            .map(RgbaUploadStep::Chain),
    );
    plan
}

/// Graba en un command buffer ya abierto los mips 1..N de una capa.
fn record_mip_chain_cmd(device: &ash::Device, command: vk::CommandBuffer, target: MipChainLayer) {
    for step in mip_chain_steps(target.levels) {
        record_mip_chain_step(device, command, target, step);
    }
}

/// Un único paso del plan de mips (barrera o blit).
fn record_mip_chain_step(
    device: &ash::Device,
    command: vk::CommandBuffer,
    target: MipChainLayer,
    step: MipChainStep,
) {
    let MipChainLayer {
        image,
        aspect,
        extent,
        levels,
        layer,
    } = target;
    let (base_w, base_h) = (extent.width, extent.height);
    match step {
        MipChainStep::Barrier {
            level,
            old_layout,
            new_layout,
            src_stage,
            dst_stage,
            src_access,
            dst_access,
        } => {
            let range = match level {
                None => vk::ImageSubresourceRange {
                    aspect_mask: aspect,
                    base_mip_level: 0,
                    level_count: levels,
                    base_array_layer: layer,
                    layer_count: 1,
                },
                Some(mip) => vk::ImageSubresourceRange {
                    aspect_mask: aspect,
                    base_mip_level: mip,
                    level_count: 1,
                    base_array_layer: layer,
                    layer_count: 1,
                },
            };
            cmd_image_barrier_subresource(
                device, command, image, range, old_layout, new_layout, src_stage, dst_stage,
                src_access, dst_access,
            );
        }
        MipChainStep::Blit { mip } => {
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
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }
        }
    }
}

/// Plan del staging de una cadena de bloques: `(bytes totales, [(offset,
/// bytes)])` por nivel, con cada offset alineado a
/// `optimal_buffer_copy_offset_alignment`. Valida que los dos ejes del nivel sean
/// múltiplos del bloque y que la cadena venga completa.
fn block_staging_plan(
    mips: &[(u32, u32, &[u8])],
    offset_align: usize,
) -> Result<(usize, Vec<(usize, usize)>), VulkanError> {
    let mut total = 0usize;
    let mut plan = Vec::with_capacity(mips.len());
    for (level, &(width, height, blocks)) in mips.iter().enumerate() {
        if width == 0 || height == 0 || !width.is_multiple_of(4) || !height.is_multiple_of(4) {
            return Err(VulkanError::new(format!(
                "mip comprimido {width}×{height}: los dos ejes deben ser múltiplos de 4"
            )));
        }
        let row_bytes = (width as usize / 4) * 16;
        let needed = row_bytes * (height as usize / 4);
        if blocks.len() < needed {
            return Err(VulkanError::new(format!(
                "mip comprimido {level} incompleto: {} bytes, se esperaban {needed}",
                blocks.len()
            )));
        }
        let offset = align_up(total, offset_align);
        total = offset
            .checked_add(needed)
            .ok_or_else(|| VulkanError::new("staging de bloques desbordado".to_string()))?;
        plan.push((offset, needed));
    }
    Ok((total, plan))
}

/// Barrera de imagen acotada a un rango explícito: el helper de `gpu/mod.rs` siempre
/// empieza en mip 0 y capa 0, aquí hace falta escribir una sola capa del array.
fn cmd_image_barrier_subresource(
    device: &ash::Device,
    command: vk::CommandBuffer,
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) {
    let barrier = super::image_memory_barrier2(
        image, range, old_layout, new_layout, src_stage, dst_stage, src_access, dst_access,
    );
    let barriers = [barrier];
    let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
    unsafe {
        device.cmd_pipeline_barrier2(command, &dependency);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MipChainStep, RgbaUploadStep, block_staging_plan, mip_chain_steps,
        rgba_upload_and_chain_plan,
    };
    use ash::vk;

    fn whole_layer(step: &MipChainStep) -> bool {
        matches!(step, MipChainStep::Barrier { level: None, .. })
    }

    #[test]
    fn rgba_upload_and_mip_chain_share_one_submit_plan() {
        // La subida va primero y vuelve a GENERAL antes de la cadena: el primer
        // paso de `mip_chain_steps` da la capa entera por GENERAL.
        let plan = rgba_upload_and_chain_plan(4);
        assert_eq!(
            &plan[..3],
            &[
                RgbaUploadStep::UploadStart,
                RgbaUploadStep::Copy,
                RgbaUploadStep::UploadEnd,
            ]
        );
        assert_eq!(plan.len(), 3 + mip_chain_steps(4).len());
        assert_eq!(
            plan[3],
            RgbaUploadStep::Chain(MipChainStep::Barrier {
                level: None,
                old_layout: vk::ImageLayout::GENERAL,
                new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::TRANSFER,
                dst_stage: vk::PipelineStageFlags::TRANSFER,
                src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
                dst_access: vk::AccessFlags::TRANSFER_READ,
            })
        );
        // El mismo submit deja la capa en GENERAL para el shader.
        assert!(matches!(
            plan.last(),
            Some(RgbaUploadStep::Chain(MipChainStep::Barrier {
                old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                new_layout: vk::ImageLayout::GENERAL,
                ..
            }))
        ));
        // Una capa sin mips no graba cadena, pero sí la subida.
        assert_eq!(
            rgba_upload_and_chain_plan(1),
            vec![
                RgbaUploadStep::UploadStart,
                RgbaUploadStep::Copy,
                RgbaUploadStep::UploadEnd
            ]
        );
    }

    #[test]
    fn mip_chain_barriers_wrap_every_blit_in_order() {
        let steps = mip_chain_steps(4);
        // Una barrera de capa entera al principio, tres pasos por nivel (destino,
        // blit, vuelta a fuente) y otra de capa entera al final.
        assert_eq!(steps.len(), 2 + 3 * 3);

        assert_eq!(
            steps[0],
            MipChainStep::Barrier {
                level: None,
                old_layout: vk::ImageLayout::GENERAL,
                new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                src_stage: vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::TRANSFER,
                dst_stage: vk::PipelineStageFlags::TRANSFER,
                src_access: vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_WRITE,
                dst_access: vk::AccessFlags::TRANSFER_READ,
            }
        );
        assert_eq!(
            steps.last(),
            Some(&MipChainStep::Barrier {
                level: None,
                old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                new_layout: vk::ImageLayout::GENERAL,
                src_stage: vk::PipelineStageFlags::TRANSFER,
                dst_stage: vk::PipelineStageFlags::FRAGMENT_SHADER,
                src_access: vk::AccessFlags::TRANSFER_READ,
                dst_access: vk::AccessFlags::SHADER_READ,
            })
        );

        for (mip, group) in steps[1..steps.len() - 1].chunks(3).enumerate() {
            let mip = mip as u32;
            assert_eq!(
                group[0],
                MipChainStep::Barrier {
                    level: Some(mip + 1),
                    old_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    new_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    src_stage: vk::PipelineStageFlags::TRANSFER,
                    dst_stage: vk::PipelineStageFlags::TRANSFER,
                    src_access: vk::AccessFlags::TRANSFER_READ,
                    dst_access: vk::AccessFlags::TRANSFER_WRITE,
                },
                "el nivel {} debe ser destino antes del blit",
                mip + 1
            );
            assert_eq!(group[1], MipChainStep::Blit { mip });
            assert_eq!(
                group[2],
                MipChainStep::Barrier {
                    level: Some(mip + 1),
                    old_layout: vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    new_layout: vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    src_stage: vk::PipelineStageFlags::TRANSFER,
                    dst_stage: vk::PipelineStageFlags::TRANSFER,
                    src_access: vk::AccessFlags::TRANSFER_WRITE,
                    dst_access: vk::AccessFlags::TRANSFER_READ,
                },
                "el nivel {} es la fuente del siguiente blit",
                mip + 1
            );
        }
    }

    #[test]
    fn mip_chain_leaves_the_layer_in_general_for_the_shader() {
        for levels in [2u32, 3, 11, 13] {
            let steps = mip_chain_steps(levels);
            assert!(steps.iter().filter(|step| whole_layer(step)).count() == 2);
            assert_eq!(steps.len(), 2 + 3 * (levels as usize - 1));
            assert!(
                matches!(steps.last(), Some(MipChainStep::Barrier { new_layout, dst_access, .. })
                if *new_layout == vk::ImageLayout::GENERAL
                    && dst_access.contains(vk::AccessFlags::SHADER_READ))
            );
        }
        // Sin niveles no hay nada que grabar (una capa sin mips no se toca).
        assert!(mip_chain_steps(0).is_empty());
        assert!(mip_chain_steps(1).is_empty());
    }

    #[test]
    fn block_staging_plan_aligns_each_level_and_shares_offsets_between_layers() {
        let mip0 = vec![0u8; 16];
        let mip1 = vec![0u8; 16];
        let mips: Vec<(u32, u32, &[u8])> = vec![(4, 4, &mip0), (4, 4, &mip1)];
        let (total, plan) = block_staging_plan(&mips, 16).expect("plan");
        assert_eq!(plan.len(), 2);
        // El staging usa el mismo offset para todas las capas: un único buffer
        // sirve para el relleno de N capas con una sola copia por capa.
        assert_eq!(plan[0], (0, 16));
        assert_eq!(plan[1], (16, 16));
        assert_eq!(total, 32);

        let (total, plan) = block_staging_plan(&mips, 64).expect("plan alineado");
        assert_eq!(plan, vec![(0, 16), (64, 16)]);
        assert_eq!(total, 80);
    }

    #[test]
    fn block_staging_plan_rejects_broken_chains() {
        let blocks = vec![0u8; 16];
        // Lado que no es múltiplo del bloque (BC7 y BC5 son 4×4).
        let odd: Vec<(u32, u32, &[u8])> = vec![(6, 4, &blocks)];
        assert!(block_staging_plan(&odd, 16).is_err());
        // Cadena incompleta: 8×8 son cuatro bloques de 16 B.
        let short: Vec<(u32, u32, &[u8])> = vec![(8, 8, &blocks)];
        assert!(block_staging_plan(&short, 16).is_err());
    }
}
