//! Native window of the dialog slot (`ui::dialogs`) and the input block that
//! makes a confirmation modal: winit windows do not do it on their own.

use winit::event::{ElementState, MouseButton};

use super::*;
use crate::editor::ui::dialogs::{self, Choice};

impl EditorWindow {
    /// Opens, retitles or closes the dialog window after the pending state.
    pub(super) fn sync_dialog_window(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = dialogs::pending(&self.app);
        if wanted == self.dialog_window.as_ref().map(ModalWindow::kind) {
            if let (Some(kind), Some(window)) = (wanted, self.dialog_window.as_mut()) {
                let title = dialogs::title(&self.app, kind);
                if window.locale() != self.app.cli.locale || window.title_needs_refresh(&title) {
                    window.set_locale(self.app.cli.locale, title);
                }
            }
            return;
        }
        if self.dialog_window.take().is_some() && wanted.is_none() {
            self.focus_below_dialog();
        }
        let Some(kind) = wanted else {
            return;
        };
        let title = dialogs::title(&self.app, kind);
        match ModalWindow::open(
            event_loop,
            self.gpu.shared_gpu(),
            self.window.as_ref(),
            app_window_icon(),
            kind,
            title.clone(),
        ) {
            Ok(mut window) => {
                window.set_locale(self.app.cli.locale, title);
                if let Some(engine) = self.engine.as_mut() {
                    engine.release_cursor();
                }
                self.dialog_window = Some(window);
            }
            Err(error) => {
                log::error!("[editor] ventana de diálogo: {error}");
                dialogs::resolve(&mut self.app, kind, Choice::Cancel);
            }
        }
    }

    /// Gives the keyboard back to the window the dialog was covering.
    fn focus_below_dialog(&self) {
        match self.modal_window.as_ref() {
            Some(modal) => modal.focus(),
            None => self.window.focus_window(),
        }
    }

    /// Window that must be answered before anything else.
    fn blocking_window(&self) -> Option<&ModalWindow> {
        [
            &self.dialog_window,
            &self.modal_window,
            &self.tooltip_window,
        ]
        .into_iter()
        .flatten()
        .find(|window| window.kind().blocks_editor())
    }
}

/// User actions a blocked window must not receive. Releases still pass, so no
/// key or button stays stuck.
fn is_blocked_input(event: &WindowEvent) -> bool {
    match event {
        WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
        WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
        WindowEvent::MouseWheel { .. }
        | WindowEvent::CursorMoved { .. }
        | WindowEvent::Ime(_)
        | WindowEvent::Touch(_)
        | WindowEvent::HoveredFile(_)
        | WindowEvent::DroppedFile(_)
        | WindowEvent::CloseRequested => true,
        _ => false,
    }
}

/// A click or a close attempt on a blocked window brings the question forward.
fn asks_for_attention(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left | MouseButton::Right,
            ..
        } | WindowEvent::CloseRequested
    )
}

impl EditorApplication {
    /// `true` when the event belongs to a window blocked by a confirmation.
    pub(super) fn block_for_confirmation(
        &mut self,
        window_id: WindowId,
        event: &WindowEvent,
    ) -> bool {
        let Some(blocker) = self.editor.as_ref().and_then(EditorWindow::blocking_window) else {
            return false;
        };
        if blocker.window_id() == window_id || !is_blocked_input(event) {
            return false;
        }
        if asks_for_attention(event) {
            blocker.focus();
        }
        true
    }

    /// Dialog window events: Esc and the close button cancel.
    pub(super) fn handle_dialog_window_event(&mut self, event: WindowEvent) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(window) = editor.dialog_window.as_mut() else {
            return;
        };
        let choice = if matches!(event, WindowEvent::CloseRequested) {
            Some(Choice::Cancel)
        } else {
            let response = window.on_window_event(&event);
            let is_redraw = matches!(event, WindowEvent::RedrawRequested);
            let is_input = matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            );
            if (response.repaint || is_input) && !is_redraw {
                window.request_redraw();
            }
            if response.consumed && !is_redraw {
                return;
            }
            match event {
                WindowEvent::Occluded(occluded) => {
                    window.set_occluded(occluded);
                    if !occluded {
                        window.request_redraw();
                    }
                }
                WindowEvent::Resized(size) => {
                    if let Err(error) = window.resize(size) {
                        log::error!("[editor] ventana de diálogo: {error}");
                    }
                    window.request_redraw();
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    let size = window.inner_size();
                    if let Err(error) = window.resize(size) {
                        log::error!("[editor] ventana de diálogo: {error}");
                    }
                    window.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    if let Err(error) = window.render(&mut editor.app) {
                        log::error!("[editor] ventana de diálogo: {error}");
                    }
                }
                _ => {}
            }
            window.take_choice()
        };
        let Some(choice) = choice else {
            return;
        };
        // Closed before applying: saving may open the OS file dialog, which the
        // always-on-top window would cover.
        let kind = window.kind();
        editor.dialog_window = None;
        editor.focus_below_dialog();
        dialogs::resolve(&mut editor.app, kind, choice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::DeviceId;

    fn click(state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        }
    }

    #[test]
    fn a_confirmation_blocks_actions_but_lets_releases_through() {
        assert!(is_blocked_input(&click(ElementState::Pressed)));
        assert!(!is_blocked_input(&click(ElementState::Released)));
        assert!(is_blocked_input(&WindowEvent::CloseRequested));
        assert!(!is_blocked_input(&WindowEvent::RedrawRequested));
        assert!(!is_blocked_input(&WindowEvent::Focused(false)));
        assert!(asks_for_attention(&click(ElementState::Pressed)));
        assert!(asks_for_attention(&WindowEvent::CloseRequested));
    }
}
