use super::*;
use ash::vk;

use crate::engine3d::vulkan::error::{VulkanError, vk_error};

impl FrameRenderer {
    /// Reads back the last presented offscreen image (RGBA8) from the viewport.
    ///
    /// This is a rare debug/export operation: it waits for the device to be idle,
    /// copies the image to a host-visible buffer, then restores the image layout.
    pub fn capture_presented_rgba8(&self) -> Result<(u32, u32, Vec<u8>), VulkanError> {
        let presented = self.last_presented.ok_or_else(|| {
            VulkanError::new(
                "No hay un frame presentado para capturar (el viewport aún no se renderizó o los targets se recrearon)".to_string(),
            )
        })?;
        let extent = presented.extent;
        let width = extent.width;
        let height = extent.height;
        if width == 0 || height == 0 {
            return Err(VulkanError::new(
                "El viewport 3D no tiene un tamaño válido para capturar".to_string(),
            ));
        }

        let device = self.gpu.device();
        unsafe {
            device
                .device_wait_idle()
                .map_err(|error| vk_error("esperar la GPU antes de capturar el viewport", error))?;
        }

        let byte_len = (width as u64)
            .checked_mul(height as u64)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| {
                VulkanError::new("El tamaño de la captura del viewport desborda".to_string())
            })?;
        let readback = self.gpu.create_buffer(
            byte_len,
            vk::BufferUsageFlags::TRANSFER_DST,
            crate::engine3d::vulkan::gpu::MemoryLocation::GpuToCpu,
            "viewport-capture-readback",
        )?;

        let image = presented.image;
        // The presented offscreen images are kept in GENERAL layout (present binds them as GENERAL;
        // the sRGB swapchain encodes at present, so this source is linear UNORM with no prior encoding).
        self.gpu.one_shot(|device, command| {
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                command,
                image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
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
                    width,
                    height,
                    depth: 1,
                });
            unsafe {
                device.cmd_copy_image_to_buffer(
                    command,
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    readback.buffer,
                    &[region],
                );
            }

            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                command,
                image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::TRANSFER_READ,
                vk::AccessFlags::SHADER_READ,
            );
        })?;

        let mut bytes = readback
            .mapped_bytes()
            .map(|slice| slice.to_vec())
            .unwrap_or_default();
        let expected = (width as usize) * (height as usize) * 4;
        if bytes.len() < expected {
            return Err(VulkanError::new(
                "La lectura del viewport devolvió menos bytes de los esperados".to_string(),
            ));
        }
        bytes.truncate(expected);
        encode_linear_rgba8_to_srgb_in_place(&mut bytes);
        Ok((width, height, bytes))
    }
}

/// Encodes linear UNORM RGBA bytes to sRGB bytes for PNG output. Alpha is forced to 255.
pub(super) fn encode_linear_rgba8_to_srgb_in_place(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = linear_to_srgb_u8(px[0]);
        px[1] = linear_to_srgb_u8(px[1]);
        px[2] = linear_to_srgb_u8(px[2]);
        px[3] = 255;
    }
}

fn linear_to_srgb_u8(linear: u8) -> u8 {
    let c = (linear as f32) / 255.0;
    let srgb = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::{encode_linear_rgba8_to_srgb_in_place, linear_to_srgb_u8};

    #[test]
    fn linear_to_srgb_u8_preserves_endpoints() {
        assert_eq!(linear_to_srgb_u8(0), 0);
        assert_eq!(linear_to_srgb_u8(255), 255);
    }

    #[test]
    fn linear_to_srgb_u8_maps_mid_linear_brighter() {
        // Linear 50% intensity maps to ~73.5% in sRGB.
        let encoded = linear_to_srgb_u8(128);
        assert!((186..=188).contains(&encoded), "encoded={encoded}");
    }

    #[test]
    fn encode_linear_rgba8_to_srgb_in_place_encodes_rgb_and_forces_alpha() {
        let mut px = vec![0u8, 128, 255, 12, 64, 64, 64, 0];
        encode_linear_rgba8_to_srgb_in_place(&mut px);
        assert_eq!(px[0], 0);
        assert!((186..=188).contains(&px[1]));
        assert_eq!(px[2], 255);
        assert_eq!(px[3], 255);
        assert_eq!(px[7], 255);
        // also changed second pixel's rgb
        assert!(px[4] > 64);
    }
}
