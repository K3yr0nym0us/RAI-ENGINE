use super::*;

mod edit;
mod interaction;
mod particles;
mod spawn;

impl State {
    pub fn cmd_entities(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        let mut cmd = Some(cmd);
        if let Some(c) = cmd.take() {
            cmd = self.cmd_entities_spawn(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_entities_edit(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_entities_interaction(c);
        }
        if let Some(c) = cmd.take() {
            cmd = self.cmd_entities_particles(c);
        }
        cmd
    }
}
