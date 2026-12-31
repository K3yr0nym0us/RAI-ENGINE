/// Genera los m√©todos de scripting de escena en el `State` del motor.
///
/// Ambos motores (2D y 3D) comparten la misma l√≥gica: cargar script visual,
/// evaluar snippets Rhai de consola y ejecutar el script de escena en
/// play/tick. Solo cambia la ruta IPC del motor.
#[macro_export]
macro_rules! impl_scene_scripts {
    ($state:ty, $ipc:path $(,)?) => {
        impl $state {
            pub fn handle_load_scene_visual_script(
                &mut self,
                scene_id: u32,
                source: &str,
            ) -> Result<(), String> {
                self.script_engine.load_scene_script(scene_id, source)
            }

            /// Eval√∫a un snippet Rhai de la consola del editor con la API global
            /// `engine.*` (sin entidad) y aplica al momento los comandos encolados,
            /// igual que el tick de scripts de escena. El resultado o el error
            /// vuelve como evento para pintarse en la consola del editor.
            pub fn handle_rhai_snippet(&mut self, source: &str) {
                use $ipc::{EngineEvent, send_event};

                // Readback fresco para `engine.life(key)` en esta misma l√≠nea.
                self.sync_script_particles_readback();
                self.sync_player_life_readback();
                self.sync_script_world();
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
                self.sync_script_particles_readback();
                self.sync_script_world();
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
    };
}
