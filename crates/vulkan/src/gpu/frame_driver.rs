use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ash::vk;

use super::super::error::vk_error;
use super::context::serialise_frames;
use super::frame::FrameSync;
use super::swapchain::{SwapchainState, create_swapchain};
use super::{FRAMES_IN_FLIGHT, FrameAcquire, FrameStreamId, FrameTarget, GpuInner};

/// Timeout for fence waits / swapchain image acquisition. `u64::MAX` would block
/// the whole event loop if DWM does not complete present for a minimized/occluded surface.
const FRAME_WAIT_TIMEOUT_NS: u64 = 8_000_000;

/// Per-swapchain frame state machine shared by the main `SharedGpu` swapchain and
/// auxiliary `PresentTarget` windows.
pub(super) struct FrameDriver {
    swapchain_loader: ash::khr::swapchain::Device,
    swapchain: Mutex<SwapchainState>,
    frames: Mutex<[FrameSync; FRAMES_IN_FLIGHT]>,
    frame_slot: AtomicUsize,
    stream: FrameStreamId,
    label: &'static str,
}

impl FrameDriver {
    pub(super) fn new(
        swapchain_loader: ash::khr::swapchain::Device,
        swapchain: SwapchainState,
        frames: [FrameSync; FRAMES_IN_FLIGHT],
        stream: FrameStreamId,
        label: &'static str,
    ) -> Self {
        Self {
            swapchain_loader,
            swapchain: Mutex::new(swapchain),
            frames: Mutex::new(frames),
            frame_slot: AtomicUsize::new(0),
            stream,
            label,
        }
    }

    pub(super) fn swapchain_format(&self) -> vk::Format {
        self.swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .format
    }

    pub(super) fn readback_supported(&self) -> bool {
        self.swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .readback
    }

    pub(super) fn extent(&self) -> vk::Extent2D {
        self.swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .extent
    }

    pub(super) fn stream(&self) -> FrameStreamId {
        self.stream
    }

    pub(super) fn recreate_swapchain(
        &self,
        device: &ash::Device,
        surface_loader: &ash::khr::surface::Instance,
        physical: vk::PhysicalDevice,
        surface: vk::SurfaceKHR,
        width: u32,
        height: u32,
        vsync: Option<bool>,
    ) -> Result<(), super::super::error::VulkanError> {
        let mut swapchain = self
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let vsync = vsync.unwrap_or(swapchain.vsync);
        let old = swapchain.handle;
        let created = create_swapchain(
            device,
            surface_loader,
            &self.swapchain_loader,
            physical,
            surface,
            width.max(1),
            height.max(1),
            vsync,
            old,
        )?;
        // FFI: destruction of old swapchain resources after caller has ensured the device is idle.
        unsafe {
            for view in swapchain.views.drain(..) {
                device.destroy_image_view(view, None);
            }
            for semaphore in swapchain.render_finished.drain(..) {
                device.destroy_semaphore(semaphore, None);
            }
            self.swapchain_loader.destroy_swapchain(old, None);
        }
        *swapchain = created;
        Ok(())
    }

    pub(super) fn begin_frame(&self, inner: &GpuInner) -> Result<FrameTarget, FrameAcquire> {
        let slot = self.frame_slot.fetch_add(1, Ordering::Relaxed) % FRAMES_IN_FLIGHT;
        let mut frames = self
            .frames
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let frame = &mut frames[slot];
        let serialised = serialise_frames();
        // FFI: Vulkan wait/reset/command-buffer calls; handles are owned by this driver/inner.
        unsafe {
            if serialised {
                inner.device.device_wait_idle().map_err(|error| {
                    FrameAcquire::Fail(vk_error(
                        &format!("esperar a la GPU antes del frame ({})", self.label),
                        error,
                    ))
                })?;
            }
            match inner
                .device
                .wait_for_fences(&[frame.fence], true, FRAME_WAIT_TIMEOUT_NS)
            {
                Ok(()) => {}
                Err(vk::Result::TIMEOUT) => return Err(FrameAcquire::Skip),
                Err(error) => {
                    return Err(FrameAcquire::Fail(vk_error(
                        &format!("esperar el frame anterior ({})", self.label),
                        error,
                    )));
                }
            }
        }
        if serialised {
            inner.flush_retired_after_idle();
        }
        inner.note_frame_boundary(self.stream, slot);
        let swapchain = self
            .swapchain
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if swapchain.extent.width == 0 || swapchain.extent.height == 0 {
            return Err(FrameAcquire::Skip);
        }
        let acquired = unsafe {
            self.swapchain_loader.acquire_next_image(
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
                    &format!("adquirir la imagen del swapchain ({})", self.label),
                    error,
                )));
            }
        };
        // FFI: reset/begin are only done after a successful acquire so a Skip does not
        // leave the slot fence unsignaled.
        unsafe {
            inner.device.reset_fences(&[frame.fence]).map_err(|error| {
                FrameAcquire::Fail(vk_error(
                    &format!("reiniciar el fence del frame ({})", self.label),
                    error,
                ))
            })?;
            inner
                .device
                .reset_command_buffer(frame.command, vk::CommandBufferResetFlags::empty())
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error(
                        &format!("reiniciar el command buffer ({})", self.label),
                        error,
                    ))
                })?;
            inner
                .device
                .begin_command_buffer(frame.command, &vk::CommandBufferBeginInfo::default())
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error(
                        &format!("abrir el command buffer del frame ({})", self.label),
                        error,
                    ))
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

    pub(super) fn submit_and_present(
        &self,
        inner: &GpuInner,
        frame: &FrameTarget,
    ) -> Result<(), FrameAcquire> {
        unsafe {
            inner
                .device
                .end_command_buffer(frame.command)
                .map_err(|error| {
                    FrameAcquire::Fail(vk_error(
                        &format!("cerrar el command buffer ({})", self.label),
                        error,
                    ))
                })?;
        }
        let frames = self
            .frames
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let sync = &frames[frame.slot];
        let swapchain = self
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
        let queue = inner.lock_queue();
        inner.note_frame_submitted(self.stream, frame.slot);
        let submitted = unsafe { inner.device.queue_submit(*queue, &[submit], sync.fence) };
        if let Err(error) = submitted {
            inner.note_frame_submit_failed(self.stream, frame.slot);
            return Err(FrameAcquire::Fail(vk_error(
                &format!("enviar el frame ({})", self.label),
                error,
            )));
        }
        let indices = [frame.image_index];
        let swapchains = [swapchain.handle];
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal_semaphores)
            .swapchains(&swapchains)
            .image_indices(&indices);
        let presented = unsafe { self.swapchain_loader.queue_present(*queue, &present) };
        // Drop the queue guard before any serialised idle wait: one_shot uploads must not
        // block on the held queue lock.
        drop(queue);
        let result = match presented {
            Ok(false) => Ok(()),
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Err(FrameAcquire::Outdated),
            Err(vk::Result::ERROR_SURFACE_LOST_KHR) => Err(FrameAcquire::Outdated),
            Err(error) => Err(FrameAcquire::Fail(vk_error(
                &format!("presentar el frame ({})", self.label),
                error,
            ))),
        };
        if serialise_frames() {
            unsafe {
                inner.device.device_wait_idle().map_err(|error| {
                    FrameAcquire::Fail(vk_error(
                        &format!("esperar a la GPU tras presentar ({})", self.label),
                        error,
                    ))
                })?;
            }
            inner.flush_retired_after_idle();
        }
        result
    }

    /// Destroys swapchain/frame resources owned by this driver.
    ///
    /// # Safety
    /// The device must be idle (no frames in flight) and all handles owned by this
    /// driver must still be valid and not destroyed elsewhere.
    pub(super) unsafe fn destroy(&mut self, device: &ash::Device) {
        let frames = self
            .frames
            .get_mut()
            .unwrap_or_else(|poison| poison.into_inner());
        for frame in frames.iter() {
            device.destroy_semaphore(frame.acquire, None);
            device.destroy_fence(frame.fence, None);
        }
        let swapchain = self
            .swapchain
            .get_mut()
            .unwrap_or_else(|poison| poison.into_inner());
        for view in swapchain.views.drain(..) {
            device.destroy_image_view(view, None);
        }
        for semaphore in swapchain.render_finished.drain(..) {
            device.destroy_semaphore(semaphore, None);
        }
        self.swapchain_loader
            .destroy_swapchain(swapchain.handle, None);
    }
}
