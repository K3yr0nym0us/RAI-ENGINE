//! Lógica compartida de Player UI entre los motores 2D y 3D.

pub mod animation;
pub mod config;
pub mod defaults;
pub mod elements;
pub mod geometry;
pub mod grid;
pub mod hud_image_asset;
pub mod hud_layers;
pub mod hud_props;
pub mod hud_text_helpers;
pub mod hud_undo;
pub mod ndc_draw;
pub mod screen_hud_atlas;
pub mod screens;
pub mod script_hud;
pub mod templates;
pub mod text_input;
pub mod viewport;

pub use animation::{
    ANIMATION_DELAY_RANGE, ANIMATION_DURATION_RANGE, DEFAULT_ANIMATION_DELAY,
    DEFAULT_ANIMATION_DURATION, HudAnimationConfig, HudAnimationDirection, HudAnimationKey,
    HudAnimationPhase, HudAnimationStates, HudAnimationTransform, HudEditAnimationPreview,
    HudElementAnimState, HudElementAnimation, HudElementAnimationFields,
    advance_hud_element_animation, animation_config_runs, animation_transform,
    finish_hud_animation_pass, hud_rect_with_transform, hud_vertices_with_transform,
};
pub use config::{
    BOX_STACK_GAP, BUTTON_FONT_SIZE_RANGE, BUTTON_PADDING_RANGE, DEFAULT_BUTTON_FONT_SIZE,
    DEFAULT_BUTTON_PADDING, DEFAULT_LIFE_BACKGROUND_COLOR, DEFAULT_LIFE_BAR_KEY,
    DEFAULT_LIFE_BORDER_COLOR, DEFAULT_LIFE_FILL_COLOR, DEFAULT_LIFE_MAX_HEALTH,
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_FONT_SIZE, HUD_REFERENCE_HEIGHT_PX, HUD_REFERENCE_WIDTH_PX,
    HasUiHudRect, LegacyLifeBar, LifeChangeScript, PLAYER_LIFE_READBACK_KEY, PlayerLife,
    PlayerLifeSnapshot, PlayerUiButton, PlayerUiImage, PlayerUiLifeBar, PlayerUiObject,
    PlayerUiRadioGroup, PlayerUiRange, PlayerUiResizeHandle, PlayerUiSelect, PlayerUiTextBox,
    PlayerUiTextInput, TEXT_FONT_SIZE_RANGE, UiHudRect, apply_resize_free,
    apply_resize_locked_aspect, box_corners, button_size_ndc_for_text, clamped_life_current_health,
    default_button_size_ndc, default_image_width_ndc, effective_hud_rect, format_life_value,
    hud_layout_factors, hud_layout_scale, life_bar_key_for_new, life_change_scripts,
    migrate_default_life_bar_key, ndc_height_for_width, parse_hex_color_rgba, point_in_hud_rect,
    quantize_range_value, radio_group_height_ndc, rendered_to_authored_ndc,
    sanitized_life_max_health, source_aspect_from_ndc_rect, source_aspect_from_vertices,
    vertices_bbox,
};
pub use defaults::{
    default_life_bar, ensure_default_life_bar_in, is_belt_slot_key, slice_has_inventory_panel,
};
pub use geometry::{point_in_polygon, polygon_centroid};
pub use grid::{
    NDC_SCREEN_UNIFORM, PLAYER_UI_GRID_DIVISIONS, player_ui_grid_line_positions,
    player_ui_grid_steps, snap_ndc_point_to_grid, snap_ui_hud_rect_to_grid,
};
pub use hud_image_asset::{HudImageAssetMeta, probe_image_dimensions, validate_hud_image_file};
pub use hud_layers::{
    HudLayerKind, HudLayerRef, hud_draw_order, hud_draw_order_all, hud_hit_test_order,
    hud_hit_test_order_all, next_z_index_for_screen,
};
pub use hud_props::{
    BUTTON_SHAPE_TYPES, HudElementStyleProps, is_supported_button_shape_type, validate_hud_geometry,
};
pub use hud_text_helpers::{
    TextCaretLineNdc, hud_pixel_size, hud_text_cache_key, text_caret_line_ndc,
};
pub use ndc_draw::{
    NdcVertex, append_rect_fill, append_rect_outline, push_handle_disc, push_line_segment,
    push_quad,
};
pub use screen_hud_atlas::{
    ScreenHudBottomLeftLayout, ScreenHudPackedImage, ndc_transform_bottom_left,
    pick_localized_screen_hud,
};
pub use templates::{
    BELT_SLOT_COUNT, INVENTORY_COLUMNS, INVENTORY_PANEL_PADDING_BOTTOM_PX,
    INVENTORY_PANEL_PADDING_X_PX, INVENTORY_ROWS, INVENTORY_SLOT_GAP_PX, INVENTORY_SLOT_PX,
    TEMPLATE_LABEL_PX, TEMPLATE_SLOT_GAP_PX, TEMPLATE_SLOT_PX, belt_group_visible,
    belt_hud_elements, inventory_hud_elements, remove_inventory_close_button,
    repair_legacy_template_geometry, set_belt_group_visible, template_elements,
};
pub use viewport::{ndc_transform_top_left, pixel_to_ndc};
