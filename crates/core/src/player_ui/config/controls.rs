use super::rect::{HUD_REFERENCE_HEIGHT_PX, impl_hud_rect};
use crate::player_ui::animation::HudElementAnimation;

/// Slider numérico arrastrable en play (menú 3D; visual en 2D).
#[derive(Clone, Debug)]
pub struct PlayerUiRange {
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    /// Paso de cuantización; `<= 0` se trata como continuo al aplicar.
    pub step: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada/salida del elemento.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

/// Desplegable de opciones de texto; la lista abierta es estado transitorio
/// de play (3D), nunca se persiste.
#[derive(Clone, Debug)]
pub struct PlayerUiSelect {
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub options: Vec<String>,
    /// Índice seleccionado (clamp a `options.len() - 1` al aplicar/importar).
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada/salida del elemento.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

/// Grupo de radio: exactamente una opción marcada.
#[derive(Clone, Debug)]
pub struct PlayerUiRadioGroup {
    pub id: u32,
    pub label: String,
    pub visible: bool,
    pub options: Vec<String>,
    pub selected: usize,
    pub font_path: String,
    pub font_name: String,
    pub font_size: f32,
    pub padding_x: f32,
    /// Padding vertical por fila (el alto del grupo lo manda `padding_y`).
    pub padding_y: f32,
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    /// Alto del grupo completo (suma de filas, ver [`radio_group_height_ndc`]).
    pub height: f32,
    pub source_aspect: f32,
    pub z_index: i32,
    pub locked: bool,
    /// Animación de entrada/salida del elemento.
    pub animation: HudElementAnimation,
    pub animation_duration: f32,
    pub animation_delay: f32,
    pub animation_loop: bool,
    pub exit_animation: HudElementAnimation,
    pub exit_animation_duration: f32,
    pub exit_animation_delay: f32,
    pub exit_animation_loop: bool,
}

impl_hud_rect!(PlayerUiRange);
impl_hud_rect!(PlayerUiSelect);
impl_hud_rect!(PlayerUiRadioGroup);

macro_rules! impl_sync_height_for_viewport {
    ($ty:ty) => {
        impl $ty {
            pub fn sync_height_for_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
                super::rect::sync_height_for_viewport(
                    &mut self.height,
                    self.width,
                    self.source_aspect,
                    viewport_w,
                    viewport_h,
                );
            }
        }
    };
}

impl_sync_height_for_viewport!(PlayerUiRange);
impl_sync_height_for_viewport!(PlayerUiSelect);
impl_sync_height_for_viewport!(PlayerUiRadioGroup);

/// Cuantiza `value` al paso dentro de `[min, max]` (paso `<= 0` = continuo).
pub fn quantize_range_value(value: f32, min: f32, max: f32, step: f32) -> f32 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    let clamped = value.clamp(lo, hi);
    if step <= 0.0 || !step.is_finite() {
        return clamped;
    }
    (lo + ((clamped - lo) / step).round() * step).clamp(lo, hi)
}

/// Alto NDC de un grupo de radio: una fila por opción, cada una con la
/// altura de línea de la fuente más `2 * padding_y`, a la referencia 1080p.
pub fn radio_group_height_ndc(options: usize, font_size: f32, padding_y_px: f32) -> f32 {
    let rows = options.max(1) as f32;
    let row_px = (font_size.max(0.0) * 1.25) + 2.0 * padding_y_px.max(0.0);
    (rows * row_px * 2.0 / HUD_REFERENCE_HEIGHT_PX).min(2.0)
}
