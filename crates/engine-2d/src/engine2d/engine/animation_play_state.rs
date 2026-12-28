//! Estado de reproducción de animaciones para el editor.

use crate::engine2d::ecs::EntityId;
use crate::engine2d::engine::State;
use crate::engine2d::ipc::{EngineEvent, send_event};

/// ¿Hay una preview corriendo? (animación activa sin terminar; en 2D la
/// presencia en el mapa ya implica en reproducción). Es la condición para
/// suprimir el aura de selección de esa entidad en edición.
pub(crate) fn preview_running(finished: bool) -> bool {
    !finished
}

impl State {
    pub fn entity_animation_play_state(
        &self,
        entity_id: EntityId,
    ) -> (bool, Option<String>, Option<bool>) {
        if let Some(active) = self.active_animations.get(&entity_id)
            && preview_running(active.finished)
        {
            let loop_ = self
                .animations
                .get(&entity_id)
                .and_then(|m| m.get(&active.animation_id))
                .map(|a| a.loop_);
            return (true, Some(active.animation_id.clone()), loop_);
        }

        (false, None, None)
    }

    pub fn emit_entity_animation_play_state(&self, entity_id: EntityId) {
        let (playing, animation_id, loop_) = self.entity_animation_play_state(entity_id);
        send_event(&EngineEvent::EntityAnimationPlayState {
            entity_id,
            playing,
            animation_id,
            loop_,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::preview_running;

    #[test]
    fn preview_running_only_until_finished() {
        assert!(preview_running(false));
        assert!(!preview_running(true));
    }
}
