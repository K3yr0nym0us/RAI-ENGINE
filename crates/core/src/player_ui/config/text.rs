use crate::i18n::TextValue;

use super::rect::{HasUiHudRect, UiHudRect, ndc_height_for_width};
use crate::player_ui::animation::HudElementAnimation;

#[derive(Clone, Debug)]
pub struct PlayerUiTextBox {
    pub id: u32,
    pub font_path: String,
    pub font_name: String,
    pub text: TextValue,
    /// Color del texto RGBA (el alfa vive en `color[3]`; a diferencia del
    /// botón no hay `transparency_text` que lo multiplique). Siempre
    /// presente en snapshots; el alta nace con [`DEFAULT_TEXT_COLOR`].
    pub text_color: [f32; 4],
    /// Tamaño de la fuente en píxeles lógicos a la altura de referencia de
    /// 1080p (misma semántica que [`PlayerUiButton::font_size`]): el render
    /// lo escala por `viewport_h / 1080` dentro del rect existente (la caja
    /// NO crece con el contenido, a diferencia del botón; su tamaño lo fijan
    /// `width`/`height` por drag/resize). Siempre presente en snapshots; el
    /// alta nace con [`DEFAULT_TEXT_FONT_SIZE`] y el rango se valida al
    /// importar/aplicar (`TEXT_FONT_SIZE_RANGE`). Un `0` en memoria (instancia
    /// creada por código sin pasar por el alta) cae al tamaño histórico
    /// derivado de la altura del rect (`hud_style`, `0.62·h`).
    pub font_size: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    /// Physical width/height ratio (px) of this rect at the reference
    /// viewport; the render-time Y transform preserves it at any aspect.
    /// Always present; births (template/editor add/default) set it from
    /// the initial rect.
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada persistida (antes `animation`; ver
    /// `player_ui::animation`); el alta nace con `None`/`DEFAULT_ANIMATION_DURATION`/`DEFAULT_ANIMATION_DELAY`.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    /// Animación de salida persistida al ocultarse/desaparecer el elemento.
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

impl PlayerUiTextBox {
    pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        self.height = ndc_height_for_width(self.width, self.source_aspect, viewport_w, viewport_h);
    }
}

impl HasUiHudRect for PlayerUiTextBox {
    fn ui_hud_rect(&self) -> UiHudRect {
        UiHudRect {
            center_x: self.center_x,
            center_y: self.center_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Color de texto por defecto de una caja nueva: el blanco puro que el render
/// de texto usaba hasta ahora como tinte fijo (`[1.0; 4]`), para que una caja
/// recién creada se vea igual que antes de existir el campo.
pub const DEFAULT_TEXT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Tamaño de fuente por defecto de una caja de texto nueva, en px lógicos a
/// 1080p.
///
/// Equivale al tamaño histórico que `hud_style` derivaba de la altura por
/// defecto de una caja nueva (`DEFAULT_BOX_H = 0.09` NDC):
/// `0.09 * 0.5 * 1080 * 0.62 ≈ 30.1`, redondeado igual que
/// [`DEFAULT_BUTTON_FONT_SIZE`] (30.0) porque el alto por defecto coincide.
pub const DEFAULT_TEXT_FONT_SIZE: f32 = 30.0;

/// Rango editable del tamaño de fuente de una caja de texto (px lógicos a
/// 1080p). Es el mismo rango semántico que el del botón
/// ([`BUTTON_FONT_SIZE_RANGE`]): ambos son el tamaño en px del glifo a la
/// referencia isotrópica de 1080p, así que se aliasa para que UI y validación
/// compartan un único recorrido `8..=120`.
pub const TEXT_FONT_SIZE_RANGE: (f32, f32) = super::button::BUTTON_FONT_SIZE_RANGE;
