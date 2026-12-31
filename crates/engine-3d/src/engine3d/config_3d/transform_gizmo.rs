//! Modo del gizmo de transformación en el viewport (traslación / rotación).
//!
//! La rotación es mantenida: R pulsada cambia a los anillos de rotación y al
//! soltarla se vuelve a las flechas de traslación. Si R se suelta mientras se
//! arrastra un anillo, el arrastre termina limpio y el modo vuelve al soltar
//! el ratón.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransformGizmoMode {
    #[default]
    Translate,
    Rotate,
}

/// Estado de mantener-R del gizmo. Lógica pura y testeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransformGizmoState {
    mode: TransformGizmoMode,
    rotate_held: bool,
}

impl TransformGizmoState {
    pub fn mode(&self) -> TransformGizmoMode {
        self.mode
    }

    pub fn rotate_held(&self) -> bool {
        self.rotate_held
    }

    /// Pulsación inicial de R (no repetida por el teclado).
    pub fn press_rotate(&mut self) -> bool {
        self.rotate_held = true;
        self.set_mode(TransformGizmoMode::Rotate)
    }

    /// Soltar R: vuelve a traslación salvo que un arrastre de rotación siga
    /// activo; en ese caso el arrastre conserva el modo hasta soltar el ratón.
    pub fn release_rotate(&mut self, rotating_drag_active: bool) -> bool {
        if !self.rotate_held {
            return false;
        }
        self.rotate_held = false;
        let mode = if rotating_drag_active {
            TransformGizmoMode::Rotate
        } else {
            TransformGizmoMode::Translate
        };
        self.set_mode(mode)
    }

    /// Termina el arrastre de rotación: si R ya no está pulsada, vuelve a las
    /// flechas de traslación.
    pub fn rotation_drag_finished(&mut self) -> bool {
        if self.rotate_held {
            false
        } else {
            self.set_mode(TransformGizmoMode::Translate)
        }
    }

    /// Pierde el foco, entra en Play, se abre una modal o cambia de herramienta:
    /// nunca dejar el gizmo atascado en rotación.
    pub fn reset(&mut self) -> bool {
        self.rotate_held = false;
        self.set_mode(TransformGizmoMode::Translate)
    }

    fn set_mode(&mut self, mode: TransformGizmoMode) -> bool {
        if self.mode == mode {
            return false;
        }
        self.mode = mode;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_r_shows_rotation_and_releasing_returns_to_translate() {
        let mut state = TransformGizmoState::default();
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
        assert!(state.press_rotate());
        assert_eq!(state.mode(), TransformGizmoMode::Rotate);
        assert!(state.rotate_held());
        assert!(state.release_rotate(false));
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
        assert!(!state.rotate_held());
    }

    #[test]
    fn repeated_keydown_does_not_toggle_back() {
        let mut state = TransformGizmoState::default();
        assert!(state.press_rotate());
        assert!(!state.press_rotate());
        assert!(!state.press_rotate());
        assert_eq!(state.mode(), TransformGizmoMode::Rotate);
    }

    #[test]
    fn releasing_r_during_a_ring_drag_keeps_rotation_until_mouse_release() {
        let mut state = TransformGizmoState::default();
        state.press_rotate();
        assert!(!state.release_rotate(true));
        assert_eq!(state.mode(), TransformGizmoMode::Rotate);
        assert!(state.rotation_drag_finished());
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
    }

    #[test]
    fn pressing_r_again_before_mouse_release_keeps_rotation_after_drag() {
        let mut state = TransformGizmoState::default();
        state.press_rotate();
        state.release_rotate(true);
        state.press_rotate();
        assert!(!state.rotation_drag_finished());
        assert_eq!(state.mode(), TransformGizmoMode::Rotate);
        assert!(state.release_rotate(false));
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
    }

    #[test]
    fn reset_clears_hold_and_drag_so_it_never_sticks_in_rotate() {
        let mut state = TransformGizmoState::default();
        state.press_rotate();
        assert!(state.reset());
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
        assert!(!state.rotate_held());
        state.release_rotate(true);
        state.press_rotate();
        assert!(state.reset());
        assert!(!state.rotation_drag_finished());
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
    }

    #[test]
    fn releasing_without_press_does_not_change_translate() {
        let mut state = TransformGizmoState::default();
        assert!(!state.release_rotate(false));
        assert!(!state.release_rotate(true));
        assert_eq!(state.mode(), TransformGizmoMode::Translate);
        assert!(!state.rotation_drag_finished());
    }
}
