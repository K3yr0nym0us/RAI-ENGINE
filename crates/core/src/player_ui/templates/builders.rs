use crate::i18n::TextValue;

use super::super::config::{
    HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, PlayerUiButton, PlayerUiTextBox,
    source_aspect_from_ndc_rect,
};
use super::constants::{
    SLOT_BACKGROUND, SLOT_BORDER, SLOT_BORDER_WEIGHT, TEMPLATE_TEXT_COLOR, px_to_ndc_x, px_to_ndc_y,
};

pub(super) fn template_button(
    id: u32,
    role: &str,
    text: &str,
    center_x: f32,
    center_y: f32,
    width_px: f32,
    height_px: f32,
    z_index: i32,
) -> PlayerUiButton {
    PlayerUiButton {
        id,
        label: String::new(),
        role: role.to_string(),
        visible: true,
        script_rhai: String::new(),
        shape_type: "rect".to_string(),
        round: 6.0,
        background_color: SLOT_BACKGROUND,
        texture_path: None,
        transparency_background: 1.0,
        text: TextValue::literal(text),
        text_color: TEMPLATE_TEXT_COLOR,
        transparency_text: 1.0,
        hover_background_color: None,
        pressed_background_color: None,
        hover_text_color: None,
        pressed_text_color: None,
        hover_sound: String::new(),
        select_sound: String::new(),
        font_path: String::new(),
        font_name: String::new(),
        font_size: 16.0,
        padding_x: 8.0,
        padding_y: 8.0,
        border_color: SLOT_BORDER,
        border_weight: SLOT_BORDER_WEIGHT,
        center_x,
        center_y,
        width: px_to_ndc_x(width_px),
        height: px_to_ndc_y(height_px),
        // Aspecto emparejado con `ndc_height_for_width` a la referencia
        // 1920×1080 (el mismo cálculo de `fit_to_content`): con el cociente
        // en px (p. ej. 1.0 en un cuadrado), el sync de rebuild/import
        // recalculaba el alto desde el ancho ya convertido y lo aplastaba.
        source_aspect: source_aspect_from_ndc_rect(
            px_to_ndc_x(width_px),
            px_to_ndc_y(height_px),
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}

pub(super) fn template_text(
    id: u32,
    text: &str,
    center_x: f32,
    center_y: f32,
    width_px: f32,
    height_px: f32,
    font_size: f32,
    z_index: i32,
) -> PlayerUiTextBox {
    PlayerUiTextBox {
        id,
        font_path: String::new(),
        font_name: String::new(),
        text: TextValue::literal(text),
        text_color: TEMPLATE_TEXT_COLOR,
        font_size,
        center_x,
        center_y,
        width: px_to_ndc_x(width_px),
        height: px_to_ndc_y(height_px),
        // Aspecto emparejado con `ndc_height_for_width` a la referencia,
        // igual que en `template_button`.
        source_aspect: source_aspect_from_ndc_rect(
            px_to_ndc_x(width_px),
            px_to_ndc_y(height_px),
            HUD_REFERENCE_WIDTH_PX,
            HUD_REFERENCE_HEIGHT_PX,
        ),
        z_index,
        locked: false,
        animation: crate::player_ui::HudElementAnimation::None,
        animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        animation_loop: false,
        exit_animation: crate::player_ui::HudElementAnimation::None,
        exit_animation_duration: crate::player_ui::DEFAULT_ANIMATION_DURATION,
        exit_animation_delay: crate::player_ui::DEFAULT_ANIMATION_DELAY,
        exit_animation_loop: false,
    }
}
