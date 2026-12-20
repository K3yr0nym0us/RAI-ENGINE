//! Vulkan/egui presentation for the launcher window.

use ash::vk;
use rai_engine_ui::overlay::{
    EguiOverlayBackground, EguiOverlayTarget, OverlayRenderer, create_overlay_renderer,
    record_egui_overlay,
};
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::{FrameAcquire, SharedGpu, VulkanOptions};
use winit::window::Window;

use crate::theme;

pub struct LauncherGpu {
    egui_renderer: OverlayRenderer,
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

        let egui_renderer = create_overlay_renderer(&gpu, format)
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

        let target = EguiOverlayTarget {
            command: frame.command,
            color_image: frame.color_image,
            color_view: frame.color_view,
            extent: frame.extent,
            render_area: vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: frame.extent,
            },
            pixels_per_point: full_output.pixels_per_point,
        };
        unsafe {
            record_egui_overlay(
                self.gpu.device(),
                &mut self.egui_renderer,
                &target,
                EguiOverlayBackground::Clear(self.clear),
                &primitives,
                true,
            )
        }
        .map_err(|error| format!("No se pudo grabar egui: {error}"))?;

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
