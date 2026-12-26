//! Right click in the viewport: decides whether the context menu opens.

use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{ContextMenuTarget, EngineEvent, send_event};

impl State {
    /// Opens the menu over the marked entities, or a paste-only menu over empty
    /// space and ground. Returns `false` to keep the regular right click.
    pub(crate) fn open_viewport_context_menu(&mut self, x: f32, y: f32) -> bool {
        let hit = self.entity_at_pixel(x, y);
        let marked = hit.is_some_and(|id| {
            self.selected_entities.contains(&id)
                && (self.selected_entities.len() >= 2 || self.marked_with_ctrl)
        });
        let targets: Vec<EntityId> = if marked {
            self.selected_entities.clone()
        } else {
            let empty = hit.is_none_or(|id| {
                self.ground_entity_id() == Some(id)
                    || matches!(self.world.name(id), Some("TerrainChunk"))
            });
            if !empty || !self.has_entity_clipboard() {
                return false;
            }
            Vec::new()
        };
        let targets = targets
            .into_iter()
            .map(|id| ContextMenuTarget {
                id,
                name: self.world.name(id).unwrap_or("Entity").to_string(),
                is_player: self.play_character_entity == Some(id),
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
