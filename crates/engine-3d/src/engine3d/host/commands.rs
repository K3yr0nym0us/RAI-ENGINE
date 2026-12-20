use crate::engine3d::ipc::{EngineCommand, EngineCommand3dOnly, EngineCommandCommon};

use super::app_state::App;

impl App {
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
            EngineCommand::Only3d(EngineCommand3dOnly::SetGraphicsTextureTier { .. })
        ) && let Some(state) = self.state.as_mut()
        {
            state.poll_tier_bakes();
        }
        if let EngineCommand::Common(EngineCommandCommon::SetTargetFps { fps }) = &cmd {
            self.target_fps = if *fps == 0 { 0 } else { (*fps).clamp(1, 1000) };
            self.next_frame_at = std::time::Instant::now();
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

        if let Some(state) = self.state.as_mut() {
            state.poll_and_advance_model_preloads(
                crate::engine3d::config_3d::static_model_cache::MODEL_GPU_PARTS_PER_FRAME,
            );
        }

        if let Some(playing) = preview_toggle
            && let Some(mut state) = self.state.take()
        {
            self.set_preview_playing(&mut state, playing);
            self.state = Some(state);
        }
        false
    }
}
