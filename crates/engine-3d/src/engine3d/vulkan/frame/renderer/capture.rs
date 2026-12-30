use super::*;
use ash::vk;

use crate::engine3d::vulkan::error::{VulkanError, vk_error};

impl FrameRenderer {
    /// Reads back the last presented offscreen image (RGBA8) from the viewport.
    ///
    /// This is a rare debug/export operation: it waits for the device to be idle,
    /// copies the image to a host-visible buffer, then restores the image layout.
    pub fn capture_presented_rgba8(&self) -> Result<(u32, u32, Vec<u8>), VulkanError> {
        let (image, width, height) = self.presented_extent()?;
        let byte_len = presented_byte_len(width, height)?;

        self.gpu
            .wait_idle()
            .map_err(|error| vk_error("esperar la GPU antes de capturar el viewport", error))?;

        let readback = self.gpu.create_buffer(
            byte_len,
            vk::BufferUsageFlags::TRANSFER_DST,
            crate::engine3d::vulkan::gpu::MemoryLocation::GpuToCpu,
            "viewport-capture-readback",
        )?;

        self.gpu.one_shot(|device, command| {
            record_presented_copy(device, command, image, width, height, readback.buffer);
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

    /// Records the presented image copy into `readback` on an already-open
    /// command buffer, without waiting for the GPU. The caller must submit it
    /// and wait for its fence before reading the buffer.
    pub fn record_presented_readback(
        &self,
        command: vk::CommandBuffer,
        readback: &GpuBuffer,
    ) -> Result<(u32, u32), VulkanError> {
        let (image, width, height) = self.presented_extent()?;
        let byte_len = presented_byte_len(width, height)?;
        if readback.size < byte_len {
            return Err(VulkanError::new(
                "El buffer de lectura no cabe la captura del viewport".to_string(),
            ));
        }
        record_presented_copy(
            self.gpu.device(),
            command,
            image,
            width,
            height,
            readback.buffer,
        );
        Ok((width, height))
    }

    fn presented_extent(&self) -> Result<(vk::Image, u32, u32), VulkanError> {
        let presented = self.last_presented.ok_or_else(|| {
            VulkanError::new(
                "No hay un frame presentado para capturar (el viewport aún no se renderizó o los targets se recrearon)".to_string(),
            )
        })?;
        let extent = presented.extent;
        if extent.width == 0 || extent.height == 0 {
            return Err(VulkanError::new(
                "El viewport 3D no tiene un tamaño válido para capturar".to_string(),
            ));
        }
        Ok((presented.image, extent.width, extent.height))
    }
}

fn presented_byte_len(width: u32, height: u32) -> Result<u64, VulkanError> {
    (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| {
            VulkanError::new("El tamaño de la captura del viewport desborda".to_string())
        })
}

fn record_presented_copy(
    device: &ash::Device,
    command: vk::CommandBuffer,
    image: vk::Image,
    width: u32,
    height: u32,
    readback: vk::Buffer,
) {
    // The presented offscreen images are kept in GENERAL layout (present binds them as GENERAL;
    // the sRGB swapchain encodes at present, so this source is linear UNORM with no prior encoding).
    crate::engine3d::vulkan::gpu::cmd_image_barrier(
        device,
        command,
        image,
        vk::ImageAspectFlags::COLOR,
        1,
        1,
        vk::ImageLayout::GENERAL,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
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
    // SAFETY: the command buffer is recording outside a render pass and
    // `readback` is large enough for the copied extent (checked by callers).
    unsafe {
        device.cmd_copy_image_to_buffer(
            command,
            image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback,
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
}

/// Encodes linear UNORM RGBA bytes to sRGB bytes for PNG output. Alpha is forced to 255.
pub(crate) fn encode_linear_rgba8_to_srgb_in_place(rgba: &mut [u8]) {
    encode_linear_rgba8_to_srgb_keep_alpha(rgba);
    for px in rgba.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
}

/// Encodes linear UNORM RGB bytes to sRGB, keeping alpha (thumbnails and item
/// icons use it for their transparent background).
pub(crate) fn encode_linear_rgba8_to_srgb_keep_alpha(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = linear_to_srgb_u8(px[0]);
        px[1] = linear_to_srgb_u8(px[1]);
        px[2] = linear_to_srgb_u8(px[2]);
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
    use super::{
        encode_linear_rgba8_to_srgb_in_place, encode_linear_rgba8_to_srgb_keep_alpha,
        linear_to_srgb_u8,
    };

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

    #[test]
    fn encode_linear_rgba8_to_srgb_keep_alpha_leaves_alpha_untouched() {
        let mut px = vec![0u8, 128, 255, 12, 64, 64, 64, 0];
        encode_linear_rgba8_to_srgb_keep_alpha(&mut px);
        assert_eq!(px[0], 0);
        assert!((186..=188).contains(&px[1]));
        assert_eq!(px[2], 255);
        assert_eq!(px[3], 12);
        assert_eq!(px[7], 0);
        assert!(px[4] > 64);
    }
}
