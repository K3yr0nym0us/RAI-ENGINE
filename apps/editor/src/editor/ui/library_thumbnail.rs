//! Small previews of the built-in texture library.

use rai_engine_core::texture_library::Material;

const THUMBNAIL_PIXELS: u32 = 96;

/// `None` when the preview cannot be found or decoded.
pub(crate) fn load(ctx: &egui::Context, material: &Material) -> Option<egui::TextureHandle> {
    let path = material
        .thumbnail_path()
        .or_else(|| material.color_path())?;
    let image = rai_engine_core::assets::image_decode::decode_image_file(&path)?
        .thumbnail(THUMBNAIL_PIXELS, THUMBNAIL_PIXELS)
        .to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ctx.load_texture(
        format!("texture_library_{}", material.id),
        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}
