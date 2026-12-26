//! Viewport capture with the game HUD and menus, as the player sees them.
//! The HUD is only drawn on the swapchain, so the viewport rect is copied from
//! there while the frame is recorded and read back on the following frame.

use ash::vk;

use super::State;
use crate::engine3d::vulkan::gpu::{FrameTarget, GpuBuffer, MemoryLocation, cmd_image_barrier};

pub(crate) enum UiCapture {
    Requested {
        path: String,
    },
    Recorded {
        path: String,
        readback: GpuBuffer,
        width: u32,
        height: u32,
        format: vk::Format,
    },
}

impl State {
    pub(crate) fn request_ui_capture(&mut self, path: &str) -> Result<(), String> {
        if !self.vulkan.swapchain_readback_supported() {
            return Err("the window surface does not allow reading it back".into());
        }
        if self.ui_capture.is_some() {
            return Err("another capture is still in progress".into());
        }
        self.ui_capture = Some(UiCapture::Requested {
            path: path.to_string(),
        });
        Ok(())
    }

    /// Records the copy of the finished viewport. Call after the HUD pass.
    pub(crate) fn record_ui_capture(&mut self, frame: &FrameTarget) {
        let path = match self.ui_capture.take() {
            Some(UiCapture::Requested { path }) => path,
            other => {
                self.ui_capture = other;
                return;
            }
        };
        let vk::Extent2D { width, height } = frame.extent;
        let byte_len = u64::from(width) * u64::from(height) * 4;
        let readback = match self.vulkan.create_buffer(
            byte_len.max(4),
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
            "ui-capture-readback",
        ) {
            Ok(buffer) => buffer,
            Err(error) => {
                self.report_capture(&path, Err(error.to_string()));
                return;
            }
        };
        let device = self.vulkan.device();
        cmd_image_barrier(
            device,
            frame.command,
            frame.color_image,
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
            .image_offset(vk::Offset3D {
                x: frame.offset.x,
                y: frame.offset.y,
                z: 0,
            })
            .image_extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            });
        // SAFETY: the command buffer is recording outside a render pass, the
        // swapchain was created with TRANSFER_SRC (checked on request), the
        // rect is the frame's own draw area and the buffer holds all of it.
        // The buffer's destruction is deferred past in-flight frames.
        unsafe {
            device.cmd_copy_image_to_buffer(
                frame.command,
                frame.color_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                readback.buffer,
                &[region],
            );
        }
        cmd_image_barrier(
            device,
            frame.command,
            frame.color_image,
            vk::ImageAspectFlags::COLOR,
            1,
            1,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::TRANSFER_READ,
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        );
        self.ui_capture = Some(UiCapture::Recorded {
            path,
            readback,
            width,
            height,
            format: self.vulkan.swapchain_format(),
        });
    }

    /// Writes the PNG of a copy recorded by an earlier, already submitted frame.
    pub(crate) fn finish_ui_capture(&mut self) {
        let (path, readback, width, height, format) = match self.ui_capture.take() {
            Some(UiCapture::Recorded {
                path,
                readback,
                width,
                height,
                format,
            }) => (path, readback, width, height, format),
            other => {
                self.ui_capture = other;
                return;
            }
        };
        // SAFETY: waiting for the device has no preconditions beyond a live one.
        let waited = unsafe { self.vulkan.device().device_wait_idle() };
        let result = waited
            .map_err(|error| format!("could not wait for the GPU: {error}"))
            .and_then(|()| {
                let len = width as usize * height as usize * 4;
                let mut rgba = readback
                    .mapped_bytes()
                    .and_then(|bytes| bytes.get(..len))
                    .ok_or_else(|| "the capture readback is incomplete".to_string())?
                    .to_vec();
                swapchain_to_rgba8(&mut rgba, format)?;
                crate::engine3d::engine::commands::system::write_capture_png(
                    &path, width, height, &rgba,
                )
            });
        self.report_capture(&path, result);
    }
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
