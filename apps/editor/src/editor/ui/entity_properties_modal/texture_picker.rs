//! Grid of the built-in CC0 textures in the Shape tab.

use std::collections::HashMap;

use rai_engine_3d::engine3d::assets::library_cook;
use rai_engine_3d::engine3d::ipc::BoxShapeSnapshot;
use rai_engine_core::texture_library::{self, Material, REFERENCE_PREFIX};

use crate::editor::cli::Locale;
use crate::editor::ui::library_thumbnail;
use crate::editor::ui::texture_library_modal::{decode_preview, same_texture};
use crate::editor::user_textures::UserTexture;

use super::super::widgets;
use super::common::*;

/// Thumbnails decoded per frame, so opening the tab does not stall.
const LOADS_PER_FRAME: usize = 3;

/// `None` while pending; `Some(None)` when the preview cannot be decoded.
type Thumbnails = HashMap<&'static str, Option<egui::TextureHandle>>;
/// Same, for the user's textures, by path.
type Previews = HashMap<String, Option<egui::TextureHandle>>;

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
    user: &[UserTexture],
) -> bool {
    let available: Vec<&'static Material> = texture_library::materials()
        .iter()
        .filter(|material| material.sources().is_some())
        .collect();
    if available.is_empty() && user.is_empty() {
        return false;
    }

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
    let mut picked_user = None;
    let mut previews: Previews = ui.data(|data| data.get_temp(store)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        for texture in user {
            if !previews.contains_key(&texture.path) {
                if loads > 0 {
                    loads -= 1;
                    let preview = decode_preview(ui.ctx(), &texture.path);
                    previews.insert(texture.path.clone(), preview);
                } else {
                    ui.ctx().request_repaint();
                }
            }
            let preview = previews.get(&texture.path).and_then(Option::as_ref);
            let current = shape
                .texture_path
                .as_deref()
                .is_some_and(|used| same_texture(used, &texture.path));
            if widgets::texture_tile(ui, preview, current, &texture.name) {
                picked_user = Some(texture.path.clone());
            }
        }
        for material in available {
            let id = material.id.as_str();
            if !thumbnails.contains_key(id) {
                if loads > 0 {
                    loads -= 1;
                    thumbnails.insert(id, library_thumbnail::load(ui.ctx(), material));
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
    ui.data_mut(|data| {
        data.insert_temp(store, thumbnails);
        data.insert_temp(store, previews);
    });

    if picked_user.is_some() {
        shape.texture_path = picked_user;
        return true;
    }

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
