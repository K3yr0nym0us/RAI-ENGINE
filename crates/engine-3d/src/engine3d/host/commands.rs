use crate::engine3d::ipc::{
    EngineCommand, EngineCommand3dOnly, EngineCommandCommon, RenderingCommand,
};

use super::app_state::App;
use crate::engine3d::engine::scene_stream::plan::runs_while_streaming;

impl App {
    /// Alive entity ids of the active scene, excluding internal `__` ghosts.
    pub fn entity_ids(&self) -> Vec<u32> {
        let Some(state) = self.state.as_ref() else {
            return Vec::new();
        };
        state
            .world
            .entities()
            .iter()
            .copied()
            .filter(|&id| {
                state
                    .world
                    .get::<crate::engine3d::ecs::NameComponent>(id)
                    .is_none_or(|name| !name.name.starts_with("__"))
            })
            .collect()
    }

    /// Procesa un comando IPC. Devuelve `true` si el motor debe apagarse.
    pub fn handle_command(&mut self, cmd: EngineCommand) -> bool {
        // El IPC thread envió un comando vía EventLoopProxy — procesar de inmediato.
        if matches!(cmd, EngineCommand::Common(EngineCommandCommon::Shutdown)) {
            return true;
        }
        // Carrera de un frame: el `Started`/`Finished` de un bake pendiente debe
        // drenarse ANTES de decidir si el cambio de tier se aplica o se encola.
        if matches!(
            &cmd,
            EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                RenderingCommand::SetGraphicsTextureTier { .. }
            ))
        ) && let Some(state) = self.state.as_mut()
        {
            state.poll_tier_bakes();
        }
        if let EngineCommand::Common(EngineCommandCommon::SetTargetFps { fps }) = &cmd {
            self.target_fps = if *fps == 0 { 0 } else { (*fps).clamp(1, 1000) };
            self.next_frame_at = std::time::Instant::now();
        }
        if let Some(state) = self.state.as_mut() {
            if matches!(
                &cmd,
                EngineCommand::Common(EngineCommandCommon::SetScene { .. })
            ) {
                state.drop_scene_commands();
            }
            let hold_play = state.embedded || state.scene_stream.needs_full_world;
            if state.scene_stream_active() && !runs_while_streaming(&cmd, hold_play) {
                state.defer_scene_command(cmd);
                return false;
            }
        }
        let mut preview_toggle = None;
        match cmd {
            EngineCommand::Common(EngineCommandCommon::SetPreviewPlaying { playing }) => {
                preview_toggle = Some(playing);
            }
            EngineCommand::Common(EngineCommandCommon::SetPlayerUiEditMode {
                active,
                scope,
                screen_id,
            }) => {
                if let Some(state) = self.state.as_mut() {
                    state.handle_command(EngineCommand::Common(
                        EngineCommandCommon::SetPlayerUiEditMode {
                            active,
                            scope,
                            screen_id,
                        },
                    ));
                }
            }
            other => {
                if let Some(state) = self.state.as_mut() {
                    state.handle_command(other);
                }
            }
        }

        // Only collects finished loads: uploading here would spend a frame
        // budget per command of a batch. The frame update uploads.
        if let Some(state) = self.state.as_mut() {
            state.poll_and_advance_model_preloads(0);
        }

        if let Some(playing) = preview_toggle
            && let Some(mut state) = self.state.take()
        {
            self.set_preview_playing(&mut state, playing);
            self.state = Some(state);
        }
        false
    }

    /// Runs what waited for the scene to finish streaming.
    pub(super) fn run_scene_commands(&mut self) {
        while let Some(cmd) = self.state.as_mut().and_then(|s| s.take_scene_command()) {
            self.handle_command(cmd);
        }
        let enter_play = self.state.as_mut().is_some_and(|state| {
            let ready = state.scene_stream.play_pending && state.built_game_can_play();
            if ready {
                state.scene_stream.play_pending = false;
            }
            ready
        });
        if enter_play {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetPreviewPlaying { playing: true },
            ));
        }
    }
}
