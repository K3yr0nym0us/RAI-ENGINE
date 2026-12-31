use winit::dpi::PhysicalPosition;
use winit::window::CursorGrabMode;

#[cfg(target_os = "linux")]
use crate::engine3d::platform::is_x11_backend;

use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent};

use super::app_state::App;
use super::drag::{cancel_entity_grab, clear_entity_drag_fields};

impl App {
    pub(super) fn reset_x11_mouse_filter(&mut self) {
        #[cfg(target_os = "linux")]
        self.x11_mouse_motion.reset();
    }

    pub(super) fn filter_device_motion(
        &mut self,
        delta_x: f32,
        delta_y: f32,
    ) -> Option<(f32, f32)> {
        #[cfg(target_os = "linux")]
        {
            if !is_x11_backend() {
                return Some((delta_x, delta_y));
            }
            self.x11_mouse_motion.filter(delta_x, delta_y)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Some((delta_x, delta_y))
        }
    }

    pub(super) fn reset_preview_input_state(&mut self, state: &mut crate::engine3d::engine::State) {
        self.reset_x11_mouse_filter();
        self.last_cursor = None;
        self.mouse_middle = false;
        self.mouse_right = false;
        self.editor_keys.clear();
        self.left_click_pos = None;
        self.right_click_pos = None;
        clear_entity_drag_fields(&mut self.entity_drag, &mut self.entity_drag_start, state);
        state.reset_transform_gizmo_hold();
        cancel_entity_grab(&mut self.entity_grab, state);
        self.keyboard_mouse_pressed.clear();
        self.gamepad_pressed.clear();
        state.reset_play_controller_motion();
    }

    pub(super) fn capture_cursor_for_preview(&mut self, state: &crate::engine3d::engine::State) {
        self.menu_cursor_released = false;
        self.reset_x11_mouse_filter();
        if !state.is_play_controller_active() {
            self.release_cursor_after_preview(state);
            return;
        }

        // En el editor la ventana es compartida: ocultamos el cursor y lo confinamos
        // a la ventana; `apply_viewport_cursor_clip` lo restringe al viewport del juego.
        if state.embedded {
            let window = state.window();
            window.set_cursor_visible(false);
            if let Err(err) = window.set_cursor_grab(CursorGrabMode::Confined) {
                log::warn!("[preview] no se pudo confinar el cursor a la ventana: {err}");
            }
            self.clip_rect = None;
            self.cursor_captured = true;
            return;
        }

        let window = state.window();
        let size = state.size();
        let center = PhysicalPosition::new(size.width as f64 * 0.5, size.height as f64 * 0.5);
        let _ = window.set_cursor_position(center);

        let grab_result = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|lock_err| {
                log::warn!(
                    "[preview] CursorGrabMode::Locked no disponible: {lock_err}; intentando Confined"
                );
                window.set_cursor_grab(CursorGrabMode::Confined)
            });

        match grab_result {
            Ok(()) => {
                window.set_cursor_visible(false);
                self.cursor_captured = true;
            }
            Err(err) => {
                window.set_cursor_visible(true);
                self.cursor_captured = false;
                log::warn!("[preview] no se pudo capturar el cursor: {err}");
            }
        }
    }

    pub(super) fn release_cursor_after_preview(&mut self, state: &crate::engine3d::engine::State) {
        self.reset_x11_mouse_filter();
        let window = state.window();
        if let Err(err) = window.set_cursor_grab(CursorGrabMode::None) {
            log::warn!("[preview] no se pudo liberar el cursor: {err}");
        }
        window.set_cursor_visible(true);
        rai_engine_core::platform::release_cursor_clip();
        self.clip_rect = None;
        self.cursor_captured = false;
        self.editor_fly_capture = false;
    }

    /// Libera el cursor al abrir una modal/confirmación de salida.
    pub fn release_cursor_for_dialog(&mut self) {
        self.reset_x11_mouse_filter();
        if let Some(state) = self.state.as_ref() {
            let window = state.window();
            window.set_cursor_visible(true);
            let _ = window.set_cursor_grab(CursorGrabMode::None);
        }
        rai_engine_core::platform::release_cursor_clip();
        self.clip_rect = None;
        self.cursor_captured = false;
        self.editor_fly_capture = false;
        // Si se perdió el foco con RMB pulsado, el KeyUp/MouseUp puede no
        // llegar: sin esto el view seguiría girando con el cursor libre.
        self.mouse_right = false;
        // Tampoco debe quedar armado un click derecho que abriría una modal
        // con una posición vieja al recuperar el foco.
        self.right_click_pos = None;
        self.right_click_motion = (0.0, 0.0);
        if let Some(state) = self.state.as_mut() {
            clear_entity_drag_fields(&mut self.entity_drag, &mut self.entity_drag_start, state);
            state.reset_transform_gizmo_hold();
        }
    }

    /// Aplica `ClipCursor` al rect físico del viewport del editor.
    pub(super) fn apply_viewport_cursor_clip(
        &mut self,
        frame: &crate::engine3d::vulkan::FrameTarget,
    ) {
        if !self.cursor_captured {
            return;
        }
        let Some(state) = self.state.as_ref() else {
            return;
        };
        // Si la ventana perdió el foco o está minimizada, no se puede dejar el cursor
        // atrapado en el viewport: el usuario no podría usar la barra de tareas ni Alt+Tab.
        if !state.engine_window_focused || state.window().is_minimized().unwrap_or(false) {
            #[cfg(not(target_os = "windows"))]
            let _ = state.window().set_cursor_grab(CursorGrabMode::None);
            rai_engine_core::platform::release_cursor_clip();
            self.clip_rect = None;
            return;
        }
        let Ok(window_pos) = state.window().inner_position() else {
            return;
        };
        let rect = (
            window_pos.x + frame.offset.x,
            window_pos.y + frame.offset.y,
            frame.extent.width,
            frame.extent.height,
        );
        // Reaplica el clip cada frame: Windows puede resetearlo al cambiar de foco.
        #[cfg(target_os = "windows")]
        rai_engine_core::platform::clip_cursor_to_rect(rect.0, rect.1, rect.2, rect.3);
        #[cfg(not(target_os = "windows"))]
        rai_engine_core::platform::clip_cursor_to_rect(
            state.window(),
            rect.0,
            rect.1,
            rect.2,
            rect.3,
        );
        self.clip_rect = Some(rect);

        // En play se recentra para que el look relativo no llegue al borde del clip.
        // En el vuelo del editor se usa el movimiento relativo del DeviceEvent, así
        // que recentrar movería `last_cursor` y rompería el click derecho sin
        // arrastre (propiedades). El clip ya mantiene el cursor dentro del viewport.
        if !self.editor_fly_capture {
            let center = PhysicalPosition::new(
                (frame.offset.x + frame.extent.width as i32 / 2) as f64,
                (frame.offset.y + frame.extent.height as i32 / 2) as f64,
            );
            let _ = state.window().set_cursor_position(center);
        }
    }

    pub(super) fn sync_preview_playback_side_effects(
        &mut self,
        state: &mut crate::engine3d::engine::State,
        was_playing: bool,
    ) {
        if state.is_preview_playing() {
            state.window().focus_window();
        }

        if state.is_play_controller_active() {
            state.sync_fps_camera_mode();
            self.capture_cursor_for_preview(state);
        } else {
            self.release_cursor_after_preview(state);
            if state.has_play_character() {
                state.sync_fps_camera_mode();
            }
        }

        if was_playing != state.is_preview_playing() {
            crate::engine3d::ipc::send_event(&EngineEvent::PreviewPlayingChanged {
                playing: state.is_preview_playing(),
            });
        }
    }

    pub(super) fn set_preview_playing(
        &mut self,
        state: &mut crate::engine3d::engine::State,
        playing: bool,
    ) {
        let was_playing = state.is_preview_playing();
        self.reset_preview_input_state(state);
        state.handle_command(EngineCommand::Common(
            EngineCommandCommon::SetPreviewPlaying { playing },
        ));
        self.sync_preview_playback_side_effects(state, was_playing);
    }
}
