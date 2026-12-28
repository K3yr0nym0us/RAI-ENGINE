//! Play-mode key handling shared by the window events and by simulated input.
//! Simulated input never reaches the OS: it enters the engine's own handlers.

use std::collections::HashSet;

use crate::engine3d::engine::State;

use super::app_state::App;

/// Degrees of look per relative mouse unit are fixed by the engine camera.
const LOOK_LIMIT_DEGREES: f32 = 360.0;

/// Input an external driver (the MCP server) can feed to a running game.
#[derive(Clone, Debug, PartialEq)]
pub enum InjectedInput {
    /// Holds a key until `KeyUp` or `ReleaseAll`.
    KeyDown(String),
    KeyUp(String),
    /// Presses now and releases after the next frame.
    KeyTap(String),
    /// Positive values turn like moving the mouse right / down.
    Look {
        yaw_degrees: f32,
        pitch_degrees: f32,
    },
    /// Clicks a button of the open UI menu by its element id.
    ClickMenu(u32),
    ReleaseAll,
}

/// Keys the game can receive, spelled as in the control bindings.
fn is_control_key(key: &str) -> bool {
    let single = key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    single
        || matches!(
            key,
            "SPACE"
                | "TAB"
                | "ESC"
                | "ENTER"
                | "UP"
                | "DOWN"
                | "LEFT"
                | "RIGHT"
                | "CTRL"
                | "SHIFT"
                | "ALT"
                | "MOUSE_LEFT"
                | "MOUSE_RIGHT"
                | "MOUSE_MIDDLE"
        )
}

fn control_key(key: &str) -> Result<String, String> {
    let key = key.trim().to_ascii_uppercase();
    if is_control_key(&key) {
        Ok(key)
    } else {
        Err(format!(
            "unknown key '{key}': use A-Z, 0-9, SPACE, TAB, ESC, ENTER, UP, DOWN, LEFT, RIGHT, CTRL, SHIFT, ALT, MOUSE_LEFT, MOUSE_RIGHT or MOUSE_MIDDLE"
        ))
    }
}

/// Gives the UI menu its chance at a key. `true` when the menu consumed it.
pub(super) fn play_menu_key(state: &mut State, key: &str, pressed: bool, repeat: bool) -> bool {
    if pressed && !repeat && state.handle_ui_menu_key(key) {
        return true;
    }
    !pressed && state.ui_menu_open()
}

/// Delivers a key to the running game.
pub(super) fn play_game_key(
    state: &mut State,
    held: &mut HashSet<String>,
    key: &str,
    pressed: bool,
    repeat: bool,
) {
    if pressed {
        // El host solo registra la tecla; la entidad mirada decide si le
        // corresponde al resolver su tooltip.
        if !repeat && !key.starts_with("MOUSE_") {
            state.queue_interact_key(key.to_string());
        }
        held.insert(key.to_string());
        if !repeat {
            state.dispatch_on_press("keyboard_mouse", key);
            state.dispatch_on_keep_key_down(key);
        }
    } else {
        held.remove(key);
        state.dispatch_on_keep_key_up("keyboard_mouse", key);
    }
}

impl App {
    /// Applies simulated input to the game in play.
    pub fn inject_input(&mut self, input: InjectedInput) -> Result<(), String> {
        let Some(state) = self.state.as_mut() else {
            return Err("engine is not ready".into());
        };
        if !state.is_preview_playing() {
            return Err("simulated input only works while the game is playing".into());
        }
        let held = &mut self.keyboard_mouse_pressed;
        match input {
            InjectedInput::KeyDown(key) => {
                let key = control_key(&key)?;
                if !play_menu_key(state, &key, true, false) && !state.ui_menu_open() {
                    play_game_key(state, held, &key, true, false);
                }
            }
            InjectedInput::KeyUp(key) => {
                let key = control_key(&key)?;
                if !play_menu_key(state, &key, false, false) {
                    play_game_key(state, held, &key, false, false);
                }
            }
            InjectedInput::KeyTap(key) => {
                let key = control_key(&key)?;
                if !play_menu_key(state, &key, true, false) && !state.ui_menu_open() {
                    play_game_key(state, held, &key, true, false);
                    self.injected_taps.push(key);
                }
            }
            InjectedInput::Look {
                yaw_degrees,
                pitch_degrees,
            } => {
                let valid = |v: f32| v.is_finite() && v.abs() <= LOOK_LIMIT_DEGREES;
                if !valid(yaw_degrees) || !valid(pitch_degrees) {
                    return Err("look angles must be within -360..360 degrees".into());
                }
                if state.ui_menu_open() || !state.is_play_controller_active() {
                    return Err("there is no player camera to turn right now".into());
                }
                let unit = crate::engine3d::config_3d::character_anchor::PLAY_CHARACTER_MOUSE_SPEED;
                // The angles are exact: undo the player's sensitivity.
                let (scale_x, scale_y) = state.look_scale();
                state.apply_fps_mouse_look(
                    yaw_degrees.to_radians() / unit / scale_x,
                    pitch_degrees.to_radians() / unit / scale_y,
                );
            }
            InjectedInput::ClickMenu(id) => state.click_ui_menu_button(id)?,
            InjectedInput::ReleaseAll => {
                self.injected_taps.clear();
                for key in held.drain().collect::<Vec<_>>() {
                    state.dispatch_on_keep_key_up("keyboard_mouse", &key);
                }
            }
        }
        Ok(())
    }

    /// Releases the taps once a frame has seen them held.
    pub(super) fn release_injected_taps(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        for key in std::mem::take(&mut self.injected_taps) {
            play_game_key(state, &mut self.keyboard_mouse_pressed, &key, false, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::control_key;

    #[test]
    fn accepts_binding_names_only() {
        assert_eq!(control_key(" w ").as_deref(), Ok("W"));
        assert_eq!(control_key("space").as_deref(), Ok("SPACE"));
        assert_eq!(control_key("mouse_left").as_deref(), Ok("MOUSE_LEFT"));
        assert!(control_key("F4").is_err());
        assert!(control_key("WW").is_err());
    }
}
