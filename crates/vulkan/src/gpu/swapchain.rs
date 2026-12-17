use super::context::serialise_frames;
use super::*;

/// Tiempo máximo para el fence / `acquire` de la surface principal. `u64::MAX`
/// bloquea el event loop entero si DWM no completa el present de una surface
/// minimizada u ocluida (mismo criterio que las ventanas extra en `present.rs`).
const FRAME_WAIT_TIMEOUT_NS: u64 = 8_000_000;

/// Extent del swapchain a crear: manda el de la superficie si lo fija; si es
/// `u32::MAX` (no fijado) o `0` (ventana minimizada), se usa el tamaño pedido
/// acotado a los límites de la superficie, nunca `0×0`.
fn pick_extent(
    current: vk::Extent2D,
    requested_width: u32,
    requested_height: u32,
    min: vk::Extent2D,
    max: vk::Extent2D,
) -> vk::Extent2D {
    if current.width != u32::MAX && current.width > 0 && current.height > 0 {
        current
    } else {
        vk::Extent2D {
            width: requested_width
                .max(1)
                .clamp(min.width.max(1), max.width.max(1)),
            height: requested_height
                .max(1)
                .clamp(min.height.max(1), max.height.max(1)),
        }
    }
}

pub(super) struct SwapchainState {
    pub(super) handle: vk::SwapchainKHR,
    pub(super) format: vk::Format,
    pub(super) extent: vk::Extent2D,
    pub(super) views: Vec<vk::ImageView>,
    pub(super) images: Vec<vk::Image>,
    /// Un semáforo de presentación por imagen: reutilizar uno por frame slot podía
    /// señalarlo mientras la imagen anterior seguía en uso por el swapchain.
    pub(super) render_finished: Vec<vk::Semaphore>,
    pub(super) vsync: bool,
}

pub(super) fn create_swapchain(
    device: &ash::Device,
    surface_loader: &ash::khr::surface::Instance,
    swapchain_loader: &ash::khr::swapchain::Device,
    physical: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
    width: u32,
    height: u32,
    vsync: bool,
    old: vk::SwapchainKHR,
) -> Result<SwapchainState, VulkanError> {
    // FFI: consulta de surface y creación del swapchain. El estado vive en GpuInner.
    unsafe {
        let caps = surface_loader
            .get_physical_device_surface_capabilities(physical, surface)
            .map_err(|error| vk_error("consultar las capacidades de la superficie", error))?;
        let formats = surface_loader
            .get_physical_device_surface_formats(physical, surface)
            .map_err(|error| vk_error("consultar los formatos de la superficie", error))?;
        let modes = surface_loader
            .get_physical_device_surface_present_modes(physical, surface)
            .map_err(|error| vk_error("consultar los modos de presentación", error))?;
        let format = pick_surface_format(&formats).ok_or_else(|| {
            VulkanError::new("La superficie no ofrece ningún formato de color.".to_string())
        })?;
        let present = pick_present_mode(&modes, vsync);
        let extent = pick_extent(
            caps.current_extent,
            width,
            height,
            caps.min_image_extent,
            caps.max_image_extent,
        );
        let mut image_count = caps.min_image_count + 1;
        if caps.max_image_count > 0 && image_count > caps.max_image_count {
            image_count = caps.max_image_count;
        }
        let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST;
        if !caps
            .supported_usage_flags
            .contains(vk::ImageUsageFlags::TRANSFER_DST)
        {
            usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        }
        let alpha = if caps
            .supported_composite_alpha
            .contains(vk::CompositeAlphaFlagsKHR::OPAQUE)
        {
            vk::CompositeAlphaFlagsKHR::OPAQUE
        } else {
            vk::CompositeAlphaFlagsKHR::INHERIT
        };
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(image_count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(usage)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(caps.current_transform)
            .composite_alpha(alpha)
            .present_mode(present)
            .clipped(true)
            .old_swapchain(old);
        let handle = swapchain_loader
            .create_swapchain(&info, None)
            .map_err(|error| vk_error("crear el swapchain", error))?;
        let images = swapchain_loader
            .get_swapchain_images(handle)
            .map_err(|error| vk_error("obtener las imágenes del swapchain", error))?;
        let mut views = Vec::with_capacity(images.len());
        for image in &images {
            let view = device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(*image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format.format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|error| vk_error("crear la vista del swapchain", error))?;
            views.push(view);
        }
        let mut render_finished = Vec::with_capacity(images.len());
        for _ in &images {
            render_finished.push(
                device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                    .map_err(|error| {
                        vk_error("crear el semáforo de presentación del swapchain", error)
                    })?,
            );
        }
        Ok(SwapchainState {
            handle,
            format: format.format,
            extent,
            views,
            images,
            render_finished,
            vsync,
        })
    }
}

impl SharedGpu {
    pub fn extent(&self) -> vk::Extent2D {
        self.inner
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .extent
    }

    pub fn swapchain_format(&self) -> vk::Format {
        self.inner
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .format
    }

    pub fn resize(&self, width: u32, height: u32) -> Result<(), VulkanError> {
        self.recreate_swapchain(width, height, None)
    }

    pub fn set_vsync(&self, enabled: bool) -> Result<(), VulkanError> {
        let extent = self.extent();
        self.recreate_swapchain(extent.width, extent.height, Some(enabled))
    }

    pub(super) fn recreate_swapchain(
        &self,
        width: u32,
        height: u32,
        vsync: Option<bool>,
    ) -> Result<(), VulkanError> {
        // Minimizada: `Resized(0×0)` no recrea nada; al restaurar llega el
        // tamaño real y se recrea entonces (como `PresentTarget::resize`).
        if width == 0 || height == 0 {
            return Ok(());
        }
        unsafe {
            self.inner
                .device
                .device_wait_idle()
                .map_err(|error| vk_error("esperar la GPU antes de recrear el swapchain", error))?;
        }
        self.flush_retired_after_idle();
        let mut swapchain = self
            .inner
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let vsync = vsync.unwrap_or(swapchain.vsync);
        let old = swapchain.handle;
        let created = create_swapchain(
            &self.inner.device,
            &self.inner.surface_loader,
            &self.inner.swapchain_loader,
            self.inner.physical,
            self.inner.surface,
            width.max(1),
            height.max(1),
            vsync,
            old,
        )?;
        unsafe {
            for view in swapchain.views.drain(..) {
                self.inner.device.destroy_image_view(view, None);
            }
            for semaphore in swapchain.render_finished.drain(..) {
                self.inner.device.destroy_semaphore(semaphore, None);
            }
            self.inner.swapchain_loader.destroy_swapchain(old, None);
        }
        *swapchain = created;
        Ok(())
    }

    pub fn begin_frame(&self) -> Result<FrameTarget, FrameAcquire> {
        let slot = self.inner.frame_slot.fetch_add(1, Ordering::Relaxed) % FRAMES_IN_FLIGHT;
        let mut frames = self
            .inner
            .frames
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let frame = &mut frames[slot];
        let serialised = serialise_frames();
        unsafe {
            if serialised {
                // Diagnóstico: se espera a que la GPU quede ociosa antes de grabar. Así el
                // frame anterior no puede estar usando los targets/descriptores compartidos
                // que este frame reescribe. Desactivado por defecto; actívalo con `RAI_VK_SYNC_FRAMES=1`.
                self.inner.device.device_wait_idle().map_err(|error| {
                    FrameAcquire::Fail(vk_error("esperar a la GPU (modo serializado)", error))
                })?;
            }
            match self
                .inner
                .device
                .wait_for_fences(&[frame.fence], true, FRAME_WAIT_TIMEOUT_NS)
            {
                Ok(()) => {}
                Err(vk::Result::TIMEOUT) => return Err(FrameAcquire::Skip),
                Err(error) => {
                    return Err(FrameAcquire::Fail(vk_error(
                        "esperar el frame anterior",
                        error,
                    )));
                }
            }
        }
        if serialised {
            self.flush_retired_after_idle();
        }
        self.note_frame_boundary(MAIN_STREAM, slot);
        let swapchain = self
            .inner
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if swapchain.extent.width == 0 || swapchain.extent.height == 0 {
            return Err(FrameAcquire::Skip);
        }
        let acquired = unsafe {
            self.inner.swapchain_loader.acquire_next_image(
                swapchain.handle,
                FRAME_WAIT_TIMEOUT_NS,
                frame.acquire,
                vk::Fence::null(),
            )
        };
        let image_index = match acquired {
            Ok((index, _suboptimal)) => index,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Err(FrameAcquire::Outdated),
            Err(vk::Result::NOT_READY) | Err(vk::Result::TIMEOUT) => {
                return Err(FrameAcquire::Skip);
            }
            Err(error) => {
                return Err(FrameAcquire::Fail(vk_error(
                    "adquirir la imagen del swapchain",
                    error,
                )));
            }
        };
        unsafe {
            // El fence solo se reinicia tras adquirir: reiniciarlo antes de un
            // `Skip` lo dejaba sin señal y el slot colgaba en el siguiente wait.
            self.inner
                .device
                .reset_fences(&[frame.fence])
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error("reiniciar el fence del frame", error))
                })?;
            self.inner
                .device
                .reset_command_buffer(frame.command, vk::CommandBufferResetFlags::empty())
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error("reiniciar el command buffer", error))
                })?;
            self.inner
                .device
                .begin_command_buffer(frame.command, &vk::CommandBufferBeginInfo::default())
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error("abrir el command buffer del frame", error))
                })?;
        }
        Ok(FrameTarget {
            slot,
            image_index,
            command: frame.command,
            color_view: swapchain.views[image_index as usize],
            color_image: swapchain.images[image_index as usize],
            extent: swapchain.extent,
            offset: vk::Offset2D::default(),
            format: swapchain.format,
        })
    }

    pub fn submit_and_present(&self, frame: &FrameTarget) -> Result<(), FrameAcquire> {
        unsafe {
            self.inner
                .device
                .end_command_buffer(frame.command)
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error("cerrar el command buffer del frame", error))
                })?;
        }
        let frames = self
            .inner
            .frames
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let sync = &frames[frame.slot];
        let swapchain = self
            .inner
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let wait_semaphores = [sync.acquire];
        let signal_semaphores = [swapchain.render_finished[frame.image_index as usize]];
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let command_buffers = [frame.command];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&wait_semaphores)
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(&command_buffers)
            .signal_semaphores(&signal_semaphores);
        let queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        self.note_frame_submitted(MAIN_STREAM, frame.slot);
        let submitted = unsafe {
            self.inner
                .device
                .queue_submit(*queue, &[submit], sync.fence)
        };
        if let Err(error) = submitted {
            self.note_frame_submit_failed(MAIN_STREAM, frame.slot);
            return Err(FrameAcquire::Fail(vk_error("enviar el frame", error)));
        }
        let indices = [frame.image_index];
        let swapchains = [swapchain.handle];
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal_semaphores)
            .swapchains(&swapchains)
            .image_indices(&indices);
        let presented = unsafe { self.inner.swapchain_loader.queue_present(*queue, &present) };
        // En modo serializado la cola se suelta ANTES de esperar: así ninguna otra ruta (uploads
        // `one_shot`) se bloquea contra el wait. Esperar aquí, y no solo en `begin_frame`, es lo
        // que protege los recursos: el `Drop` de un buffer/imagen de un frame ya enviado todavía
        // estaría en vuelo si nos quedáramos con el wait sólo al principio del siguiente frame
        // (la validación lo reportaba como `vkDestroyBuffer(): can't be called on VkBuffer ...
        // currently in use by VkCommandBuffer`).
        drop(queue);
        let result = match presented {
            Ok(false) => Ok(()),
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Err(FrameAcquire::Outdated),
            Err(vk::Result::ERROR_SURFACE_LOST_KHR) => Err(FrameAcquire::Outdated),
            Err(error) => Err(FrameAcquire::Fail(vk_error("presentar el frame", error))),
        };
        if serialise_frames() {
            unsafe {
                self.inner.device.device_wait_idle().map_err(|error| {
                    FrameAcquire::Fail(vk_error("esperar a la GPU (presentado)", error))
                })?;
            }
            self.flush_retired_after_idle();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::pick_extent;
    use ash::vk;

    fn extent(width: u32, height: u32) -> vk::Extent2D {
        vk::Extent2D { width, height }
    }

    #[test]
    fn surface_extent_wins_when_fixed() {
        assert_eq!(
            pick_extent(
                extent(800, 600),
                1024,
                768,
                extent(1, 1),
                extent(4096, 4096)
            ),
            extent(800, 600)
        );
    }

    #[test]
    fn minimized_zero_extent_falls_back_to_requested_never_zero() {
        // Minimizada: la superficie reporta 0×0; el swapchain no debe nacer 0×0.
        let picked = pick_extent(extent(0, 0), 1024, 768, extent(1, 1), extent(4096, 4096));
        assert_eq!(picked, extent(1024, 768));
        // Solicitud 0×0 tampoco produce una extensión cero.
        let picked = pick_extent(extent(0, 0), 0, 0, extent(0, 0), extent(4096, 4096));
        assert_eq!(picked, extent(1, 1));
    }

    #[test]
    fn unspecified_extent_clamps_requested_to_surface_limits() {
        let picked = pick_extent(
            extent(u32::MAX, u32::MAX),
            9999,
            10,
            extent(100, 50),
            extent(1920, 1080),
        );
        assert_eq!(picked, extent(1920, 50));
    }
}
