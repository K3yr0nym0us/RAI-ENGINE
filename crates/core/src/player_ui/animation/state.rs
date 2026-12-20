use super::super::hud_layers::HudLayerKind;
use super::eval::animation_transform;
use super::types::{
    HudAnimationConfig, HudAnimationTransform, animation_config_runs, sanitized_delay,
};

/// Fase runtime de visibilidad/animación de un elemento HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HudAnimationPhase {
    /// No visible (el elemento no se dibuja).
    #[default]
    Hidden,
    /// Reproduciendo la animación de entrada; visible mientras dura.
    Entering,
    /// Visible estable (animación de entrada terminada o inexistente).
    Shown,
    /// Reproduciendo la animación de salida; se sigue dibujando hasta terminar.
    Exiting,
}

/// Estado runtime de la animación entrada/salida de un elemento.
///
/// La lógica es pura: los motores solo aportan `desired_visible` (si el
/// elemento debe estar visible este frame según pantalla activa y `visible`
/// persistido) y el `dt` del frame. `elapsed` es el tiempo desde el inicio de
/// la animación en curso.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HudElementAnimState {
    pub phase: HudAnimationPhase,
    pub elapsed: f32,
}

impl HudElementAnimState {
    /// `true` mientras el elemento debe pintarse (incluye saliendo).
    pub fn is_drawn(self) -> bool {
        self.phase != HudAnimationPhase::Hidden
    }

    /// `true` si hay una animación en curso (entrada o salida).
    pub fn is_animating(self) -> bool {
        matches!(
            self.phase,
            HudAnimationPhase::Entering | HudAnimationPhase::Exiting
        )
    }

    /// `true` si el elemento puede recibir interacción (visible y no saliendo).
    pub fn is_interactive(self) -> bool {
        matches!(
            self.phase,
            HudAnimationPhase::Entering | HudAnimationPhase::Shown
        )
    }

    fn start_enter(&mut self, enter: HudAnimationConfig) {
        self.elapsed = 0.0;
        self.phase = if animation_config_runs(enter) {
            HudAnimationPhase::Entering
        } else {
            HudAnimationPhase::Shown
        };
    }

    fn start_exit(&mut self, exit: HudAnimationConfig) {
        self.elapsed = 0.0;
        self.phase = if animation_config_runs(exit) {
            HudAnimationPhase::Exiting
        } else {
            HudAnimationPhase::Hidden
        };
    }

    /// Avanza la máquina de estados un frame.
    ///
    /// - Nace `Hidden`; con `desired_visible` pasa a `Entering` (si hay
    ///   animación de entrada válida) o directamente a `Shown`.
    /// - Al dejar de querer verse (`!desired_visible`) pasa a `Exiting` (si hay
    ///   animación de salida válida) o directamente a `Hidden`; sin animación
    ///   de salida nunca se queda bloqueado.
    /// - La salida siempre termina (una sola pasada, aunque `looping` esté
    ///   activo en su configuración) y oculta el elemento al completar
    ///   `delay + duration`.
    /// - La entrada con `looping` se queda en `Entering` (animación continua)
    ///   hasta que deje de querer verse.
    pub fn advance(
        &mut self,
        desired_visible: bool,
        enter: HudAnimationConfig,
        exit: HudAnimationConfig,
        dt: f32,
    ) {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        match self.phase {
            HudAnimationPhase::Hidden => {
                if desired_visible {
                    self.start_enter(enter);
                }
            }
            HudAnimationPhase::Shown => {
                if !desired_visible {
                    self.start_exit(exit);
                }
            }
            HudAnimationPhase::Entering => {
                if !desired_visible {
                    self.start_exit(exit);
                } else {
                    self.elapsed += dt;
                    if !enter.looping {
                        let end = sanitized_delay(enter.delay) + enter.duration.max(0.0);
                        if self.elapsed >= end {
                            self.phase = HudAnimationPhase::Shown;
                            self.elapsed = 0.0;
                        }
                    }
                }
            }
            HudAnimationPhase::Exiting => {
                if desired_visible {
                    self.start_enter(enter);
                } else {
                    self.elapsed += dt;
                    let end = sanitized_delay(exit.delay) + exit.duration.max(0.0);
                    if self.elapsed >= end {
                        self.phase = HudAnimationPhase::Hidden;
                        self.elapsed = 0.0;
                    }
                }
            }
        }
    }

    /// Transformación a aplicar al elemento en su fase actual.
    ///
    /// `Hidden`/`Shown` son identidad. La salida se evalúa siempre una sola
    /// vez (`looping` ignorado) para que el elemento pueda ocultarse al
    /// completar la animación.
    pub fn transform(
        self,
        enter: HudAnimationConfig,
        exit: HudAnimationConfig,
    ) -> HudAnimationTransform {
        match self.phase {
            HudAnimationPhase::Hidden | HudAnimationPhase::Shown => HudAnimationTransform::IDENTITY,
            HudAnimationPhase::Entering => animation_transform(enter, self.elapsed),
            HudAnimationPhase::Exiting => animation_transform(
                HudAnimationConfig {
                    looping: false,
                    ..exit
                },
                self.elapsed,
            ),
        }
    }
}

/// Clave runtime de la animación de un elemento de una pantalla concreta.
pub type HudAnimationKey = (String, HudLayerKind, u32);

/// Estados runtime por elemento (`screen_key`, tipo, id).
pub type HudAnimationStates = std::collections::HashMap<HudAnimationKey, HudElementAnimState>;

/// Avanza un elemento del mapa runtime durante el barrido de un frame.
///
/// Si el elemento no está activo (`desired_visible=false`) y aún no tenía
/// estado, no se crea entrada. `visited` acumula las claves vistas en el
/// modelo para que el barrido final pueda descartar las de elementos
/// borrados/ocultos.
#[allow(clippy::too_many_arguments)]
pub fn advance_hud_element_animation(
    states: &mut HudAnimationStates,
    visited: &mut std::collections::HashSet<HudAnimationKey>,
    key: HudAnimationKey,
    desired_visible: bool,
    enter: HudAnimationConfig,
    exit: HudAnimationConfig,
    dt: f32,
) {
    if !desired_visible && !states.contains_key(&key) {
        return;
    }
    let state = states.entry(key.clone()).or_default();
    state.advance(desired_visible, enter, exit, dt);
    visited.insert(key);
}

/// Cierra el barrido: conserva solo estados visitados y dibujables (oculta y
/// elimina los que terminaron la salida o cuyos elementos ya no existen) y
/// devuelve `true` si queda alguna animación en curso.
pub fn finish_hud_animation_pass(
    states: &mut HudAnimationStates,
    visited: &std::collections::HashSet<HudAnimationKey>,
) -> bool {
    states.retain(|key, state| visited.contains(key) && state.is_drawn());
    states.values().any(|state| state.is_animating())
}
