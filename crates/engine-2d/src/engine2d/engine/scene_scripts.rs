//! Scripting de escena (macro compartida desde core).

rai_engine_core::impl_scene_scripts!(crate::engine2d::engine::State, crate::engine2d::ipc);

impl crate::engine2d::engine::State {
    /// 2D has no particle emitter API; the scene-script macro keeps the hook.
    pub fn sync_script_particles_readback(&self) {}
}
