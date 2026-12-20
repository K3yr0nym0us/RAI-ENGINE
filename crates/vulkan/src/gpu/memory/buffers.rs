use super::super::*;

pub struct GpuBuffer {
    pub(super) gpu: SharedGpu,
    pub buffer: vk::Buffer,
    pub(super) allocation: Option<Allocation>,
    pub size: u64,
    pub address: u64,
}

impl Drop for GpuBuffer {
    fn drop(&mut self) {
        self.gpu.retire_resource(RetiredResource::Buffer {
            buffer: self.buffer,
            allocation: self.allocation.take(),
        });
    }
}

pub struct GpuImage {
    pub(super) gpu: SharedGpu,
    pub image: vk::Image,
    pub(super) allocation: Option<Allocation>,
    pub view: vk::ImageView,
    /// Una vista `TYPE_2D` por capa del array, para dibujar una cascada por capa (CSM).
    /// Vacío salvo que se llame a `attach_layer_views`. `Drop` las destruye todas.
    pub(super) layer_views: Vec<vk::ImageView>,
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
        self.gpu.retire_resource(RetiredResource::Image {
            image: self.image,
            view: self.view,
            layer_views: std::mem::take(&mut self.layer_views),
            allocation: self.allocation.take(),
        });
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

/// Mayor número de muestras = `desired` presente en `supported`.
///
/// Vulkan reporta el soporte de MSAA como banderas (`framebufferColorSampleCounts`,
/// `framebufferDepthSampleCounts`) con los bits 1/2/4/8/16/32/64; no existe un límite
/// `maxImageSampleCount` que consultar, así que estas banderas son la única fuente. MSAA solo
/// admite potencias de dos, por eso se recorre la tabla de menor a mayor y se conserva el último
/// valor soportado. Si no hay ninguno se devuelve 1 (sin multisampling) en lugar de un
/// `sample_count` que invalide el pipeline.
pub(in crate::gpu) fn pick_sample_count(supported: vk::SampleCountFlags, desired: u32) -> u32 {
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
        // (datos -> `packed` -> staging) y el camino por lotes se reutiliza tal cual.
        let offset_align = (self.inner.limits.optimal_buffer_copy_offset_alignment as usize).max(1);
        let mut slices: Vec<StagingSlice<'_>> = Vec::with_capacity(uploads.len());
        let mut staging_size = 0usize;
        for (&(data, _, _), buffer) in uploads.iter().zip(&buffers) {
            if data.len() < 4 {
                // `create_buffer` garantiza 4 B; con menos no hay copia que hacer.
                continue;
            }
            let offset = super::mip_chain::align_up(staging_size, offset_align);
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
}
