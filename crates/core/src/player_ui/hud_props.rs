//! Bloqueo y `z_index` de elementos HUD (editor), compartido entre motores.

mod apply_kind_macros_a;
mod apply_kind_macros_b;
mod geometry_macro;
mod object_style_macro;
mod set_element_macro;
mod style_props;
#[cfg(test)]
mod tests;

pub use geometry_macro::validate_hud_geometry;
pub use style_props::{BUTTON_SHAPE_TYPES, HudElementStyleProps, is_supported_button_shape_type};
