//! Tipos y utilidades compartidas de la UI HUD del jugador.

mod button;
mod controls;
mod image_object;
mod life_bar;
mod player_life;
mod rect;
mod text;
mod text_input;

pub use button::{
    BUTTON_FONT_SIZE_RANGE, BUTTON_PADDING_RANGE, DEFAULT_BUTTON_FONT_SIZE, DEFAULT_BUTTON_PADDING,
    PlayerUiButton, button_size_ndc_for_text, default_button_size_ndc,
};
pub use controls::{
    PlayerUiRadioGroup, PlayerUiRange, PlayerUiSelect, quantize_range_value, radio_group_height_ndc,
};
pub use image_object::{PlayerUiImage, PlayerUiObject, source_aspect_from_vertices};
pub use life_bar::{
    DEFAULT_LIFE_BACKGROUND_COLOR, DEFAULT_LIFE_BAR_KEY, DEFAULT_LIFE_BORDER_COLOR,
    DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH, PlayerUiLifeBar, clamped_life_current_health,
    format_life_value, life_bar_key_for_new, migrate_default_life_bar_key,
    sanitized_life_max_health,
};
pub use player_life::{
    LegacyLifeBar, LifeChangeScript, PLAYER_LIFE_READBACK_KEY, PlayerLife, PlayerLifeSnapshot,
    life_change_scripts,
};
pub use rect::{
    BOX_STACK_GAP, HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX, HasUiHudRect,
    PlayerUiResizeHandle, UiHudRect, apply_resize_free, apply_resize_locked_aspect, box_corners,
    default_image_width_ndc, effective_hud_rect, hud_layout_factors, hud_layout_scale,
    ndc_height_for_width, parse_hex_color_rgba, point_in_hud_rect, rendered_to_authored_ndc,
    source_aspect_from_ndc_rect, vertices_bbox,
};
pub use text::{DEFAULT_TEXT_COLOR, DEFAULT_TEXT_FONT_SIZE, PlayerUiTextBox, TEXT_FONT_SIZE_RANGE};
pub use text_input::PlayerUiTextInput;

#[cfg(test)]
mod tests;
