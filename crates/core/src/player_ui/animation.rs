//! Animaciones básicas de elementos HUD (botón, objeto, imagen y texto).
//!
//! Evaluador puro: dado el tiempo `t` (segundos desde el inicio de la
//! animación en play/preview) devuelve alfa, offset en px de referencia
//! 1080 y escala. Los motores aplican el resultado sobre el rect/colores
//! del elemento (ver `animation_transform`); aquí no hay estado ni reloj.

mod eval;
mod preview;
mod state;
mod types;

#[cfg(test)]
mod tests;

pub use self::eval::{animation_transform, hud_rect_with_transform, hud_vertices_with_transform};
pub use self::preview::{HudAnimationDirection, HudEditAnimationPreview};
pub use self::state::{
    HudAnimationKey, HudAnimationPhase, HudAnimationStates, HudElementAnimState,
    advance_hud_element_animation, finish_hud_animation_pass,
};
pub use self::types::{
    ANIMATION_DELAY_RANGE, ANIMATION_DURATION_RANGE, DEFAULT_ANIMATION_DELAY,
    DEFAULT_ANIMATION_DURATION, HudAnimationConfig, HudAnimationTransform, HudElementAnimation,
    HudElementAnimationFields, animation_config_runs,
};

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
