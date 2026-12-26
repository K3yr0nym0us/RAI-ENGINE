//! The sun is never deleted: "deleting" it hides it, without light, shadows or
//! gizmo, until it is restored.

use crate::engine3d::engine::{State, UndoAction};
use crate::engine3d::ipc::{EngineEvent, send_event};
use crate::engine3d::particles::SUN_EMITTER_ID;

impl State {
    /// Applies the visibility without recording undo (load and undo itself).
    pub(crate) fn set_sun_hidden(&mut self, hidden: bool) {
        self.sun_hidden = hidden;
        if hidden {
            self.particles.remove(SUN_EMITTER_ID);
            if let Some(id) = self.sun_entity
                && self.selected_entities.contains(&id) | (self.selected_entity == Some(id))
            {
                self.selected_entities.retain(|&e| e != id);
                self.selected_entity = self.selected_entities.last().copied();
                self.hovered_entity = None;
                if self.selected_entity.is_none() {
                    send_event(&EngineEvent::EntityDeselected);
                }
                send_event(&EngineEvent::MultiSelectChanged {
                    ids: self.selected_entities.clone(),
                });
            }
        }
        send_event(&EngineEvent::SunVisibility { hidden });
    }

    /// Changes the visibility and returns the step that reverts it, or `None`
    /// when nothing changed.
    pub(crate) fn change_sun_hidden(&mut self, hidden: bool) -> Option<UndoAction> {
        if self.sun_hidden == hidden {
            return None;
        }
        let previous = self.sun_hidden;
        self.set_sun_hidden(hidden);
        Some(UndoAction::SunHidden { hidden: previous })
    }
}
