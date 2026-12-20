use crate::i18n::TextValue;

use super::button::button_size_ndc_for_text;
use super::rect::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, hud_layout_factors, impl_hud_rect,
    ndc_height_for_width, source_aspect_from_ndc_rect,
};
use crate::player_ui::animation::HudElementAnimation;

/// Campo de texto editable en play ("elementos comunes").
///
/// A diferencia de [`PlayerUiTextBox`](super::text::PlayerUiTextBox) (texto decorativo del HUD), este tipo
/// captura teclado en play cuando tiene el foco (solo el menú 3D implementa
/// ese foco hoy; en 2D se renderiza con su valor guardado — asimetría
/// documentada igual que hover/pressed en la rebanada 4). Sin colores de
/// botón: fondo/borde/tinta son constantes del render de cada motor; lo
/// editable de texto (fuente/tamaño/padding) sí se comparte con el botón.
#[derive(Clone, Debug)]
pub struct PlayerUiTextInput {
    pub id: u32,
    /// Identidad estable para scripts (`ui_set_text`-like, diseño futuro).
    pub key: String,
    pub visible: bool,
    /// Valor actual (en edición, el texto inicial).
    pub text: TextValue,
    /// Texto de ayuda cuando el valor está vacío (plano, en la lengua del autor).
    pub placeholder: String,
    /// Máximo de caracteres; `0` = sin límite.
    pub max_length: u32,
    pub read_only: bool,
    pub font_path: String,
    pub font_name: String,
    /// Px lógicos a 1080p (misma convención que el botón).
    pub font_size: f32,
    /// Px de referencia por lado para el ajuste al contenido (eje horizontal).
    pub padding_x: f32,
    /// Px de referencia por lado para el ajuste al contenido (eje vertical).
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada/salida del elemento (ver `player_ui::animation`).
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

impl_hud_rect!(PlayerUiTextInput);

impl PlayerUiTextInput {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        self.height = ndc_height_for_width(self.width, self.source_aspect, viewport_w, viewport_h);
    }

    /// Misma regla de ajuste que el botón: bidireccional, centro fijo y
    /// aspecto fijado al rect resultante (ver [`PlayerUiButton::fit_to_content`](super::button::PlayerUiButton::fit_to_content)).
    pub fn fit_to_content(
        &mut self,
        text_w_px: f32,
        text_h_px: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        let (need_w_rendered, need_h_rendered) = button_size_ndc_for_text(
            text_w_px,
            text_h_px,
            self.padding_x,
            self.padding_y,
            viewport_w,
            viewport_h,
        );
        // Same authored-space conversion as the button (see its doc).
        let (fx, fy) = hud_layout_factors(viewport_w, viewport_h);
        let need_w = need_w_rendered / fx;
        let need_h = need_h_rendered / fy;
        if need_w != self.width || need_h != self.height {
            self.width = need_w;
            self.height = need_h;
            self.source_aspect = source_aspect_from_ndc_rect(
                self.width,
                self.height,
                HUD_REFERENCE_WIDTH_PX,
                HUD_REFERENCE_HEIGHT_PX,
            );
        }
    }

    /// Aplica el límite de longitud (en caracteres) al valor en curso.
    pub fn truncated_to_max_length(&self, value: &str) -> String {
        if self.max_length == 0 {
            return value.to_string();
        }
        value.chars().take(self.max_length as usize).collect()
    }
}
