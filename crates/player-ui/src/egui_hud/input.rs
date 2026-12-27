use std::collections::HashSet;

use egui::{Event, Id, Modifiers, PointerButton};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

/// Cola de input para el ctx egui del juego. Vive siempre en `State` (aunque
/// el ctx aún no exista) para no perder eventos entre la apertura del menú
/// y el primer frame con HUD.
pub struct EguiHudInput {
    pub events: Vec<Event>,
    modifiers: Modifiers,
    /// Última posición del puntero en píxeles físicos del viewport.
    pointer_pos_px: Option<(f32, f32)>,
    /// Píxeles por punto vigente (se refresca en cada pase de render).
    pub ppp: f32,
    pub focused: bool,
    /// Claves ya avisadas por log (el snapshot corre cada frame).
    warned: HashSet<String>,
    /// Portapapeles del SO perezoso (arboard); `None` si no está disponible.
    #[cfg(not(target_os = "android"))]
    clipboard: Option<arboard::Clipboard>,
    /// Último texto copiado por el HUD (respaldo si el SO no responde).
    clipboard_fallback: String,
    /// Clave del botón bajo el cursor en el último pase interactivo
    /// (detección de borde para sincronizar el foco de menú).
    pub hovered_button_key: Option<String>,
    /// Widget egui enfocado en el último pase (un TextEdit en play).
    pub focused_widget_id: Option<Id>,
    /// Último cursor aplicado a la ventana.
    pub cursor_icon: Option<egui::CursorIcon>,
}

impl Default for EguiHudInput {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            modifiers: Modifiers::default(),
            pointer_pos_px: None,
            ppp: 1.0,
            focused: true,
            warned: HashSet::new(),
            #[cfg(not(target_os = "android"))]
            clipboard: None,
            clipboard_fallback: String::new(),
            hovered_button_key: None,
            focused_widget_id: None,
            cursor_icon: None,
        }
    }
}

impl EguiHudInput {
    fn points(&self, pos_px: (f32, f32)) -> egui::Pos2 {
        egui::pos2(pos_px.0 / self.ppp, pos_px.1 / self.ppp)
    }

    pub fn warn_once(&mut self, key: String, message: String) {
        if self.warned.insert(key) {
            log::warn!("{message}");
        }
    }

    /// Texto del portapapeles del SO para pegar (Ctrl/Cmd+V); si el SO no
    /// responde se usa el último copiado dentro del HUD.
    fn read_clipboard(&mut self) -> Option<String> {
        #[cfg(target_os = "android")]
        {
            (!self.clipboard_fallback.is_empty()).then(|| self.clipboard_fallback.clone())
        }
        #[cfg(not(target_os = "android"))]
        {
            if self.clipboard.is_none() {
                self.clipboard = arboard::Clipboard::new().ok();
            }
            let clipboard = self.clipboard.as_mut()?;
            if let Ok(text) = clipboard.get_text()
                && !text.is_empty()
            {
                self.clipboard_fallback.clone_from(&text);
                return Some(text);
            }
            (!self.clipboard_fallback.is_empty()).then(|| self.clipboard_fallback.clone())
        }
    }

    /// Texto a pegar para una tecla física: solo Ctrl/Cmd+V pulsado.
    fn paste_text_for(&mut self, pressed: bool, physical_key: PhysicalKey) -> Option<String> {
        if pressed
            && (self.modifiers.ctrl || self.modifiers.command)
            && matches!(physical_key, PhysicalKey::Code(KeyCode::KeyV))
        {
            self.read_clipboard()
        } else {
            None
        }
    }

    /// Escribe al portapapeles del SO lo que egui copió (`CopyText`).
    pub fn write_clipboard(&mut self, text: &str) {
        self.clipboard_fallback = text.to_owned();
        #[cfg(not(target_os = "android"))]
        {
            if self.clipboard.is_none() {
                self.clipboard = arboard::Clipboard::new().ok();
            }
            if let Some(clipboard) = self.clipboard.as_mut() {
                let _ = clipboard.set_text(text.to_owned());
            }
        }
    }

    /// Traduce un `WindowEvent` del host a eventos egui. El host ya entrega
    /// el cursor en píxeles del viewport (el editor lo traduce; en
    /// standalone la ventana es el viewport).
    pub fn on_window_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let pos_px = (position.x as f32, position.y as f32);
                self.pointer_pos_px = Some(pos_px);
                let pos = self.points(pos_px);
                self.events.push(Event::PointerMoved(pos));
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer_pos_px = None;
                self.events.push(Event::PointerGone);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                let Some(button) = map_pointer_button(*button) else {
                    return;
                };
                let Some(pos_px) = self.pointer_pos_px else {
                    return;
                };
                self.events.push(Event::PointerButton {
                    pos: self.points(pos_px),
                    button,
                    pressed: *state == ElementState::Pressed,
                    modifiers: self.modifiers,
                });
            }
            // A finger acts as the primary pointer (Android, touch screens).
            WindowEvent::Touch(touch) => {
                let pos = self.points((touch.location.x as f32, touch.location.y as f32));
                self.events
                    .extend(touch_pointer_events(touch.phase, pos, self.modifiers));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (unit, delta) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (egui::MouseWheelUnit::Line, egui::vec2(*x, *y))
                    }
                    MouseScrollDelta::PixelDelta(pos) => (
                        egui::MouseWheelUnit::Point,
                        egui::vec2(pos.x as f32, pos.y as f32),
                    ),
                };
                self.events.push(Event::MouseWheel {
                    unit,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers: self.modifiers,
                });
            }
            WindowEvent::KeyboardInput {
                event: key_event, ..
            } => {
                let pressed = key_event.state == ElementState::Pressed;
                // Ctrl/Cmd+V: egui espera que el host traduzca el atajo a
                // `Event::Paste` con el texto del portapapeles (como hace
                // egui-winit); el resto de atajos (copiar/cortar) los
                // resuelve el propio TextEdit desde `Event::Key`.
                let paste_text = self.paste_text_for(pressed, key_event.physical_key);
                if let PhysicalKey::Code(code) = key_event.physical_key
                    && let Some(key) = map_key_code(code)
                {
                    self.events.push(Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed,
                        repeat: key_event.repeat,
                        modifiers: self.modifiers,
                    });
                }
                if let Some(text) = paste_text
                    && !text.is_empty()
                {
                    self.events.push(Event::Paste(text));
                }
                if pressed
                    && let Some(text) = key_event.text.as_deref()
                    && !text.is_empty()
                    && !self.modifiers.ctrl
                    && !self.modifiers.command
                {
                    self.events.push(Event::Text(text.to_owned()));
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers_from_state(modifiers.state());
                self.events.push(Event::ModifiersChanged(self.modifiers));
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.events.push(Event::Text(text.clone()));
            }
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
            }
            _ => {}
        }
    }
}

fn touch_pointer_events(
    phase: winit::event::TouchPhase,
    pos: egui::Pos2,
    modifiers: Modifiers,
) -> Vec<Event> {
    use winit::event::TouchPhase as Phase;
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    match phase {
        Phase::Started => vec![Event::PointerMoved(pos), button(true)],
        Phase::Moved => vec![Event::PointerMoved(pos)],
        // Leaving afterwards drops the hover a finger cannot keep.
        Phase::Ended => vec![button(false), Event::PointerGone],
        Phase::Cancelled => vec![Event::PointerGone],
    }
}

fn modifiers_from_state(state: ModifiersState) -> Modifiers {
    let command = state.contains(ModifiersState::CONTROL) || state.contains(ModifiersState::SUPER);
    Modifiers {
        alt: state.contains(ModifiersState::ALT),
        ctrl: state.contains(ModifiersState::CONTROL),
        shift: state.contains(ModifiersState::SHIFT),
        mac_cmd: false,
        command,
    }
}

fn map_pointer_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Primary),
        MouseButton::Right => Some(PointerButton::Secondary),
        MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

/// Mapeo físico (posición en el teclado) de `KeyCode` a `Key` de egui, como
/// hace el resto del motor con las teclas de juego.
fn map_key_code(code: KeyCode) -> Option<egui::Key> {
    use egui::Key;
    Some(match code {
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::Escape => Key::Escape,
        KeyCode::Tab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Enter => Key::Enter,
        KeyCode::Space => Key::Space,
        KeyCode::Insert => Key::Insert,
        KeyCode::Delete => Key::Delete,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyB => Key::B,
        KeyCode::KeyC => Key::C,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyE => Key::E,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyG => Key::G,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyI => Key::I,
        KeyCode::KeyJ => Key::J,
        KeyCode::KeyK => Key::K,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyM => Key::M,
        KeyCode::KeyN => Key::N,
        KeyCode::KeyO => Key::O,
        KeyCode::KeyP => Key::P,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyR => Key::R,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyT => Key::T,
        KeyCode::KeyU => Key::U,
        KeyCode::KeyV => Key::V,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyX => Key::X,
        KeyCode::KeyY => Key::Y,
        KeyCode::KeyZ => Key::Z,
        KeyCode::Digit0 | KeyCode::Numpad0 => Key::Num0,
        KeyCode::Digit1 | KeyCode::Numpad1 => Key::Num1,
        KeyCode::Digit2 | KeyCode::Numpad2 => Key::Num2,
        KeyCode::Digit3 | KeyCode::Numpad3 => Key::Num3,
        KeyCode::Digit4 | KeyCode::Numpad4 => Key::Num4,
        KeyCode::Digit5 | KeyCode::Numpad5 => Key::Num5,
        KeyCode::Digit6 | KeyCode::Numpad6 => Key::Num6,
        KeyCode::Digit7 | KeyCode::Numpad7 => Key::Num7,
        KeyCode::Digit8 | KeyCode::Numpad8 => Key::Num8,
        KeyCode::Digit9 | KeyCode::Numpad9 => Key::Num9,
        KeyCode::F1 => Key::F1,
        KeyCode::F2 => Key::F2,
        KeyCode::F3 => Key::F3,
        KeyCode::F4 => Key::F4,
        KeyCode::F5 => Key::F5,
        KeyCode::F6 => Key::F6,
        KeyCode::F7 => Key::F7,
        KeyCode::F8 => Key::F8,
        KeyCode::F9 => Key::F9,
        KeyCode::F10 => Key::F10,
        KeyCode::F11 => Key::F11,
        KeyCode::F12 => Key::F12,
        KeyCode::Minus => Key::Minus,
        KeyCode::Equal => Key::Equals,
        KeyCode::BracketLeft => Key::OpenBracket,
        KeyCode::BracketRight => Key::CloseBracket,
        KeyCode::Semicolon => Key::Semicolon,
        KeyCode::Quote => Key::Quote,
        KeyCode::Backslash => Key::Backslash,
        KeyCode::Comma => Key::Comma,
        KeyCode::Period => Key::Period,
        KeyCode::Slash => Key::Slash,
        KeyCode::Backquote => Key::Backtick,
        _ => return None,
    })
}

pub fn winit_cursor_icon(icon: egui::CursorIcon) -> winit::window::CursorIcon {
    use egui::CursorIcon as E;
    use winit::window::CursorIcon as W;
    match icon {
        E::Default | E::None => W::Default,
        E::ContextMenu => W::ContextMenu,
        E::Help => W::Help,
        E::PointingHand => W::Pointer,
        E::Progress => W::Progress,
        E::Wait => W::Wait,
        E::Cell => W::Cell,
        E::Crosshair => W::Crosshair,
        E::Text => W::Text,
        E::VerticalText => W::VerticalText,
        E::Alias => W::Alias,
        E::Copy => W::Copy,
        E::Move => W::Move,
        E::NoDrop => W::NoDrop,
        E::NotAllowed => W::NotAllowed,
        E::Grab => W::Grab,
        E::Grabbing => W::Grabbing,
        E::AllScroll => W::AllScroll,
        E::ResizeHorizontal | E::ResizeColumn => W::EwResize,
        E::ResizeVertical | E::ResizeRow => W::NsResize,
        E::ResizeNeSw => W::NeswResize,
        E::ResizeNwSe => W::NwseResize,
        E::ResizeEast => W::EResize,
        E::ResizeNorth => W::NResize,
        E::ResizeNorthEast => W::NeResize,
        E::ResizeNorthWest => W::NwResize,
        E::ResizeSouth => W::SResize,
        E::ResizeSouthEast => W::SeResize,
        E::ResizeSouthWest => W::SwResize,
        E::ResizeWest => W::WResize,
        E::ZoomIn => W::ZoomIn,
        E::ZoomOut => W::ZoomOut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_covers_menu_and_typing_keys() {
        assert_eq!(map_key_code(KeyCode::Enter), Some(egui::Key::Enter));
        assert_eq!(map_key_code(KeyCode::Escape), Some(egui::Key::Escape));
        assert_eq!(map_key_code(KeyCode::ArrowDown), Some(egui::Key::ArrowDown));
        assert_eq!(map_key_code(KeyCode::KeyA), Some(egui::Key::A));
        assert_eq!(map_key_code(KeyCode::KeyV), Some(egui::Key::V));
        assert_eq!(map_key_code(KeyCode::KeyC), Some(egui::Key::C));
        assert_eq!(map_key_code(KeyCode::Digit3), Some(egui::Key::Num3));
        assert_eq!(map_key_code(KeyCode::F5), Some(egui::Key::F5));
        assert_eq!(map_key_code(KeyCode::Space), Some(egui::Key::Space));
        assert_eq!(map_key_code(KeyCode::AltLeft), None);
    }

    #[test]
    fn a_tap_presses_releases_and_leaves() {
        use winit::event::TouchPhase;
        let events =
            |phase| touch_pointer_events(phase, egui::pos2(1.0, 2.0), Modifiers::default());
        assert!(matches!(
            events(TouchPhase::Started)[..],
            [_, Event::PointerButton { pressed: true, .. }]
        ));
        assert!(matches!(
            events(TouchPhase::Ended)[..],
            [
                Event::PointerButton { pressed: false, .. },
                Event::PointerGone
            ]
        ));
    }

    #[test]
    fn ctrl_v_is_the_only_paste_gesture() {
        let v = PhysicalKey::Code(KeyCode::KeyV);
        let with = |modifiers: Modifiers| EguiHudInput {
            modifiers,
            clipboard_fallback: "pegado".to_string(),
            ..EguiHudInput::default()
        };

        // Sin Ctrl/Cmd no hay pegado (el texto tecleado va por Event::Text).
        assert_eq!(with(Modifiers::default()).paste_text_for(true, v), None);
        let ctrl = || Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::default()
        };
        // Soltar la tecla tampoco pega.
        assert_eq!(with(ctrl()).paste_text_for(false, v), None);
        // Ctrl+otra tecla tampoco (copiar/cortar los resuelve el TextEdit).
        assert_eq!(
            with(ctrl()).paste_text_for(true, PhysicalKey::Code(KeyCode::KeyC)),
            None
        );
        // Ctrl+V pulsado: hay texto que pegar (SO o respaldo interno).
        let pasted = with(ctrl()).paste_text_for(true, v);
        assert!(pasted.is_some_and(|text| !text.is_empty()));
    }
}
