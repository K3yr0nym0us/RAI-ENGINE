use crate::engine3d::ipc::{EngineEvent, send_event};

use super::State;

impl State {
    pub fn handle_load_scene_visual_script(
        &mut self,
        scene_id: u32,
        source: &str,
    ) -> Result<(), String> {
        self.script_engine.load_scene_script(scene_id, source)
    }

    /// Evalúa un snippet Rhai de la consola del editor con la API global
    /// `engine.*` (sin entidad) y aplica al momento los comandos encolados,
    /// igual que el tick de scripts de escena. El resultado o el error
    /// vuelve como evento para pintarse en la consola del editor.
    pub fn handle_rhai_snippet(&mut self, source: &str) {
        // Readback fresco para `engine.life(key)` en esta misma línea.
        self.sync_life_bar_readback();
        let (value, error) = match self.script_engine.eval_console_snippet(source) {
            Ok((value, cmds)) => {
                if !cmds.is_empty() {
                    self.apply_script_commands(cmds);
                }
                (value, None)
            }
            Err(error) => (None, Some(error)),
        };
        send_event(&EngineEvent::RhaiSnippetResult {
            source: source.to_string(),
            value,
            error,
        });
    }

    pub fn run_scene_script_on_play_start(&mut self) {
        let cmds = self.script_engine.on_scene_play_start();
        if !cmds.is_empty() {
            self.apply_script_commands(cmds);
        }
    }

    pub fn update_scene_scripts(&mut self) {
        if !self.preview_playing {
            return;
        }
        let cmds = self.script_engine.tick_scene_script(self.delta_time);
        if !cmds.is_empty() {
            self.apply_script_commands(cmds);
        }
    }
}
