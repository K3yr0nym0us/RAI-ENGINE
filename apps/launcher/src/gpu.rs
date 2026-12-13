//! Vulkan/egui presentation for the launcher window.

use ash::vk;
use egui_ash_renderer::{
    DynamicRendering, Options, RenderMode, Renderer, allocator::DefaultAllocator,
};
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::gpu::cmd_image_barrier;
use rai_engine_vulkan::select::is_srgb_format;
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, FrameAcquire, SharedGpu, VulkanOptions};
use winit::window::Window;

use crate::theme;

pub struct LauncherGpu {
    egui_renderer: Renderer<DefaultAllocator>,
    textures: EguiTextureSync,
    gpu: SharedGpu,
    clear: vk::ClearValue,
    pending_texture_ops: Vec<PendingTextureOp>,
}

impl LauncherGpu {
    pub fn new(window: &Window) -> Result<Self, String> {
        // Misma fuente única que el editor: el check persistido, leído al arrancar.
        let options = VulkanOptions {
            validation: Some(rai_engine_core::preferences::effective_vulkan_validation()),
            ..VulkanOptions::default()
        };
        let gpu = SharedGpu::new(window, &options).map_err(|error| error.to_string())?;
        let format = gpu.swapchain_format();
        let textures = EguiTextureSync::new(gpu.clone())?;

        let egui_renderer = Renderer::with_default_allocator(
            gpu.instance(),
            gpu.physical_device(),
            gpu.device().clone(),
            RenderMode::DynamicRendering(DynamicRendering {
                color_attachment_format: format,
                depth_attachment_format: None,
                stencil_attachment_format: None,
            }),
            Options {
                in_flight_frames: FRAMES_IN_FLIGHT,
                enable_depth_test: false,
                enable_depth_write: false,
                srgb_framebuffer: is_srgb_format(format),
            },
        )
        .map_err(|error| format!("No se pudo crear el renderer egui del launcher: {error}"))?;

        Ok(Self {
            egui_renderer,
            textures,
            gpu,
            clear: vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: theme::clear_color(),
                },
            },
            pending_texture_ops: Vec::new(),
        })
    }

    pub fn max_texture_dimension_2d(&self) -> u32 {
        self.gpu.max_image_dimension()
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.gpu
            .resize(width, height)
            .map_err(|error| error.to_string())
    }

    /// Runs the egui pass and presents the frame.
    pub fn render(
        &mut self,
        window: &Window,
        egui_ctx: &egui::Context,
        egui_state: &mut egui_winit::State,
        build: impl FnMut(&mut egui::Ui),
    ) -> Result<std::time::Duration, String> {
        let raw_input = egui_state.take_egui_input(window);
        let mut full_output = egui_ctx.run_ui(raw_input, build);
        let texture_sets = std::mem::take(&mut full_output.textures_delta.set);
        let texture_frees = std::mem::take(&mut full_output.textures_delta.free);
        egui_state.handle_platform_output(window, full_output.platform_output);

        let mut primitives = egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let repaint_delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|output| output.repaint_delay)
            .unwrap_or(std::time::Duration::ZERO);

        let frame = match self.gpu.begin_frame() {
            Ok(frame) => frame,
            // `Skip` = sin imagen esta vez: se reintenta sin recrear el
            // swapchain; recrear es solo para `Outdated`.
            Err(FrameAcquire::Skip) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                return Ok(std::time::Duration::ZERO);
            }
            Err(FrameAcquire::Outdated) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                self.reconfigure(window)?;
                return Ok(std::time::Duration::ZERO);
            }
            Err(FrameAcquire::Fail(error)) => {
                EguiTextureSync::stash_skipped(
                    &mut self.pending_texture_ops,
                    texture_sets,
                    texture_frees,
                );
                return Err(error.to_string());
            }
        };

        let current_sets = texture_sets
            .into_iter()
            .map(|(id, deltas)| (id, deltas.into_iter().collect()))
            .collect::<Vec<_>>();
        self.textures
            .apply(
                &mut self.egui_renderer,
                frame.command,
                frame.slot,
                &mut self.pending_texture_ops,
                current_sets,
            )
            .map_err(|error| format!("No se pudieron subir texturas egui: {error}"))?;
        self.textures.remap(&mut primitives);

        let command = frame.command;
        let extent = frame.extent;
        let device = self.gpu.device();

        unsafe {
            cmd_image_barrier(
                device,
                command,
                frame.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::empty(),
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            );

            let attachment = vk::RenderingAttachmentInfo::default()
                .image_view(frame.color_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(self.clear);
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&attachment));
            device.cmd_begin_rendering(command, &rendering);
        }

        self.egui_renderer
            .cmd_draw(command, extent, full_output.pixels_per_point, &primitives)
            .map_err(|error| format!("No se pudo grabar egui: {error}"))?;

        unsafe {
            device.cmd_end_rendering(command);
            cmd_image_barrier(
                device,
                command,
                frame.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::empty(),
            );
        }

        match self.gpu.submit_and_present(&frame) {
            Ok(()) | Err(FrameAcquire::Skip) => {}
            Err(FrameAcquire::Outdated) => self.reconfigure(window)?,
            Err(FrameAcquire::Fail(error)) => return Err(error.to_string()),
        }

        let frees: Vec<_> = texture_frees.into_iter().collect();
        self.textures.queue_frees(frame.slot, &frees);

        Ok(repaint_delay)
    }

    fn reconfigure(&mut self, window: &Window) -> Result<(), String> {
        let size = window.inner_size();
        self.resize(size.width, size.height)
    }
}

impl Drop for LauncherGpu {
    fn drop(&mut self) {
        unsafe {
            let _ = self.gpu.device().device_wait_idle();
        }
    }
}
