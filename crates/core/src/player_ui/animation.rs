//! Animaciones básicas de elementos HUD (botón, objeto, imagen y texto).
//!
//! Evaluador puro: dado el tiempo `t` (segundos desde el inicio de la
//! animación en play/preview) devuelve alfa, offset en px de referencia
//! 1080 y escala. Los motores aplican el resultado sobre el rect/colores
//! del elemento (ver `animation_transform`); aquí no hay estado ni reloj.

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

impl super::config::PlayerUiButton {
    /// Configuración de animación persistida del botón.
    pub fn animation_config(&self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.animation,
            duration: self.animation_duration,
            delay: self.animation_delay,
            looping: self.animation_loop,
        }
    }
}

impl super::config::PlayerUiTextBox {
    /// Configuración de animación persistida de la caja de texto.
    pub fn animation_config(&self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.animation,
            duration: self.animation_duration,
            delay: self.animation_delay,
            looping: self.animation_loop,
        }
    }
}

impl super::config::PlayerUiImage {
    /// Configuración de animación persistida de la imagen.
    pub fn animation_config(&self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.animation,
            duration: self.animation_duration,
            delay: self.animation_delay,
            looping: self.animation_loop,
        }
    }
}

impl super::config::PlayerUiObject {
    /// Configuración de animación persistida del objeto.
    pub fn animation_config(&self) -> HudAnimationConfig {
        HudAnimationConfig {
            animation: self.animation,
            duration: self.animation_duration,
            delay: self.animation_delay,
            looping: self.animation_loop,
        }
    }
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
}
