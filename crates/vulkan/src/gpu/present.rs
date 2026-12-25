//! Superficie y swapchain extra sobre el mismo `SharedGpu`.
//!
//! El editor usa esto para ventanas nativas secundarias (modales): no se crea
//! otro device. El present no usa FIFO ni `device_wait_idle`: esa combinación
//! congelaba el motor al minimizar o desenfocar la modal. El `Drop` destruye
//! solo esta superficie.

use ash::vk;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use super::super::error::{VulkanError, vk_error};
use super::frame::create_frames;
use super::frame_driver::FrameDriver;
use super::swapchain::create_swapchain;
use super::{FRAMES_IN_FLIGHT, FrameAcquire, FrameTarget, SharedGpu};
pub struct PresentTarget {
    gpu: SharedGpu,
    surface_loader: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    driver: FrameDriver,
    command_pool: vk::CommandPool,
}

impl PresentTarget {
    pub fn new(gpu: SharedGpu, window: &Window) -> Result<Self, VulkanError> {
        let display = window
            .display_handle()
            .map_err(|error| VulkanError::new(format!("Ventana sin display handle: {error}")))?
            .as_raw();
        let window_handle = window
            .window_handle()
            .map_err(|error| VulkanError::new(format!("Ventana sin window handle: {error}")))?
            .as_raw();
        let surface = unsafe {
            ash_window::create_surface(gpu.entry(), gpu.instance(), display, window_handle, None)
                .map_err(|error| vk_error("crear la superficie secundaria", error))?
        };
        let surface_loader = ash::khr::surface::Instance::new(gpu.entry(), gpu.instance());
        let swapchain_loader = ash::khr::swapchain::Device::new(gpu.instance(), gpu.device());

        let supported = unsafe {
            surface_loader.get_physical_device_surface_support(
                gpu.physical_device(),
                gpu.queue_family_index(),
                surface,
            )
        }
        .map_err(|error| vk_error("consultar presentación en la ventana secundaria", error))?;
        if !supported {
            unsafe {
                surface_loader.destroy_surface(surface, None);
            }
            return Err(VulkanError::new(
                "La cola del editor no puede presentar en esta ventana.".to_string(),
            ));
        }

        let size = window.inner_size();
        let swapchain = create_swapchain(
            gpu.device(),
            &surface_loader,
            &swapchain_loader,
            gpu.physical_device(),
            surface,
            size.width.max(1),
            size.height.max(1),
            // MAILBOX/IMMEDIATE: un FIFO extra en la misma cola que el editor se
            // queda esperando el vblank de una surface en segundo plano y congela el motor.
            false,
            vk::SwapchainKHR::null(),
        )?;
        let command_pool = unsafe {
            gpu.device().create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(gpu.queue_family_index())
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .map_err(|error| vk_error("crear el command pool de la ventana secundaria", error))?;
        let frames = unsafe { create_frames(gpu.device(), command_pool)? };
        // Copy fence handles before moving frames into the driver so the retirement
        // queue can poll this secondary stream when it goes idle.
        let fences: [vk::Fence; FRAMES_IN_FLIGHT] = std::array::from_fn(|i| frames[i].fence);
        let stream = gpu.register_frame_stream(fences);
        let driver = FrameDriver::new(swapchain_loader, swapchain, frames, stream, "ventana extra");

        Ok(Self {
            gpu,
            surface_loader,
            surface,
            driver,
            command_pool,
        })
    }

    pub fn swapchain_format(&self) -> vk::Format {
        self.driver.swapchain_format()
    }

    pub fn command_pool(&self) -> vk::CommandPool {
        self.command_pool
    }

    pub fn gpu(&self) -> &SharedGpu {
        &self.gpu
    }

    pub fn resize(&self, width: u32, height: u32) -> Result<(), VulkanError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        unsafe {
            self.gpu.device().device_wait_idle().map_err(|error| {
                vk_error("esperar la GPU antes de recrear el swapchain extra", error)
            })?;
        }
        self.gpu.flush_retired_after_idle();
        self.driver.recreate_swapchain(
            self.gpu.device(),
            &self.surface_loader,
            self.gpu.physical_device(),
            self.surface,
            width.max(1),
            height.max(1),
            None,
        )
    }

    pub fn begin_frame(&self) -> Result<FrameTarget, FrameAcquire> {
        self.driver.begin_frame(&self.gpu.inner)
    }

    pub fn submit_and_present(&self, frame: &FrameTarget) -> Result<(), FrameAcquire> {
        self.driver.submit_and_present(&self.gpu.inner, frame)
    }
}

impl Drop for PresentTarget {
    fn drop(&mut self) {
        if unsafe { self.gpu.device().device_wait_idle().is_ok() } {
            self.gpu.flush_retired_after_idle();
        }
        let stream = self.driver.stream();
        // Unregister before destroying fences: note_frame_boundary may poll
        // registered fence handles (get_fence_status is read-only). The device is
        // idle and retired resources were flushed above, so no pending mark needs
        // this stream.
        self.gpu.unregister_frame_stream(stream);
        // SAFETY: device is idle (or teardown is already failing), no in-flight
        // work references these handles, and the stream is no longer registered.
        unsafe {
            self.driver.destroy(self.gpu.device());
            self.gpu
                .device()
                .destroy_command_pool(self.command_pool, None);
            self.surface_loader.destroy_surface(self.surface, None);
        }
    }
}
