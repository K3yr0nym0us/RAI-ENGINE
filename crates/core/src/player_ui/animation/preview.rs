use serde::{Deserialize, Serialize};

use super::eval::animation_transform;
use super::state::HudAnimationKey;
use super::types::{
    HudAnimationConfig, HudAnimationTransform, animation_config_runs, sanitized_delay,
};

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
