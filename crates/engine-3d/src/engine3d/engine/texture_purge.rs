//! Finds, and clears, everything drawing with a texture of the user's library:
//! the open scene, the other ones and the screens of the interface.

use rai_engine_core::texture_refs::{refers_to, scrub_typed, users};
use serde_json::Value;

use super::State;
use super::load_proyect;
use crate::engine3d::ipc::{EngineEvent, send_event};

fn found_in(item: &impl serde::Serialize, folder: &str) -> Vec<String> {
    serde_json::to_value(item).map_or_else(|_| Vec::new(), |value: Value| users(&value, folder))
}

impl State {
    pub fn purge_user_texture(&mut self, folder: &str, apply: bool) {
        // The level being played must come back as it was.
        if apply && self.preview_playing {
            send_event(&EngineEvent::Error {
                message: "Stop play before deleting a texture".to_string(),
            });
            return;
        }
        let active_id = self.editor_scenes.active_scene_id;
        let name = self
            .editor_scenes
            .records
            .get(&active_id)
            .map(|record| record.name.clone())
            .unwrap_or_default();
        let snapshot = self.build_save_scene_snapshot();
        let mut active =
            load_proyect::saved_scene_from_snapshot_payload(&snapshot, active_id, &name);
        let mut found = found_in(&active, folder);
        let in_active = !found.is_empty() || !found_in(&snapshot.world_gen_3d, folder).is_empty();
        for (id, record) in &self.editor_scenes.records {
            if *id != active_id {
                let scene = record.committed.as_ref().unwrap_or(&record.baseline);
                found.extend(found_in(scene, folder));
            }
        }
        let on_screen =
            |path: &Option<String>| path.as_deref().is_some_and(|path| refers_to(path, folder));
        for button in self.player_ui_buttons.values_mut().flatten() {
            if on_screen(&button.texture_path) {
                found.push(button.label.clone());
                if apply {
                    button.texture_path = None;
                }
            }
        }
        for object in self.player_ui_objects.values_mut().flatten() {
            if on_screen(&object.texture_path) {
                found.push("HUD".to_string());
                if apply {
                    object.texture_path = None;
                }
            }
        }
        for images in self.player_ui_images.values_mut() {
            if images
                .iter()
                .any(|image| refers_to(&image.image_path, folder))
            {
                found.push("HUD".to_string());
            }
            if apply {
                images.retain(|image| !refers_to(&image.image_path, folder));
            }
        }
        found.retain(|name| !name.is_empty());
        found.sort();
        found.dedup();

        if apply {
            for record in self.editor_scenes.records.values_mut() {
                scrub_typed(&mut record.baseline, folder);
                if let Some(scene) = &mut record.committed {
                    scrub_typed(scene, folder);
                }
            }
            if let Some(project) = &mut self.editor_scenes.cached_project {
                project
                    .backgrounds
                    .retain(|background| !refers_to(&background.path, folder));
                scrub_typed(&mut project.player_ui_buttons, folder);
                scrub_typed(&mut project.player_ui_objects, folder);
            }
            if in_active {
                scrub_typed(&mut active, folder);
                if let Some(record) = self.editor_scenes.records.get_mut(&active_id) {
                    record.committed = Some(active.clone());
                }
                self.show_editor_scene(active_id, active.clone(), Some(folder));
            }
            // Undoing must not bring a reference back.
            self.clear_editor_undo_redo();
            self.rebuild_player_ui_overlay();
        }
        send_event(&EngineEvent::UserTextureUsers {
            folder: folder.to_string(),
            users: found,
            applied: apply,
        });
    }
}
