use gilrs::Button as GamepadButton;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

// ---------------------------------------------------------------------------
// Consulta de Ctrl en el OS (sin depender del foco de ventana del motor)
// ---------------------------------------------------------------------------

/// Usamos GetAsyncKeyState para consultar el estado real del Ctrl
/// sin depender del foco de ventana. Esto evita el bug de "toggle" que ocurre
/// cuando la ventana del motor pierde el foco (p. ej. al hacer click en una
/// ventana modal del editor) y el keyup de Control nunca llega al viewport.
pub(super) fn query_ctrl_held_os() -> bool {
    rai_engine_core::platform::query_ctrl_held_os()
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

/// What a pad button does while a menu is open.
pub(super) fn gamepad_menu_key(button: GamepadButton) -> Option<&'static str> {
    match button {
        GamepadButton::DPadUp => Some("UP"),
        GamepadButton::DPadDown => Some("DOWN"),
        GamepadButton::DPadLeft => Some("LEFT"),
        GamepadButton::DPadRight => Some("RIGHT"),
        GamepadButton::South => Some("ENTER"),
        GamepadButton::East | GamepadButton::Start => Some("ESC"),
        GamepadButton::LeftTrigger => Some("PAGE_PREVIOUS"),
        GamepadButton::RightTrigger => Some("PAGE_NEXT"),
        _ => None,
    }
}

pub(super) const ENTITY_CLICK_DRAG_THRESHOLD_PX: f32 = 5.0;

pub(super) fn monitor_refresh_hz(window: &winit::window::Window) -> u32 {
    rai_engine_core::platform::monitor_refresh_hz(window)
}
