//! Right click in the viewport: selects the target and opens the context menu.

use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{ContextMenuTarget, EngineEvent, send_event};

impl State {
    /// Why `id` cannot be deleted from the viewport, or `None` when it can.
    pub(crate) fn delete_protection(&self, id: EntityId) -> Option<&'static str> {
        if self.play_character_entity == Some(id) {
            Some("player")
        } else if self.editor_camera_entity == Some(id) {
            Some("camera")
        } else {
            None
        }
    }

    /// Opens the menu over the entity under the pixel, or a paste-only menu over
    /// empty space. Returns `false` when there is no menu to show.
    ///
    /// A selected entity keeps the selection; any other one replaces it.
    pub(crate) fn open_viewport_context_menu(&mut self, x: f32, y: f32) -> bool {
        let targets = match self.entity_at_pixel(x, y) {
            Some(hit) => {
                // Bone pick modes consume the click themselves.
                if self.socket_bone_pick_entity.is_some() || self.bone_physics_pick_entity.is_some()
                {
                    self.pick_entity(x, y);
                    return true;
                }
                if !self.selected_entities.contains(&hit) {
                    let replaced_several = self.selected_entities.len() > 1;
                    let ctrl_held = std::mem::replace(&mut self.ctrl_held, false);
                    self.pick_entity(x, y);
                    self.ctrl_held = ctrl_held;
                    if replaced_several {
                        send_event(&EngineEvent::MultiSelectChanged {
                            ids: self.selected_entities.clone(),
                        });
                    }
                }
                let targets = self.selected_entities.clone();
                // The editor opens the menu in the middle of the viewport: keep
                // the targets behind it, also when they were already selected.
                // The sun is a far icon and never recentres the view.
                if self.sun_entity != Some(hit) {
                    self.sync_editor_camera_focus();
                }
                if let [only] = targets[..] {
                    // "Properties" needs the editor to know this selection.
                    self.send_entity_selected_event(only);
                }
                targets
            }
            None if self.has_entity_clipboard() && self.emitter_at_pixel(x, y).is_none() => {
                Vec::new()
            }
            None => return false,
        };
        let targets = targets
            .into_iter()
            .map(|id| ContextMenuTarget {
                id,
                name: self.world.name(id).unwrap_or("Entity").to_string(),
                protection: self.delete_protection(id).map(str::to_string),
                can_copy: self.can_copy(id),
                can_fuse: self.fuse_blocker(id).is_none(),
            })
            .collect();
        send_event(&EngineEvent::ViewportContextMenu {
            x,
            y,
            targets,
            can_paste: self.has_entity_clipboard(),
        });
        true
    }
}
