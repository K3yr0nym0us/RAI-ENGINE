//! Offscreen editor viewport capture (MCP `screenshot` / `capture_viewport`).
//!
//! The capture renders into the auxiliary snapshot renderer with the editor
//! camera, normal visual settings and hover masked out. It never touches the
//! presented frame, so the user keeps seeing hover highlights without flicker
//! and their stored hover state is restored untouched.

use ash::vk;
use winit::dpi::PhysicalSize;

use super::State;
use crate::engine3d::engine::commands::system::{validate_capture_png_path, write_capture_png};
use crate::engine3d::vulkan::FrameRenderer;
use crate::engine3d::vulkan::gpu::{
    FrameTarget, GpuBuffer, MemoryLocation, WorkStream, cmd_image_barrier,
};

impl State {
    /// Renders the current editor viewport offscreen and saves it as PNG.
    /// Synchronous (rare agent/debug operation): waits for the GPU before and
    /// after, so the shared state and HUD renderer slots are never raced.
    pub(crate) fn capture_viewport_png(
        &mut self,
        path: &str,
        include_ui: bool,
    ) -> Result<(u32, u32), String> {
        validate_capture_png_path(path)?;
        let extent = vk::Extent2D {
            width: self.size.width,
            height: self.size.height,
        };
        if extent.width == 0 || extent.height == 0 {
            return Err("the viewport has no size to capture".to_string());
        }
        if self.agent_snapshot.job.is_some() || self.agent_snapshot.png.is_some() {
            return Err("another agent screenshot is still in progress".to_string());
        }
        let gpu = self.vulkan.clone();
        gpu.wait_idle()
            .map_err(|error| format!("could not wait before the viewport capture: {error}"))?;
        if self.agent_snapshot.work.is_none() {
            let stream = WorkStream::new(&gpu, "viewport-capture").map_err(|error| {
                format!("could not create the viewport capture stream: {error}")
            })?;
            self.agent_snapshot.work = Some(stream);
        }
        let target_ready = self
            .agent_snapshot
            .target
            .as_ref()
            .is_some_and(|(current, _)| *current == extent);
        if !target_ready {
            let target = gpu
                .create_image(
                    extent,
                    gpu.swapchain_format(),
                    vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    vk::ImageAspectFlags::COLOR,
                    "viewport-capture-target",
                )
                .map_err(|error| error.to_string())?;
            self.agent_snapshot.target = Some((extent, target));
        }
        let Some((target_view, target_image)) = self
            .agent_snapshot
            .target
            .as_ref()
            .map(|(_, target)| (target.view, target.image))
        else {
            return Err("the viewport capture target is missing".to_string());
        };
        let mut capture_renderer = match self.agent_snapshot_renderer.take() {
            Some(renderer) => renderer,
            None => match FrameRenderer::new_for_extent(&gpu, self.texture_array.image(), extent) {
                Ok(renderer) => renderer,
                Err(error) => {
                    return Err(format!(
                        "could not create the viewport capture renderer: {error}"
                    ));
                }
            },
        };
        if let Err(error) = capture_renderer.set_offscreen_extent(extent) {
            self.agent_snapshot_renderer = Some(capture_renderer);
            return Err(format!(
                "could not resize the viewport capture renderer: {error}"
            ));
        }
        let byte_len = u64::from(extent.width)
            .checked_mul(u64::from(extent.height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "the viewport capture size overflows".to_string())?;
        let readback = match gpu.create_buffer(
            byte_len,
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
            "viewport-capture-readback",
        ) {
            Ok(buffer) => buffer,
            Err(error) => {
                self.agent_snapshot_renderer = Some(capture_renderer);
                return Err(error.to_string());
            }
        };
        let command = match self.agent_snapshot.work.as_ref().map(|work| work.begin()) {
            Some(Ok(command)) => command,
            Some(Err(error)) => {
                self.agent_snapshot_renderer = Some(capture_renderer);
                return Err(format!("could not begin the viewport capture: {error}"));
            }
            None => {
                self.agent_snapshot_renderer = Some(capture_renderer);
                return Err("the viewport capture stream is missing".to_string());
            }
        };

        let main_renderer = self.frame_renderer.replace(capture_renderer);
        let saved = self.save_offscreen_state();
        self.snapshot_camera = None;
        self.snapshot_mode = false;
        self.suppress_mouse_hover = true;
        self.capture_frame = true;
        self.capture_include_ui = include_ui;
        self.size = PhysicalSize::new(extent.width, extent.height);

        let frame = FrameTarget {
            slot: 0,
            image_index: 0,
            command,
            color_view: target_view,
            color_image: target_image,
            extent,
            offset: vk::Offset2D::default(),
            format: gpu.swapchain_format(),
        };
        let record_result = (|| -> Result<(), String> {
            self.render_into(&frame)
                .map_err(|error| format!("could not render the viewport capture: {error:?}"))?;
            record_target_readback(
                self.vulkan.device(),
                command,
                target_image,
                &readback,
                extent,
            );
            Ok(())
        })();

        self.restore_offscreen_state(saved);
        let capture_renderer = self
            .frame_renderer
            .take()
            .expect("capture renderer was installed");
        self.frame_renderer = main_renderer;
        self.agent_snapshot_renderer = Some(capture_renderer);

        if let Err(error) = record_result {
            if let Some(work) = self.agent_snapshot.work.as_ref() {
                work.abort();
            }
            return Err(error);
        }
        let submit_result = self
            .agent_snapshot
            .work
            .as_ref()
            .ok_or_else(|| "the viewport capture stream is missing".to_string())
            .and_then(|work| {
                work.submit()
                    .map_err(|error| format!("could not submit the viewport capture: {error}"))
            });
        if let Err(error) = submit_result {
            return Err(error);
        }
        if let Err(error) = gpu.wait_idle() {
            return Err(format!("could not wait for the viewport capture: {error}"));
        }
        if let Some(work) = self.agent_snapshot.work.as_ref() {
            while !work.poll() {
                std::thread::yield_now();
            }
        }
        let len = extent.width as usize * extent.height as usize * 4;
        let mut rgba = readback
            .mapped_bytes()
            .and_then(|bytes| bytes.get(..len))
            .ok_or_else(|| "the viewport capture readback is incomplete".to_string())?
            .to_vec();
        swapchain_to_rgba8(&mut rgba, gpu.swapchain_format())?;
        write_capture_png(path, extent.width, extent.height, &rgba)
    }
}

/// Copies the final offscreen color image (scene + optional gizmos/HUD) into
/// a host-visible readback buffer. The image is left in COLOR_ATTACHMENT_OPTIMAL.
fn record_target_readback(
    device: &ash::Device,
    command: vk::CommandBuffer,
    image: vk::Image,
    readback: &GpuBuffer,
    extent: vk::Extent2D,
) {
    cmd_image_barrier(
        device,
        command,
        image,
        vk::ImageAspectFlags::COLOR,
        1,
        1,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        vk::PipelineStageFlags::TRANSFER,
        vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        vk::AccessFlags::TRANSFER_READ,
    );
    let region = vk::BufferImageCopy::default()
        .image_subresource(vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
        .image_extent(vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        });
    // SAFETY: the command buffer is recording outside a render pass and the
    // readback buffer holds the whole target extent (checked by the caller).
    unsafe {
        device.cmd_copy_image_to_buffer(
            command,
            image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback.buffer,
            &[region],
        );
    }
    cmd_image_barrier(
        device,
        command,
        image,
        vk::ImageAspectFlags::COLOR,
        1,
        1,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        vk::PipelineStageFlags::TRANSFER,
        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        vk::AccessFlags::TRANSFER_READ,
        vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
    );
}

/// Swapchain bytes are already display encoded; only order and alpha change.
fn swapchain_to_rgba8(bytes: &mut [u8], format: vk::Format) -> Result<(), String> {
    let swap_red_blue = match format {
        vk::Format::B8G8R8A8_SRGB | vk::Format::B8G8R8A8_UNORM => true,
        vk::Format::R8G8B8A8_SRGB
        | vk::Format::R8G8B8A8_UNORM
        | vk::Format::A8B8G8R8_SRGB_PACK32
        | vk::Format::A8B8G8R8_UNORM_PACK32 => false,
        other => return Err(format!("unsupported window format for capture: {other:?}")),
    };
    for pixel in bytes.as_chunks_mut::<4>().0 {
        if swap_red_blue {
            pixel.swap(0, 2);
        }
        pixel[3] = 255;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ash::vk;

    use super::swapchain_to_rgba8;

    #[test]
    fn swapchain_bytes_become_opaque_rgba() {
        let mut bgra = vec![1, 2, 3, 0];
        swapchain_to_rgba8(&mut bgra, vk::Format::B8G8R8A8_SRGB).unwrap();
        assert_eq!(bgra, [3, 2, 1, 255]);
        let mut rgba = vec![1, 2, 3, 0];
        swapchain_to_rgba8(&mut rgba, vk::Format::R8G8B8A8_UNORM).unwrap();
        assert_eq!(rgba, [1, 2, 3, 255]);
        assert!(swapchain_to_rgba8(&mut rgba, vk::Format::R16G16B16A16_SFLOAT).is_err());
    }
}
