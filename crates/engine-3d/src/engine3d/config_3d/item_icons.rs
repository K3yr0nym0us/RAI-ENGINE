//! Pictures of inventory items taken from a model: the model thumbnail
//! renderer draws it once, it is kept as a PNG in the temporary folder and the
//! item uses that file as its icon.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use rai_engine_core::player_ui::script_hud::InventoryView;

use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;
use crate::engine3d::engine::model_thumbnail::THUMBNAIL_MAX_SIZE;

#[derive(Default)]
pub struct ItemIcons {
    /// Model path -> items waiting for its picture.
    waiting: HashMap<String, HashSet<String>>,
    /// Model path -> PNG written by this run.
    drawn: HashMap<String, String>,
}

fn icon_file(model_path: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    model_path.hash(&mut hasher);
    std::env::temp_dir()
        .join("rai-engine-item-icons")
        .join(format!(
            "{}-{:016x}.png",
            std::process::id(),
            hasher.finish()
        ))
}

fn write_png(path: &PathBuf, size: [u32; 2], rgba: Vec<u8>) -> Result<(), String> {
    let image = image::RgbaImage::from_raw(size[0], size[1], rgba)
        .ok_or_else(|| "imagen incompleta".to_string())?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    image.save(path).map_err(|error| error.to_string())
}

impl State {
    pub(crate) fn show_script_inventory(&mut self, view: &InventoryView) {
        if self.preview_playing
            && self.ui_with_active(|state| {
                state
                    .script_hud
                    .show_inventory(&mut state.player_ui_buttons, view)
            })
        {
            self.rebuild_player_ui_overlay();
        }
    }

    fn apply_item_icon(&mut self, item_id: &str, image: &str) {
        let view = self.script_engine.set_item_icon(item_id, image);
        self.show_script_inventory(&view);
    }

    /// `engine.set_item_icon(item_id, entity)`.
    pub(crate) fn script_set_item_icon(&mut self, item_id: String, entity: EntityId) {
        if !self.preview_playing {
            return;
        }
        let Some(model) = self.entity_asset_path_for_bounds(entity) else {
            log::warn!("[script] set_item_icon: la entidad {entity} no usa ningún modelo");
            return;
        };
        if let Some(image) = self.item_icons.drawn.get(&model).cloned() {
            self.apply_item_icon(&item_id, &image);
            return;
        }
        if !self.item_icons.waiting.contains_key(&model) {
            self.queue_item_icon_thumbnail(model.clone(), THUMBNAIL_MAX_SIZE);
        }
        self.item_icons
            .waiting
            .entry(model)
            .or_default()
            .insert(item_id);
    }

    /// The renderer finished (or failed) the picture of `model`.
    pub(crate) fn finish_item_icon(&mut self, model: &str, size: [u32; 2], rgba: Vec<u8>) {
        let Some(items) = self.item_icons.waiting.remove(model) else {
            return;
        };
        let path = icon_file(model);
        if let Err(error) = write_png(&path, size, rgba) {
            log::warn!("[script] no se pudo crear el icono de {model}: {error}");
            return;
        }
        let image = path.to_string_lossy().into_owned();
        self.item_icons
            .drawn
            .insert(model.to_string(), image.clone());
        // A picture that arrives after Stop is kept for the next game.
        if self.preview_playing {
            for item_id in items {
                self.apply_item_icon(&item_id, &image);
            }
        }
    }
}
