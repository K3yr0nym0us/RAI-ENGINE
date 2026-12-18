//! Animaciones básicas de elementos HUD (botón, objeto, imagen y texto).
//!
//! Evaluador puro: dado el tiempo `t` (segundos desde el inicio de la
//! animación en play/preview) devuelve alfa, offset en px de referencia
//! 1080 y escala. Los motores aplican el resultado sobre el rect/colores
//! del elemento (ver `animation_transform`); aquí no hay estado ni reloj.

use serde::{Deserialize, Serialize};

use super::config::UiHudRect;
use super::hud_layers::HudLayerKind;

/// Animación asignable a un elemento HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudElementAnimation {
    /// Sin animación (identidad siempre).
    #[default]
    None,
    /// Alfa 0 → 1.
    FadeIn,
    /// Alfa 1 → 0.
    FadeOut,
    /// Entra desde abajo: offset_y +48px → 0 con alfa 0 → 1 suave.
    SlideInFromBottom,
    /// Escala 0.6 → 1 con alfa 0 → 1 suave.
    ScaleIn,
    /// Pulso senoidal suave de escala/alfa (un ciclo por duración).
    Pulse,
    /// Flotación senoidal ±8px en Y (un ciclo por duración).
    Float,
}

impl HudElementAnimation {
    /// Catálogo completo (None + las 6 animaciones), en orden de UI.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::FadeIn,
        Self::FadeOut,
        Self::SlideInFromBottom,
        Self::ScaleIn,
        Self::Pulse,
        Self::Float,
    ];

    /// Clave estable (`snake_case`) para JSON/snapshots y para la UI.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::FadeIn => "fade_in",
            Self::FadeOut => "fade_out",
            Self::SlideInFromBottom => "slide_in_from_bottom",
            Self::ScaleIn => "scale_in",
            Self::Pulse => "pulse",
            Self::Float => "float",
        }
    }

    /// Parsea una clave de [`Self::as_str`]; `None` si no existe.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "fade_in" | "fadein" => Some(Self::FadeIn),
            "fade_out" | "fadeout" => Some(Self::FadeOut),
            "slide_in_from_bottom" | "slideinfrombottom" => Some(Self::SlideInFromBottom),
            "scale_in" | "scalein" => Some(Self::ScaleIn),
            "pulse" => Some(Self::Pulse),
            "float" => Some(Self::Float),
            _ => None,
        }
    }

    /// `true` si la animación no es identidad (con duración válida).
    pub fn is_animated(self) -> bool {
        self != Self::None
    }
}

/// Duración por defecto de una animación nueva (segundos).
pub const DEFAULT_ANIMATION_DURATION: f32 = 0.6;
/// Retraso por defecto (segundos).
pub const DEFAULT_ANIMATION_DELAY: f32 = 0.0;
/// Rango editable de duración (segundos).
pub const ANIMATION_DURATION_RANGE: (f32, f32) = (0.05, 10.0);
/// Rango editable de retraso (segundos).
pub const ANIMATION_DELAY_RANGE: (f32, f32) = (0.0, 10.0);

fn default_animation_duration() -> f32 {
    DEFAULT_ANIMATION_DURATION
}

/// Bloque serializable de las animaciones de un elemento (entrada + salida).
///
/// El campo histórico `animation` (con `animation_duration`/`animation_delay`/
/// `animation_loop`) es ahora la animación de **entrada**; los campos `exit_*`
/// forman la animación de **salida**. Los saves anteriores sin `exit_*`
/// deserializan como `None`/valores por defecto (sin animación de salida).
///
/// Se incrusta con `#[serde(flatten)]` en snapshots y listas para conservar
/// exactamente el JSON plano previo y añadir solo los campos nuevos.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HudElementAnimationFields {
    /// Animación de entrada (al mostrarse el elemento).
    #[serde(default)]
    pub animation: HudElementAnimation,
    #[serde(default = "default_animation_duration")]
    pub animation_duration: f32,
    #[serde(default)]
    pub animation_delay: f32,
    #[serde(default)]
    pub animation_loop: bool,
    /// Animación de salida (al ocultarse/desaparecer el elemento).
    #[serde(default)]
    pub exit_animation: HudElementAnimation,
    #[serde(default = "default_animation_duration")]
    pub exit_animation_duration: f32,
    #[serde(default)]
    pub exit_animation_delay: f32,
    #[serde(default)]
    pub exit_animation_loop: bool,
}

impl Default for HudElementAnimationFields {
    fn default() -> Self {
        Self {
            animation: HudElementAnimation::None,
            animation_duration: DEFAULT_ANIMATION_DURATION,
            animation_delay: DEFAULT_ANIMATION_DELAY,
            animation_loop: false,
            exit_animation: HudElementAnimation::None,
            exit_animation_duration: DEFAULT_ANIMATION_DURATION,
            exit_animation_delay: DEFAULT_ANIMATION_DELAY,
            exit_animation_loop: false,
        }
    }
}

impl HudElementAnimationFields {
    pub fn enter_config(self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.animation,
            duration: self.animation_duration,
            delay: self.animation_delay,
            looping: self.animation_loop,
        }
    }

    pub fn exit_config(self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.exit_animation,
            duration: self.exit_animation_duration,
            delay: self.exit_animation_delay,
            looping: self.exit_animation_loop,
        }
    }
}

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

/// `true` si la configuración produce una animación real (no `None` y
/// duración finita positiva).
pub fn animation_config_runs(cfg: HudAnimationConfig) -> bool {
    cfg.animation.is_animated() && cfg.duration.is_finite() && cfg.duration > 0.0
}

fn sanitized_delay(delay: f32) -> f32 {
    if delay.is_finite() && delay > 0.0 {
        delay
    } else {
        0.0
    }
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

/// Configuración de animación de un elemento (los 4 campos persistidos).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudAnimationConfig {
    pub animation: HudElementAnimation,
    pub duration: f32,
    pub delay: f32,
    pub looping: bool,
}

impl Default for HudAnimationConfig {
    fn default() -> Self {
        Self {
            animation: HudElementAnimation::None,
            duration: DEFAULT_ANIMATION_DURATION,
            delay: DEFAULT_ANIMATION_DELAY,
            looping: false,
        }
    }
}

impl HudAnimationConfig {
    /// Config normalizada a los rangos editables (para snapshots/import).
    pub fn clamped(self) -> Self {
        Self {
            duration: if self.duration.is_finite() {
                self.duration
                    .clamp(ANIMATION_DURATION_RANGE.0, ANIMATION_DURATION_RANGE.1)
            } else {
                DEFAULT_ANIMATION_DURATION
            },
            delay: if self.delay.is_finite() {
                self.delay
                    .clamp(ANIMATION_DELAY_RANGE.0, ANIMATION_DELAY_RANGE.1)
            } else {
                DEFAULT_ANIMATION_DELAY
            },
            ..self
        }
    }
}

/// Resultado del evaluador en un instante: multiplicadores/desplazamiento
/// a aplicar sobre el rect y los colores del elemento.
///
/// `offset_y_px` positivo = hacia abajo en pantalla (por eso
/// `SlideInFromBottom` empieza en +48); al convertir a NDC (Y hacia
/// arriba) el motor resta. `offset_x_px` positivo = a la derecha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudAnimationTransform {
    /// Multiplicador de alfa (0..=1).
    pub alpha: f32,
    /// Desplazamiento horizontal en px de referencia 1080.
    pub offset_x_px: f32,
    /// Desplazamiento vertical en px de referencia 1080 (+ = abajo).
    pub offset_y_px: f32,
    /// Multiplicador de tamaño sobre el centro.
    pub scale: f32,
}

impl HudAnimationTransform {
    /// Identidad: alfa 1, sin offset, escala 1.
    pub const IDENTITY: Self = Self {
        alpha: 1.0,
        offset_x_px: 0.0,
        offset_y_px: 0.0,
        scale: 1.0,
    };

    /// `true` si difiere de la identidad (salvo tolerancia de coma flotante).
    pub fn is_identity(self) -> bool {
        (self.alpha - 1.0).abs() < 1e-6
            && self.offset_x_px.abs() < 1e-6
            && self.offset_y_px.abs() < 1e-6
            && (self.scale - 1.0).abs() < 1e-6
    }
}

/// Aplica la transformación de animación a un rect HUD **en espacio
/// autorado** (NDC): offset en px de referencia 1080 y escala sobre el centro.
/// `+offset_y_px` del evaluador es hacia abajo en pantalla ⇒ se resta en NDC.
pub fn hud_rect_with_transform(rect: UiHudRect, tr: HudAnimationTransform) -> UiHudRect {
    if tr.is_identity() {
        return rect;
    }
    let k = 2.0 / super::config::HUD_REFERENCE_HEIGHT_PX;
    UiHudRect {
        center_x: rect.center_x + tr.offset_x_px * k,
        center_y: rect.center_y - tr.offset_y_px * k,
        width: rect.width * tr.scale.max(0.0),
        height: rect.height * tr.scale.max(0.0),
    }
}

/// Aplica la transformación de animación a los vértices de un objeto HUD en
/// espacio autorado: escala sobre el centro del bbox + offset en px 1080.
/// `+offset_y_px` es hacia abajo ⇒ se resta en NDC.
pub fn hud_vertices_with_transform(vertices: &mut [[f32; 2]], tr: HudAnimationTransform) {
    if tr.is_identity() || vertices.is_empty() {
        return;
    }
    let [mut min_x, mut min_y] = vertices[0];
    let [mut max_x, mut max_y] = vertices[0];
    for v in vertices.iter() {
        min_x = min_x.min(v[0]);
        min_y = min_y.min(v[1]);
        max_x = max_x.max(v[0]);
        max_y = max_y.max(v[1]);
    }
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let k = 2.0 / super::config::HUD_REFERENCE_HEIGHT_PX;
    let dx = tr.offset_x_px * k;
    let dy = -tr.offset_y_px * k;
    for v in vertices.iter_mut() {
        *v = [
            cx + (v[0] - cx) * tr.scale + dx,
            cy + (v[1] - cy) * tr.scale + dy,
        ];
    }
}

/// Easing interno suave (smoothstep): 0 en 0, 1 en 1, tangente nula fuera.
fn smoothstep(phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// Evalúa la animación en el tiempo `t` (segundos desde su inicio).
///
/// Semántica:
/// - Antes de `delay` se mantiene el estado inicial (fase 0).
/// - Con `looping`, el tiempo local envuelve con `(t - delay) % duration`.
/// - Sin loop, la fase se clampea a 1 (queda en el estado final; en
///   `Pulse`/`Float` el final de ciclo es la identidad).
/// - Duración no positiva/no finita, `t` no finito o animación `None`
///   devuelven la identidad.
pub fn animation_transform(cfg: HudAnimationConfig, t: f32) -> HudAnimationTransform {
    if !cfg.animation.is_animated() || !cfg.duration.is_finite() || cfg.duration <= 0.0 {
        return HudAnimationTransform::IDENTITY;
    }
    if !t.is_finite() {
        return HudAnimationTransform::IDENTITY;
    }
    let delay = if cfg.delay.is_finite() && cfg.delay > 0.0 {
        cfg.delay
    } else {
        0.0
    };
    let local = (t - delay).max(0.0);
    let phase = if cfg.looping {
        (local % cfg.duration) / cfg.duration
    } else {
        (local / cfg.duration).clamp(0.0, 1.0)
    };
    let eased = smoothstep(phase);
    // En fase 1 el ciclo cierra exacto en identidad (evita el residuo de
    // `sin(2π)` en `f32`).
    let wave = if phase >= 1.0 {
        0.0
    } else {
        (phase * std::f32::consts::TAU).sin()
    };
    match cfg.animation {
        HudElementAnimation::None => HudAnimationTransform::IDENTITY,
        HudElementAnimation::FadeIn => HudAnimationTransform {
            alpha: eased,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::FadeOut => HudAnimationTransform {
            alpha: 1.0 - eased,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::SlideInFromBottom => HudAnimationTransform {
            alpha: eased,
            offset_y_px: 48.0 * (1.0 - eased),
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::ScaleIn => HudAnimationTransform {
            alpha: eased,
            scale: 0.6 + 0.4 * eased,
            ..HudAnimationTransform::IDENTITY
        },
        // Un ciclo senoidal completo por duración: escala ±8% y alfa
        // 1 → 0.8 → 1. Con loop=false el primer ciclo termina en identidad.
        HudElementAnimation::Pulse => HudAnimationTransform {
            alpha: if phase >= 1.0 {
                1.0
            } else {
                0.9 + 0.1 * (phase * std::f32::consts::TAU).cos()
            },
            scale: 1.0 + 0.08 * wave,
            ..HudAnimationTransform::IDENTITY
        },
        HudElementAnimation::Float => HudAnimationTransform {
            offset_y_px: 8.0 * wave,
            ..HudAnimationTransform::IDENTITY
        },
    }
}

macro_rules! impl_hud_element_animation_accessors {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl $ty {
                /// Configuración de la animación de **entrada** persistida.
                pub fn animation_config(&self) -> HudAnimationConfig {
                    HudAnimationConfig {
                        animation: self.animation,
                        duration: self.animation_duration,
                        delay: self.animation_delay,
                        looping: self.animation_loop,
                    }
                }

                /// Configuración de la animación de **salida** persistida.
                pub fn exit_animation_config(&self) -> HudAnimationConfig {
                    HudAnimationConfig {
                        animation: self.exit_animation,
                        duration: self.exit_animation_duration,
                        delay: self.exit_animation_delay,
                        looping: self.exit_animation_loop,
                    }
                }

                /// Bloque serializable con ambas animaciones (entrada + salida).
                pub fn animation_fields(&self) -> HudElementAnimationFields {
                    HudElementAnimationFields {
                        animation: self.animation,
                        animation_duration: self.animation_duration,
                        animation_delay: self.animation_delay,
                        animation_loop: self.animation_loop,
                        exit_animation: self.exit_animation,
                        exit_animation_duration: self.exit_animation_duration,
                        exit_animation_delay: self.exit_animation_delay,
                        exit_animation_loop: self.exit_animation_loop,
                    }
                }

                /// Escribe ambas animaciones desde un bloque persistido.
                pub fn apply_animation_fields(&mut self, fields: HudElementAnimationFields) {
                    self.animation = fields.animation;
                    self.animation_duration = fields.animation_duration;
                    self.animation_delay = fields.animation_delay;
                    self.animation_loop = fields.animation_loop;
                    self.exit_animation = fields.exit_animation;
                    self.exit_animation_duration = fields.exit_animation_duration;
                    self.exit_animation_delay = fields.exit_animation_delay;
                    self.exit_animation_loop = fields.exit_animation_loop;
                }
            }
        )+
    };
}

impl_hud_element_animation_accessors!(
    super::config::PlayerUiTextBox,
    super::config::PlayerUiButton,
    super::config::PlayerUiImage,
    super::config::PlayerUiObject,
    super::config::PlayerUiTextInput,
    super::config::PlayerUiRange,
    super::config::PlayerUiSelect,
    super::config::PlayerUiRadioGroup,
    super::config::PlayerUiLifeBar,
);

/// Clave runtime de la animación de un elemento de una pantalla concreta.
pub type HudAnimationKey = (String, HudLayerKind, u32);

/// Estados runtime por elemento (`screen_key`, tipo, id).
pub type HudAnimationStates = std::collections::HashMap<HudAnimationKey, HudElementAnimState>;

/// Dirección de una animación de elemento HUD (entrada o salida).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudAnimationDirection {
    Enter,
    Exit,
}

impl HudAnimationDirection {
    /// Parsea `"enter"` / `"exit"` (claves IPC del preview del editor).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "enter" => Some(Self::Enter),
            "exit" => Some(Self::Exit),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enter => "enter",
            Self::Exit => "exit",
        }
    }
}

/// Preview puntual de una animación de entrada o salida en modo edición.
///
/// Se ejecuta una sola vez (ignora `looping`) y al completar `delay +
/// duration` deja de existir: el motor vuelve a mostrar el elemento estable
/// en identidad, sin tocar su visibilidad persistida ni la máquina de estados
/// de play. Solo puede haber un preview activo a la vez en el motor.
#[derive(Debug, Clone, PartialEq)]
pub struct HudEditAnimationPreview {
    pub key: HudAnimationKey,
    pub direction: HudAnimationDirection,
    pub elapsed: f32,
    pub enter: HudAnimationConfig,
    pub exit: HudAnimationConfig,
}

impl HudEditAnimationPreview {
    /// Crea un preview si la animación elegida es válida (no `None` y con
    /// duración finita positiva). `None` si no hay nada que reproducir.
    pub fn new(
        key: HudAnimationKey,
        direction: HudAnimationDirection,
        enter: HudAnimationConfig,
        exit: HudAnimationConfig,
    ) -> Option<Self> {
        let chosen = match direction {
            HudAnimationDirection::Enter => enter,
            HudAnimationDirection::Exit => exit,
        };
        if !animation_config_runs(chosen) {
            return None;
        }
        Some(Self {
            key,
            direction,
            elapsed: 0.0,
            enter,
            exit,
        })
    }

    fn chosen_config(&self) -> HudAnimationConfig {
        match self.direction {
            HudAnimationDirection::Enter => self.enter,
            HudAnimationDirection::Exit => self.exit,
        }
    }

    /// `true` mientras el preview sigue en curso; al llegar a `delay +
    /// duration` devuelve `false` (el llamante debe descartarlo).
    pub fn advance(&mut self, dt: f32) -> bool {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        self.elapsed += dt;
        let cfg = self.chosen_config();
        let end = sanitized_delay(cfg.delay) + cfg.duration.max(0.0);
        self.elapsed < end
    }

    /// Transformación de preview: siempre un solo pase (sin bucle), tanto
    /// para entrada como para salida.
    pub fn transform(&self) -> HudAnimationTransform {
        animation_transform(
            HudAnimationConfig {
                looping: false,
                ..self.chosen_config()
            },
            self.elapsed,
        )
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(animation: HudElementAnimation) -> HudAnimationConfig {
        HudAnimationConfig {
            animation,
            duration: 1.0,
            delay: 0.0,
            looping: false,
        }
    }

    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "esperado {expected}, obtenido {actual}"
        );
    }

    #[test]
    fn none_and_zero_duration_are_identity() {
        for anim in HudElementAnimation::ALL {
            let zero = HudAnimationConfig {
                duration: 0.0,
                ..cfg(anim)
            };
            assert!(animation_transform(zero, 0.5).is_identity(), "{anim:?}");
            let negative = HudAnimationConfig {
                duration: -1.0,
                ..cfg(anim)
            };
            assert!(animation_transform(negative, 0.5).is_identity(), "{anim:?}");
        }
        assert!(animation_transform(cfg(HudElementAnimation::None), 0.5).is_identity());
    }

    #[test]
    fn fade_in_out_endpoints_and_midpoint() {
        let fade_in = cfg(HudElementAnimation::FadeIn);
        close(animation_transform(fade_in, 0.0).alpha, 0.0);
        close(animation_transform(fade_in, 0.5).alpha, 0.5);
        close(animation_transform(fade_in, 1.0).alpha, 1.0);
        close(animation_transform(fade_in, 2.0).alpha, 1.0);

        let fade_out = cfg(HudElementAnimation::FadeOut);
        close(animation_transform(fade_out, 0.0).alpha, 1.0);
        close(animation_transform(fade_out, 0.5).alpha, 0.5);
        close(animation_transform(fade_out, 1.0).alpha, 0.0);
        close(animation_transform(fade_out, 2.0).alpha, 0.0);
    }

    #[test]
    fn slide_and_scale_midpoints() {
        let slide = cfg(HudElementAnimation::SlideInFromBottom);
        let start = animation_transform(slide, 0.0);
        close(start.offset_y_px, 48.0);
        close(start.alpha, 0.0);
        let mid = animation_transform(slide, 0.5);
        close(mid.offset_y_px, 24.0);
        close(mid.alpha, 0.5);
        let end = animation_transform(slide, 1.0);
        close(end.offset_y_px, 0.0);
        close(end.alpha, 1.0);

        let scale = cfg(HudElementAnimation::ScaleIn);
        close(animation_transform(scale, 0.0).scale, 0.6);
        close(animation_transform(scale, 0.5).scale, 0.8);
        close(animation_transform(scale, 1.0).scale, 1.0);
        close(animation_transform(scale, 0.5).alpha, 0.5);
    }

    #[test]
    fn delay_freezes_the_initial_state() {
        let delayed = HudAnimationConfig {
            delay: 0.5,
            ..cfg(HudElementAnimation::FadeIn)
        };
        close(animation_transform(delayed, 0.0).alpha, 0.0);
        close(animation_transform(delayed, 0.5).alpha, 0.0);
        close(animation_transform(delayed, 1.0).alpha, 0.5);
        close(animation_transform(delayed, 1.5).alpha, 1.0);
    }

    #[test]
    fn loop_wraps_the_phase() {
        let looping = HudAnimationConfig {
            delay: 0.5,
            looping: true,
            ..cfg(HudElementAnimation::FadeIn)
        };
        // t = delay + duración + mitad → mitad del segundo ciclo.
        close(animation_transform(looping, 2.0).alpha, 0.5);
        close(animation_transform(looping, 1.5).alpha, 0.0);
        let once = cfg(HudElementAnimation::FadeIn);
        close(animation_transform(once, 2.0).alpha, 1.0);
    }

    #[test]
    fn pulse_and_float_are_periodic() {
        let pulse = cfg(HudElementAnimation::Pulse);
        close(animation_transform(pulse, 0.0).scale, 1.0);
        close(animation_transform(pulse, 0.0).alpha, 1.0);
        close(animation_transform(pulse, 0.25).scale, 1.08);
        close(animation_transform(pulse, 0.5).alpha, 0.8);
        close(animation_transform(pulse, 0.5).scale, 1.0);
        assert!(animation_transform(pulse, 1.0).is_identity());

        let float = cfg(HudElementAnimation::Float);
        close(animation_transform(float, 0.0).offset_y_px, 0.0);
        close(animation_transform(float, 0.25).offset_y_px, 8.0);
        close(animation_transform(float, 0.5).offset_y_px, 0.0);
        close(animation_transform(float, 0.75).offset_y_px, -8.0);
        assert!(animation_transform(float, 1.0).is_identity());

        let looping = HudAnimationConfig {
            looping: true,
            ..cfg(HudElementAnimation::Float)
        };
        close(animation_transform(looping, 1.25).offset_y_px, 8.0);
        close(animation_transform(looping, 2.75).offset_y_px, -8.0);
    }

    #[test]
    fn catalog_keys_roundtrip() {
        for anim in HudElementAnimation::ALL {
            assert_eq!(HudElementAnimation::parse(anim.as_str()), Some(anim));
        }
        assert_eq!(HudElementAnimation::ALL.len(), 7);
        assert_eq!(HudElementAnimation::parse("desconocida"), None);
    }

    #[test]
    fn clamped_config_respects_ranges() {
        let fixed = HudAnimationConfig {
            animation: HudElementAnimation::Pulse,
            duration: 100.0,
            delay: -3.0,
            looping: true,
        }
        .clamped();
        close(fixed.duration, ANIMATION_DURATION_RANGE.1);
        close(fixed.delay, ANIMATION_DELAY_RANGE.0);
        let nan = HudAnimationConfig {
            duration: f32::NAN,
            delay: f32::INFINITY,
            ..HudAnimationConfig::default()
        }
        .clamped();
        close(nan.duration, DEFAULT_ANIMATION_DURATION);
        close(nan.delay, DEFAULT_ANIMATION_DELAY);
    }

    fn enter_cfg(animation: HudElementAnimation, duration: f32) -> HudAnimationConfig {
        HudAnimationConfig {
            animation,
            duration,
            delay: 0.0,
            looping: false,
        }
    }

    fn exit_cfg(animation: HudElementAnimation, duration: f32) -> HudAnimationConfig {
        HudAnimationConfig {
            animation,
            duration,
            delay: 0.0,
            looping: false,
        }
    }

    #[test]
    fn state_enters_then_settles_and_exits_before_hiding() {
        let enter = enter_cfg(HudElementAnimation::FadeIn, 1.0);
        let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);
        let mut s = HudElementAnimState::default();
        assert_eq!(s.phase, HudAnimationPhase::Hidden);
        assert!(!s.is_drawn());

        s.advance(true, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Entering);
        assert!(s.is_drawn() && s.is_interactive());
        close(s.transform(enter, exit).alpha, 0.0);

        s.advance(true, enter, exit, 0.5);
        assert_eq!(s.phase, HudAnimationPhase::Entering);
        close(s.transform(enter, exit).alpha, 0.5);

        s.advance(true, enter, exit, 0.5);
        assert_eq!(s.phase, HudAnimationPhase::Shown);
        assert!(s.transform(enter, exit).is_identity());

        // Ocultar: la salida se dibuja hasta completar duración+retraso.
        s.advance(false, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Exiting);
        assert!(s.is_drawn() && !s.is_interactive());
        close(s.transform(enter, exit).alpha, 1.0);
        s.advance(false, enter, exit, 0.25);
        assert_eq!(s.phase, HudAnimationPhase::Exiting);
        close(s.transform(enter, exit).alpha, 0.5);
        s.advance(false, enter, exit, 0.25);
        assert_eq!(s.phase, HudAnimationPhase::Hidden);
        assert!(!s.is_drawn());
    }

    #[test]
    fn no_exit_animation_hides_immediately_without_blocking() {
        let enter = enter_cfg(HudElementAnimation::None, 1.0);
        let exit = exit_cfg(HudElementAnimation::None, 1.0);
        let mut s = HudElementAnimState::default();
        s.advance(true, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Shown);
        s.advance(false, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Hidden);
        assert!(!s.is_drawn());
        // Reaparecer vuelve a mostrarlo.
        s.advance(true, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Shown);
    }

    #[test]
    fn invalid_duration_or_none_skips_enter() {
        for cfg in [
            enter_cfg(HudElementAnimation::None, 1.0),
            enter_cfg(HudElementAnimation::FadeIn, 0.0),
            enter_cfg(HudElementAnimation::FadeIn, f32::NAN),
        ] {
            let mut s = HudElementAnimState::default();
            s.advance(true, cfg, HudAnimationConfig::default(), 0.016);
            assert_eq!(s.phase, HudAnimationPhase::Shown, "{cfg:?}");
        }
    }

    #[test]
    fn exit_animation_always_completes_even_if_loop_flag_set() {
        let enter = enter_cfg(HudElementAnimation::None, 1.0);
        let exit = HudAnimationConfig {
            looping: true,
            ..exit_cfg(HudElementAnimation::FadeOut, 0.5)
        };
        let mut s = HudElementAnimState {
            phase: HudAnimationPhase::Shown,
            elapsed: 0.0,
        };
        s.advance(false, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Exiting);
        // A mitad de la salida el loop se ignora: transform de un solo pase.
        s.advance(false, enter, exit, 0.25);
        close(s.transform(enter, exit).alpha, 0.5);
        s.advance(false, enter, exit, 0.25);
        assert_eq!(s.phase, HudAnimationPhase::Hidden);
    }

    #[test]
    fn exit_delay_keeps_initial_state_then_completes() {
        let enter = enter_cfg(HudElementAnimation::None, 1.0);
        let exit = HudAnimationConfig {
            delay: 0.5,
            ..exit_cfg(HudElementAnimation::FadeOut, 0.5)
        };
        let mut s = HudElementAnimState {
            phase: HudAnimationPhase::Shown,
            elapsed: 0.0,
        };
        s.advance(false, enter, exit, 0.0);
        close(s.transform(enter, exit).alpha, 1.0);
        s.advance(false, enter, exit, 0.5);
        assert_eq!(s.phase, HudAnimationPhase::Exiting);
        close(s.transform(enter, exit).alpha, 1.0);
        s.advance(false, enter, exit, 0.25);
        close(s.transform(enter, exit).alpha, 0.5);
        s.advance(false, enter, exit, 0.25);
        assert_eq!(s.phase, HudAnimationPhase::Hidden);
    }

    #[test]
    fn looping_enter_stays_animating_until_hidden_and_can_be_interrupted() {
        let enter = HudAnimationConfig {
            looping: true,
            ..enter_cfg(HudElementAnimation::Float, 1.0)
        };
        let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);
        let mut s = HudElementAnimState::default();
        s.advance(true, enter, exit, 0.0);
        for _ in 0..20 {
            s.advance(true, enter, exit, 0.1);
        }
        assert_eq!(s.phase, HudAnimationPhase::Entering);
        assert!(s.is_animating());
        // Interrumpir a mitad de entrada arranca la salida.
        s.advance(false, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Exiting);
        // Reaparecer durante la salida reinicia la entrada.
        s.advance(true, enter, exit, 0.0);
        assert_eq!(s.phase, HudAnimationPhase::Entering);
    }

    #[test]
    fn animation_fields_deserialize_legacy_single_animation_as_enter() {
        let legacy: HudElementAnimationFields = serde_json::from_value(serde_json::json!({
            "animation": "fade_in",
            "animation_duration": 1.2,
            "animation_delay": 0.2,
            "animation_loop": true
        }))
        .expect("legacy fields must deserialize");
        assert_eq!(legacy.animation, HudElementAnimation::FadeIn);
        close(legacy.animation_duration, 1.2);
        close(legacy.animation_delay, 0.2);
        assert!(legacy.animation_loop);
        assert_eq!(legacy.exit_animation, HudElementAnimation::None);
        close(legacy.exit_animation_duration, DEFAULT_ANIMATION_DURATION);

        let both: HudElementAnimationFields = serde_json::from_value(serde_json::json!({
            "animation": "slide_in_from_bottom",
            "exit_animation": "fade_out",
            "exit_animation_duration": 0.3
        }))
        .expect("enter/exit fields must deserialize");
        assert_eq!(both.animation, HudElementAnimation::SlideInFromBottom);
        assert_eq!(both.exit_animation, HudElementAnimation::FadeOut);
        close(both.exit_animation_duration, 0.3);
    }

    #[test]
    fn state_map_advances_new_and_exiting_elements_and_drops_hidden() {
        use std::collections::HashSet;
        let mut states = HudAnimationStates::new();
        let mut visited = HashSet::new();
        let key = ("player:main".to_string(), HudLayerKind::Button, 1);
        let enter = enter_cfg(HudElementAnimation::FadeIn, 0.5);
        let exit = exit_cfg(HudElementAnimation::FadeOut, 0.5);

        // No activo y sin estado: no se crea entrada.
        advance_hud_element_animation(
            &mut states,
            &mut visited,
            key.clone(),
            false,
            enter,
            exit,
            0.1,
        );
        assert!(states.is_empty());
        assert!(!finish_hud_animation_pass(&mut states, &visited));

        // Activo: nace Entrando; un elemento no visitado se descarta.
        visited.clear();
        advance_hud_element_animation(
            &mut states,
            &mut visited,
            key.clone(),
            true,
            enter,
            exit,
            0.0,
        );
        assert_eq!(states[&key].phase, HudAnimationPhase::Entering);
        assert!(finish_hud_animation_pass(&mut states, &visited));

        // Deja de estar activo: pasa a Saliendo y sigue dibujándose hasta
        // completar; al terminar se elimina del mapa.
        visited.clear();
        advance_hud_element_animation(
            &mut states,
            &mut visited,
            key.clone(),
            false,
            enter,
            exit,
            0.0,
        );
        assert_eq!(states[&key].phase, HudAnimationPhase::Exiting);
        assert_eq!(states[&key].transform(enter, exit).alpha, 1.0);
        assert!(finish_hud_animation_pass(&mut states, &visited));

        visited.clear();
        advance_hud_element_animation(
            &mut states,
            &mut visited,
            key.clone(),
            false,
            enter,
            exit,
            0.5,
        );
        assert!(!finish_hud_animation_pass(&mut states, &visited));
        assert!(!states.contains_key(&key));
    }

    #[test]
    fn edit_preview_runs_one_shot_and_expires_for_enter_and_exit() {
        let key = ("player:main".to_string(), HudLayerKind::Text, 7);
        let enter = HudAnimationConfig {
            animation: HudElementAnimation::FadeIn,
            duration: 0.4,
            delay: 0.1,
            looping: true,
        };
        let exit = HudAnimationConfig {
            animation: HudElementAnimation::FadeOut,
            duration: 0.3,
            delay: 0.0,
            looping: true,
        };

        let mut preview =
            HudEditAnimationPreview::new(key.clone(), HudAnimationDirection::Enter, enter, exit)
                .expect("preview de entrada válido");
        assert_eq!(preview.key, key);
        assert_eq!(preview.direction, HudAnimationDirection::Enter);
        close(preview.transform().alpha, 0.0);
        // Retraso: sigue activo con estado inicial.
        assert!(preview.advance(0.1));
        close(preview.transform().alpha, 0.0);
        // Mitad de la rampa (smoothstep 0.5).
        assert!(preview.advance(0.2));
        close(preview.transform().alpha, 0.5);
        // Termina en delay + duration aunque looping=true.
        assert!(!preview.advance(0.2));

        let mut preview =
            HudEditAnimationPreview::new(key.clone(), HudAnimationDirection::Exit, enter, exit)
                .expect("preview de salida válido");
        assert_eq!(preview.direction, HudAnimationDirection::Exit);
        close(preview.transform().alpha, 1.0);
        assert!(preview.advance(0.15));
        close(preview.transform().alpha, 0.5);
        assert!(!preview.advance(0.15));

        // Sin animación o duración inválida no hay preview (solo limpia).
        assert!(
            HudEditAnimationPreview::new(
                key.clone(),
                HudAnimationDirection::Enter,
                HudAnimationConfig::default(),
                exit,
            )
            .is_none()
        );
        assert!(
            HudEditAnimationPreview::new(
                key,
                HudAnimationDirection::Exit,
                enter,
                HudAnimationConfig {
                    animation: HudElementAnimation::FadeOut,
                    duration: 0.0,
                    ..HudAnimationConfig::default()
                },
            )
            .is_none()
        );
        assert_eq!(
            HudAnimationDirection::parse("enter"),
            Some(HudAnimationDirection::Enter)
        );
        assert_eq!(
            HudAnimationDirection::parse("EXIT"),
            Some(HudAnimationDirection::Exit)
        );
        assert_eq!(HudAnimationDirection::parse("otra"), None);
    }

    #[test]
    fn element_kind_maps_to_hud_layer_kind() {
        use crate::player_ui::HudLayerKind;
        let cases = [
            ("text", HudLayerKind::Text),
            ("button", HudLayerKind::Button),
            ("image", HudLayerKind::Image),
            ("object", HudLayerKind::Object),
            ("text_input", HudLayerKind::TextInput),
            ("range", HudLayerKind::Range),
            ("select", HudLayerKind::Select),
            ("radio", HudLayerKind::Radio),
            ("life_bar", HudLayerKind::LifeBar),
        ];
        for (key, kind) in cases {
            assert_eq!(HudLayerKind::from_element_kind(key), Some(kind), "{key}");
        }
        assert_eq!(HudLayerKind::from_element_kind("desconocido"), None);
    }
}
