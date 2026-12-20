mod animation;
mod assets;
mod core;
mod entities;
mod player_ui;
mod scene;
mod scripts;

use crate::engine2d::ipc::EngineCommand;

use super::State;

impl State {
    pub fn handle_command(&mut self, cmd: EngineCommand) {
        let cmd = match self.handle_core_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_scene_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_entities_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_animation_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_scripts_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_assets_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let cmd = match self.handle_player_ui_command(cmd) {
            Some(cmd) => cmd,
            None => return,
        };
        let _ = cmd;
    }
}
