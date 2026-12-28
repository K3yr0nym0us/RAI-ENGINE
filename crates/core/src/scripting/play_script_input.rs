/// Snapshot de input de juego inyectado en el contexto Rhai antes de scripts de control.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct PlayScriptInput {
    pub is_play: bool,
    pub mouse_world_2d: Option<(f32, f32)>,
    pub play_aim_dir_3d: Option<(f32, f32, f32)>,
    pub character: PlayCharacterMotion,
    /// Keys and buttons that went down since the last frame.
    pub pressed_keys: Vec<String>,
}

/// Name `engine.key_pressed` knows a pressed key by. Gamepad buttons carry a
/// prefix so that the pad's "A" is not the keyboard's.
#[must_use]
pub fn pressed_key_name(device: &str, control_key: &str) -> String {
    if device == "gamepad" {
        format!("GAMEPAD_{control_key}")
    } else {
        control_key.to_string()
    }
}

/// What the 3D play character did in the last controller step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayCharacterMotion {
    pub crouching: bool,
    pub moving: bool,
    pub moving_back: bool,
    pub on_floor: bool,
    pub rising: bool,
    /// Seconds since leaving the floor; zero while standing.
    pub air_time: f32,
    /// Seconds since landing; zero while airborne.
    pub ground_time: f32,
    /// Length of the last finished jump or fall.
    pub last_air_time: f32,
    /// Look yaw in radians: zero faces -Z, positive turns left.
    pub look_yaw: f32,
    /// Look pitch in radians, positive upwards.
    pub look_pitch: f32,
}
