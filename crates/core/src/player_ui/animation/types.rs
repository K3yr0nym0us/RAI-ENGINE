use serde::{Deserialize, Serialize};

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
        HudAnimationConfig::from_parts(
            self.animation,
            self.animation_duration,
            self.animation_delay,
            self.animation_loop,
        )
    }

    pub fn exit_config(self) -> HudAnimationConfig {
        HudAnimationConfig::from_parts(
            self.exit_animation,
            self.exit_animation_duration,
            self.exit_animation_delay,
            self.exit_animation_loop,
        )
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
    pub(super) fn from_parts(
        animation: HudElementAnimation,
        duration: f32,
        delay: f32,
        looping: bool,
    ) -> Self {
        Self {
            animation,
            duration,
            delay,
            looping,
        }
    }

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

/// `true` si la configuración produce una animación real (no `None` y
/// duración finita positiva).
pub fn animation_config_runs(cfg: HudAnimationConfig) -> bool {
    cfg.animation.is_animated() && cfg.duration.is_finite() && cfg.duration > 0.0
}

pub(super) fn sanitized_delay(delay: f32) -> f32 {
    if delay.is_finite() && delay > 0.0 {
        delay
    } else {
        0.0
    }
}
