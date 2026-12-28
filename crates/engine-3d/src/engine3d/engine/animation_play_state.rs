//! Estado de reproducción de animaciones (clips 3D y sprites) para el editor.

use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::State;
use crate::engine3d::ipc::{EngineEvent, send_event};

/// ¿Hay una preview corriendo? (clip activo sin pausar ni terminar). Es la
/// condición para suprimir el aura de selección de esa entidad en edición.
pub(crate) fn preview_running(playing: bool, finished: bool) -> bool {
    playing && !finished
}

impl State {
    pub fn entity_animation_play_state(
        &self,
        entity_id: EntityId,
    ) -> (bool, Option<String>, Option<bool>) {
        if !self.active_model_clips.is_empty()
            && let Some(active) = self.active_model_clips.get(&entity_id)
            && preview_running(active.playing, active.finished)
        {
            return (true, Some(active.clip_id.clone()), Some(active.loop_));
        }

        if !self.active_animations.is_empty()
            && let Some(active) = self.active_animations.get(&entity_id)
            && !active.finished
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
    fn preview_running_only_while_playing_and_unfinished() {
        assert!(preview_running(true, false));
        assert!(!preview_running(false, false));
        assert!(!preview_running(true, true));
        assert!(!preview_running(false, true));
    }
}
