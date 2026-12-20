use rai_engine_core::surface::SurfacePresentError;

use super::app_state::App;

impl App {
    /// Graba la escena en el `FrameTarget` del editor y fija el tamaño del viewport.
    pub fn render_scene(
        &mut self,
        frame: &crate::engine3d::vulkan::FrameTarget,
    ) -> Result<(), rai_engine_core::surface::SurfacePresentError> {
        self.apply_viewport_cursor_clip(frame);
        let Some(state) = self.state.as_mut() else {
            return Ok(());
        };
        state.set_viewport_size(winit::dpi::PhysicalSize::new(
            frame.extent.width,
            frame.extent.height,
        ));
        state.render_into(frame)
    }

    /// Render y present del host standalone.
    pub fn render_standalone(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.render() {
            Ok(_) => {}
            Err(SurfacePresentError::Reconfigure) => {
                let size = state.size();
                state.resize(size);
            }
            Err(SurfacePresentError::SkipFrame) => {}
            Err(SurfacePresentError::Validation) => {}
        }
    }
}
