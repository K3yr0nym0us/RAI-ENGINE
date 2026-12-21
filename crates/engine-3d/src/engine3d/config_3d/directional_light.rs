//! Luz direccional (sol) para iluminación PBR compatible con pipelines RTX.
//! La posición del sol en el mundo define la dirección de la luz.

mod light_matrix;
mod shadow;
mod state;
mod sun;

pub use light_matrix::{light_up_for_cardinal, light_view_proj_from};
pub use shadow::{
    DEFAULT_LIGHT_AMBIENT, DEFAULT_LIGHT_COLOR, DEFAULT_LIGHT_DIR, DEFAULT_LIGHT_INTENSITY,
    DEFAULT_SHADOW_DARKNESS, SHADOW_CASTER_MARGIN_MIN_M, SHADOW_DARKNESS_MAX, SHADOW_DARKNESS_MIN,
    SHADOW_DEPTH_BIAS_CONST, SHADOW_DEPTH_BIAS_SLOPE, SHADOW_NORMAL_BIAS_MAX,
    SHADOW_NORMAL_BIAS_MIN,
};
pub use sun::{
    DEFAULT_SUN_CYCLE_SEGMENT_SECS, SUN_CYCLE_DEFAULT_UI_VALUE, SUN_CYCLE_SECONDS_PER_UNIT,
    SUN_SHADOW_HORIZON_MARGIN_M, SunRiseCardinal, day_factor, sun_color_for_phase,
    sun_color_for_sun_height, sun_halo_radius_m, sun_orbit_center, sun_orbit_distance_from,
    sun_position_from_bounds, sun_world_y,
};

#[cfg(test)]
mod tests;
