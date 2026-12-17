//! Wrapper del motor 3D: atlas HUD en Vulkan + instancia GPU local (`crate::engine3d::mesh::InstanceData`).

use ash::vk;
use glam::Mat4;

pub use rai_engine_core::player_ui::screen_hud_atlas::ScreenHudPackedImage;

use crate::engine3d::vulkan::{GpuImage, SharedGpu, VulkanError};

/// Calcula la posición shelf-packed de un subrect `w×h` y el cursor siguiente
/// sin mutar el atlas. Devuelve `None` si no cabe o si las dimensiones
/// desbordan `u32` (p. ej. un glifo enorme).
fn shelf_place(
    width: u32,
    height: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    w: u32,
    h: u32,
) -> Option<(u32, u32, u32, u32, u32)> {
    if w == 0 || h == 0 || w > width || h > height {
        return None;
    }
    let mut x = cursor_x;
    let mut y = cursor_y;
    let mut row = row_h;
    if x.checked_add(w)? > width {
        y = y.checked_add(row)?;
        x = 0;
        row = 0;
    }
    let x_end = x.checked_add(w)?;
    let y_end = y.checked_add(h)?;
    if x_end > width || y_end > height {
        return None;
    }
    Some((x, y, x_end, y, row.max(h)))
}

/// Bytes RGBA mínimos para un subrect `w×h`, con aritmética comprobada.
fn rgba_region_len(w: u32, h: u32) -> Option<usize> {
    (w as usize)
        .checked_mul(h as usize)
        .and_then(|texels| texels.checked_mul(4))
}

/// Atlas 2D para overlays de pantalla (shelf packing) sobre Ash.
///
/// Sustituye al `ScreenHudAtlas` de wgpu del motor 2D: misma API de empaquetado,
/// pero sube cada subrect con un command buffer de un solo uso.
pub struct HudAtlas {
    image: GpuImage,
    width: u32,
    height: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
}

impl HudAtlas {
    pub const SIZE: u32 = 4096;

    pub fn new(gpu: &SharedGpu) -> Result<Self, VulkanError> {
        let image = gpu.create_image(
            vk::Extent2D {
                width: Self::SIZE,
                height: Self::SIZE,
            },
            vk::Format::R8G8B8A8_SRGB,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            vk::ImageAspectFlags::COLOR,
            "hud-atlas",
        )?;
        let mut atlas = Self {
            image,
            width: Self::SIZE,
            height: Self::SIZE,
            cursor_x: 0,
            cursor_y: 0,
            row_h: 0,
        };
        atlas.reset(gpu);
        Ok(atlas)
    }

    pub fn image(&self) -> &GpuImage {
        &self.image
    }

    pub fn reset(&mut self, gpu: &SharedGpu) {
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.row_h = 0;
        let _ = self.pack_rgba(gpu, &[255, 255, 255, 255], 1, 1);
    }

    /// Empaca RGBA en el atlas (tamaño nativo, sin escalar a capa cuadrada).
    pub fn pack_rgba(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> ScreenHudPackedImage {
        self.try_pack_rgba(gpu, rgba, w, h)
            .unwrap_or(ScreenHudPackedImage {
                uv_rect: [0.0, 0.0, 1.0 / Self::SIZE as f32, 1.0 / Self::SIZE as f32],
                pixel_width: w as f32,
                pixel_height: h as f32,
            })
    }

    /// Igual que `pack_rgba`, pero devuelve `None` si el atlas no tiene espacio.
    pub fn try_pack_rgba(
        &mut self,
        gpu: &SharedGpu,
        rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Option<ScreenHudPackedImage> {
        let uv = self.try_pack_raw(gpu, rgba, w, h)?;
        Some(ScreenHudPackedImage {
            uv_rect: uv,
            pixel_width: w as f32,
            pixel_height: h as f32,
        })
    }

    fn try_pack_raw(&mut self, gpu: &SharedGpu, rgba: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
        let Some((x, y, next_cursor_x, next_cursor_y, next_row_h)) = shelf_place(
            self.width,
            self.height,
            self.cursor_x,
            self.cursor_y,
            self.row_h,
            w,
            h,
        ) else {
            log::error!(
                "[hud_atlas] atlas lleno o dimensiones inválidas: no se puede empacar {w}x{h} (solo HUD pantalla)"
            );
            return None;
        };
        let Some(needed) = rgba_region_len(w, h) else {
            log::error!("[hud_atlas] dimensiones desbordadas al empacar {w}x{h}");
            return None;
        };
        if rgba.len() < needed {
            log::error!(
                "[hud_atlas] datos RGBA insuficientes para {w}x{h}: {} < {needed} bytes",
                rgba.len()
            );
            return None;
        }

        // El atlas es una imagen persistente que el frame anterior puede seguir
        // muestreando; la subida one-shot la muta en el sitio, así que hay que
        // esperar a que la GPU termine antes de copiar el subrect.
        if let Err(error) = unsafe { gpu.device().device_wait_idle() } {
            log::error!("[hud_atlas] no se pudo esperar a la GPU antes de subir {w}x{h}: {error}");
            return None;
        }
        if let Err(error) = gpu.upload_rgba_region(&self.image, x, y, w, h, rgba) {
            log::error!("[hud_atlas] fallo al subir {w}x{h}: {error}");
            // No se avanza el cursor si la región no llegó al atlas.
            return None;
        }

        let uv = [
            x as f32 / self.width as f32,
            y as f32 / self.height as f32,
            (x + w) as f32 / self.width as f32,
            (y + h) as f32 / self.height as f32,
        ];
        self.cursor_x = next_cursor_x;
        self.cursor_y = next_cursor_y;
        self.row_h = next_row_h;
        Some(uv)
    }
}

/// Instancia para `screen_hud_pipeline`. `tex_layer_pad` = UV rect.
pub fn build_screen_hud_instance(
    packed: ScreenHudPackedImage,
    model: Mat4,
    alpha: f32,
) -> crate::engine3d::mesh::InstanceData {
    let mut inst = crate::engine3d::mesh::InstanceData::new(model, 0.0, 0);
    inst.tex_layer_pad = packed.uv_rect;
    inst.flag_pad[1] = alpha;
    inst
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_place_wraps_rows_and_rejects_overflowing_sizes() {
        // Cabe en la fila actual.
        assert_eq!(
            shelf_place(4096, 4096, 0, 0, 0, 16, 16),
            Some((0, 0, 16, 0, 16))
        );
        // No cabe a la derecha: salta a la fila siguiente con `row_h`.
        assert_eq!(
            shelf_place(4096, 4096, 4090, 8, 32, 16, 16),
            Some((0, 40, 16, 40, 16))
        );
        // Un glifo más grande que el atlas no cabe ni con el cursor a cero.
        assert_eq!(shelf_place(4096, 4096, 10, 10, 10, 5000, 4), None);
        assert_eq!(shelf_place(4096, 4096, 10, 10, 10, 4, 5000), None);
        // Dimensiones cero no son un subrect válido.
        assert_eq!(shelf_place(4096, 4096, 0, 0, 0, 0, 4), None);
        // Desbordamiento de `u32` en cursor + w / cursor + h / row_h.
        assert_eq!(shelf_place(4096, 4096, u32::MAX, 0, 0, 16, 16), None);
        assert_eq!(shelf_place(4096, 4096, 0, u32::MAX, 0, 16, 16), None);
        assert_eq!(shelf_place(4096, 4096, 4090, 0, u32::MAX, 16, 16), None);
    }

    #[test]
    fn rgba_region_len_checks_multiplication_overflow() {
        assert_eq!(rgba_region_len(16, 16), Some(1024));
        assert_eq!(rgba_region_len(u32::MAX, u32::MAX), None);
    }
}
