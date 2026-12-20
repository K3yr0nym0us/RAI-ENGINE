//! Bloqueo y `z_index` de elementos HUD (editor), compartido entre motores.

mod apply_kind_macros_a;
mod apply_kind_macros_b;
mod object_style_macro;
mod set_element_macro;
mod style_props;
#[cfg(test)]
mod tests;

pub use style_props::{BUTTON_SHAPE_TYPES, HudElementStyleProps, is_supported_button_shape_type};
