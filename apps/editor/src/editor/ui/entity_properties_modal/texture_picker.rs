//! Grid of the built-in CC0 textures in the Shape tab.

use std::collections::HashMap;

use rai_engine_3d::engine3d::assets::library_cook;
use rai_engine_3d::engine3d::ipc::BoxShapeSnapshot;
use rai_engine_core::texture_library::{self, Material, REFERENCE_PREFIX};

use crate::editor::cli::Locale;

use super::super::widgets;
use super::common::*;

const THUMBNAIL_PIXELS: u32 = 96;
/// Thumbnails decoded per frame, so opening the tab does not stall.
const LOADS_PER_FRAME: usize = 3;

/// `None` while pending; `Some(None)` when the preview cannot be decoded.
type Thumbnails = HashMap<&'static str, Option<egui::TextureHandle>>;

/// Name of the library material `path` points to (reference or project copy).
pub(super) fn selected_material(path: Option<&str>) -> Option<&'static Material> {
    let path = path?;
    texture_library::material_for_reference(path)
        .or_else(|| texture_library::material_for_project_path(path))
}

/// Returns `true` when a material was picked and written into `shape`.
pub(super) fn texture_picker(
    ui: &mut egui::Ui,
    locale: Locale,
    shape: &mut BoxShapeSnapshot,
) -> bool {
    let available: Vec<&'static Material> = texture_library::materials()
        .iter()
        .filter(|material| material.sources().is_some())
        .collect();
    if available.len() < texture_library::materials().len() {
        let status = if available.is_empty() {
            "Library textures are not downloaded yet"
        } else {
            "Some library textures are not downloaded yet"
        };
        ui.label(body(&t(locale, status), 11.0));
        ui.label(muted(
            &t(
                locale,
                "Close the editor and use \"Download textures\" in the launcher to get them.",
            ),
            11.0,
        ));
    }
    if available.is_empty() {
        return false;
    }

    // Picks up materials downloaded since the editor started.
    let store = egui::Id::new("shape_texture_library");
    if ui.data(|data| data.get_temp::<Thumbnails>(store)).is_none() {
        library_cook::prepare_all();
    }
    if let Some((done, total)) = library_cook::progress() {
        let status = t(locale, "Preparing textures");
        ui.label(muted(&format!("{status} {done}/{total}"), 11.0));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    let mut thumbnails: Thumbnails = ui.data(|data| data.get_temp(store)).unwrap_or_default();
    let mut loads = LOADS_PER_FRAME;
    let selected = selected_material(shape.texture_path.as_deref()).map(|m| m.id.as_str());
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for material in available {
            let id = material.id.as_str();
            if !thumbnails.contains_key(id) {
                if loads > 0 {
                    loads -= 1;
                    thumbnails.insert(id, load_thumbnail(ui.ctx(), material));
                } else {
                    ui.ctx().request_repaint();
                }
            }
            let texture = thumbnails.get(id).and_then(Option::as_ref);
            if widgets::texture_tile(
                ui,
                texture,
                selected == Some(id),
                &t(locale, &material.name),
            ) {
                picked = Some(material);
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(store, thumbnails));

    let Some(material) = picked else {
        return false;
    };
    shape.texture_path = Some(format!("{REFERENCE_PREFIX}{}", material.id));
    shape.texture_repeat = texture_library::default_repeat(
        &shape.shape,
        [shape.width, shape.height, shape.depth],
        material.tile_meters,
    );
    true
}

fn load_thumbnail(ctx: &egui::Context, material: &Material) -> Option<egui::TextureHandle> {
    let path = material.thumbnail_path()?;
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
