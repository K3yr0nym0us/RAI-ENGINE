//! Per-frame update and tick of the standalone and in-process host.

use gilrs::{Button as GamepadButton, EventType as GamepadEventType};

use crate::engine3d::ipc::{EngineCommand, EngineCommandCommon};
use rai_engine_core::player_ui::game_menu::MenuSetting;

use super::app_state::App;
use super::input::map_gamepad_control_key;

impl App {
    /// Avanza simulación e input de play sin renderizar (el render lo decide el host).
    pub fn frame_update(&mut self) {
        let menu_open = self
            .state
            .as_ref()
            .is_some_and(crate::engine3d::engine::State::ui_menu_open);
        if menu_open && self.cursor_captured {
            self.release_cursor_for_dialog();
            self.menu_cursor_released = true;
        } else if !menu_open && self.menu_cursor_released {
            self.menu_cursor_released = false;
            if let Some(state) = self.state.take() {
                if state.is_preview_playing() && state.is_play_controller_active() {
                    self.capture_cursor_for_preview(&state);
                }
                self.state = Some(state);
            }
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.is_preview_playing() && !state.ui_menu_open() {
            let interaction_held = self
                .keyboard_mouse_pressed
                .iter()
                .any(|key| state.interaction_key_matches_target(key));
            state.set_interaction_held(interaction_held);
            for control_key in &self.keyboard_mouse_pressed {
                state.dispatch_on_keep_frame("keyboard_mouse", control_key);
            }
            for button in &self.gamepad_pressed {
                if let Some(control_key) = map_gamepad_control_key(*button) {
                    state.dispatch_on_keep_frame("gamepad", control_key);
                }
            }
        }
        state.poll_texture_tier_job();
        state.poll_figure_textures();
        state.poll_and_advance_model_preloads(
            crate::engine3d::config_3d::static_model_cache::MODEL_GPU_PARTS_PER_FRAME,
        );
        let flying = state.editor_fly_active() && {
            let (forward, right, up, _) =
                crate::engine3d::config_3d::editor_fly::fly_axes_from_keys(&self.editor_keys);
            self.mouse_right || self.mouse_middle || forward != 0.0 || right != 0.0 || up != 0.0
        };
        state.update_cursor_pick(flying);
        state.update();
        if !state.embedded
            && state
                .game_menu
                .settings
                .get(MenuSetting::FpsLimit)
                .is_some()
        {
            self.target_fps = state.target_fps;
        }
        let quit = std::mem::take(&mut state.game_menu.quit_requested);
        if state.ui_menu_open() {
            // El menú es modal: no aplica movimiento ni vuelo del jugador.
            self.keyboard_mouse_pressed.clear();
            self.gamepad_pressed.clear();
        } else if state.is_play_controller_active() {
            let inputs = state.play_controller_effective_inputs(&self.keyboard_mouse_pressed);
            state.apply_play_controller_keyboard(&inputs, state.delta_time);
        } else if state.editor_fly_active() {
            // WASD/Space/C para recorrer el mapa en edición.
            state.apply_editor_fly_input(&self.editor_keys, state.delta_time);
        }
        self.release_injected_taps();
        self.run_scene_commands();
        if quit {
            self.quit_game();
        }
    }

    /// "Quit game": a built game closes, the editor preview just stops playing.
    pub(super) fn quit_game(&mut self) {
        if self.state.as_ref().is_some_and(|state| state.embedded) {
            self.handle_command(EngineCommand::Common(
                EngineCommandCommon::SetPreviewPlaying { playing: false },
            ));
        } else {
            self.quit_requested = true;
        }
    }

    /// Input de mando y limpieza de teclas al salir de play. Una vez por frame.
    pub fn tick(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        state.prune_agent_cameras(rai_engine_core::platform::now_unix_ms());
        if state.is_preview_playing() {
            if state.is_play_controller_active() {
                state.clear_play_controller_script_frame();
            }
            if let Some(gilrs) = self.gilrs.as_mut() {
                while let Some(evt) = gilrs.next_event() {
                    match evt.event {
                        GamepadEventType::ButtonPressed(button, _) => {
                            self.gamepad_pressed.insert(button);
                            if state.ui_menu_open() {
                                match button {
                                    GamepadButton::DPadUp => {
                                        state.handle_ui_menu_key("UP");
                                    }
                                    GamepadButton::DPadDown => {
                                        state.handle_ui_menu_key("DOWN");
                                    }
                                    GamepadButton::South => {
                                        state.handle_ui_menu_key("ENTER");
                                    }
                                    GamepadButton::East | GamepadButton::Start => {
                                        state.handle_ui_menu_key("ESC");
                                    }
                                    GamepadButton::DPadLeft => {
                                        state.handle_ui_menu_key("LEFT");
                                    }
                                    GamepadButton::DPadRight => {
                                        state.handle_ui_menu_key("RIGHT");
                                    }
                                    GamepadButton::LeftTrigger => {
                                        state.handle_ui_menu_key("PAGE_PREVIOUS");
                                    }
                                    GamepadButton::RightTrigger => {
                                        state.handle_ui_menu_key("PAGE_NEXT");
                                    }
                                    _ => {}
                                }
                            } else if button == GamepadButton::Start
                                && state.ui_menu_open_key("ESC").is_some()
                            {
                                state.handle_ui_menu_key("ESC");
                            } else if let Some(control_key) = map_gamepad_control_key(button) {
                                state.dispatch_on_press("gamepad", control_key);
                                state.dispatch_on_keep_key_down(control_key);
                            }
                        }
                        GamepadEventType::ButtonReleased(button, _) => {
                            self.gamepad_pressed.remove(&button);
                            if !state.ui_menu_open()
                                && let Some(control_key) = map_gamepad_control_key(button)
                            {
                                state.dispatch_on_keep_key_up("gamepad", control_key);
                            }
                        }
                        _ => {}
                    }
                }
            }
        } else {
            self.keyboard_mouse_pressed.clear();
            self.injected_taps.clear();
            self.gamepad_pressed.clear();
        }
    }
}
