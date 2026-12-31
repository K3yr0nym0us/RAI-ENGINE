use gilrs::Button as GamepadButton;
use winit::event::MouseButton;
use winit::keyboard::{Key, KeyCode, PhysicalKey};

use crate::engine3d::engine::State;

/// Which rotate key a Q/E event belongs to: `Some(true)` for Q,
/// `Some(false)` for E (physical position first, text as fallback,
/// same rule as the plane tool).
pub(super) fn qe_rotate_key(key: PhysicalKey, text: Option<&str>) -> Option<bool> {
    if matches!(key, PhysicalKey::Code(KeyCode::KeyQ))
        || text.is_some_and(|t| t.eq_ignore_ascii_case("q"))
    {
        Some(true)
    } else if matches!(key, PhysicalKey::Code(KeyCode::KeyE))
        || text.is_some_and(|t| t.eq_ignore_ascii_case("e"))
    {
        Some(false)
    } else {
        None
    }
}

/// Evita que Q/E se consuman como texto en player_ui mientras la herramienta plano está activa.
pub(super) fn is_plane_tool_rotate_key(key: PhysicalKey, text: Option<&str>) -> bool {
    if matches!(key, PhysicalKey::Code(KeyCode::KeyQ | KeyCode::KeyE)) {
        return true;
    }
    text.is_some_and(|t| t.eq_ignore_ascii_case("q") || t.eq_ignore_ascii_case("e"))
}

/// Logical +/- (including standalone and layout-specific keys) or numpad
/// add/subtract: `Some(true)` grows the cut ghost and `Some(false)` shrinks it.
pub(super) fn cut_resize_key(logical: &Key, physical: PhysicalKey) -> Option<bool> {
    if let Key::Character(character) = logical {
        match character.as_str() {
            "+" | "=" => return Some(true),
            "-" | "_" => return Some(false),
            _ => {}
        }
    }
    match physical {
        PhysicalKey::Code(KeyCode::NumpadAdd) => Some(true),
        PhysicalKey::Code(KeyCode::NumpadSubtract) => Some(false),
        _ => None,
    }
}

/// Consumes Q/E rotate and +/- resize edges while the cut tool is active.
pub(super) fn cut_tool_key(
    state: &mut State,
    physical_key: PhysicalKey,
    logical_key: &Key,
    text: Option<&str>,
    pressed: bool,
    repeat: bool,
) -> bool {
    if !state.cut_is_active() {
        return false;
    }
    if let Some(q) = qe_rotate_key(physical_key, text) {
        if pressed {
            state.cut_press_rotate(q, repeat);
        } else {
            state.cut_release_rotate(q);
        }
        return true;
    }
    if let Some(grow) = cut_resize_key(logical_key, physical_key) {
        if pressed {
            state.cut_press_resize(grow, repeat);
        } else {
            state.cut_release_resize(grow);
        }
        return true;
    }
    false
}

pub(super) fn key_code_from_physical(key: PhysicalKey) -> Option<KeyCode> {
    match key {
        PhysicalKey::Code(code) => Some(code),
        _ => None,
    }
}

/// Convierte un `KeyCode` de winit a la string de control usada en los bindings.
///
/// Usa el nombre del variant (via Debug) para mapear automáticamente cualquier tecla
/// de letra (KeyA-KeyZ → "A"-"Z") y dígito (Digit0-Digit9 → "0"-"9") sin necesitar
/// actualizar este archivo al agregar nuevas teclas en el frontend.
pub(super) fn map_keyboard_control_key(code: KeyCode) -> Option<String> {
    let debug = format!("{code:?}");

    // Letras: "KeyA" → "A", "KeyZ" → "Z"
    if let Some(letter) = debug.strip_prefix("Key")
        && letter.len() == 1
        && letter.as_bytes()[0].is_ascii_alphabetic()
    {
        return Some(letter.to_uppercase());
    }

    // Dígitos: "Digit0" → "0", "Digit9" → "9"
    if let Some(digit) = debug.strip_prefix("Digit")
        && digit.len() == 1
        && digit.as_bytes()[0].is_ascii_digit()
    {
        return Some(digit.to_string());
    }

    // Teclas especiales con nombre distinto al variant
    match code {
        KeyCode::Space => Some("SPACE".to_string()),
        KeyCode::Tab => Some("TAB".to_string()),
        KeyCode::Escape => Some("ESC".to_string()),
        KeyCode::Enter => Some("ENTER".to_string()),
        KeyCode::ArrowUp => Some("UP".to_string()),
        KeyCode::ArrowDown => Some("DOWN".to_string()),
        KeyCode::ArrowLeft => Some("LEFT".to_string()),
        KeyCode::ArrowRight => Some("RIGHT".to_string()),
        KeyCode::ControlLeft | KeyCode::ControlRight => Some("CTRL".to_string()),
        KeyCode::ShiftLeft | KeyCode::ShiftRight => Some("SHIFT".to_string()),
        KeyCode::AltLeft | KeyCode::AltRight => Some("ALT".to_string()),
        _ => None,
    }
}

pub(super) fn map_mouse_control_key(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Left => Some("MOUSE_LEFT"),
        MouseButton::Right => Some("MOUSE_RIGHT"),
        MouseButton::Middle => Some("MOUSE_MIDDLE"),
        _ => None,
    }
}

pub(super) fn map_gamepad_control_key(button: GamepadButton) -> Option<&'static str> {
    match button {
        GamepadButton::South => Some("A"),
        GamepadButton::East => Some("B"),
        GamepadButton::West => Some("X"),
        GamepadButton::North => Some("Y"),
        GamepadButton::LeftTrigger => Some("LB"),
        GamepadButton::RightTrigger => Some("RB"),
        GamepadButton::LeftTrigger2 => Some("LT"),
        GamepadButton::RightTrigger2 => Some("RT"),
        GamepadButton::Select => Some("BACK"),
        GamepadButton::Start => Some("START"),
        GamepadButton::LeftThumb => Some("L3"),
        GamepadButton::RightThumb => Some("R3"),
        GamepadButton::DPadUp => Some("D-UP"),
        GamepadButton::DPadDown => Some("D-DOWN"),
        GamepadButton::DPadLeft => Some("D-LEFT"),
        GamepadButton::DPadRight => Some("D-RIGHT"),
        _ => None,
    }
}
