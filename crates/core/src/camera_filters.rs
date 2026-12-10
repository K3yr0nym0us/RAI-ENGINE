//! Camera post filters shared by the engines and the editor.
//!
//! The 3D engine applies them in its final present pass, in this fixed
//! composition order: blur -> pixelated -> VHS -> black & white -> color
//! borders. Filters combine freely; with none enabled the image is the
//! untouched scene color.

use serde::{Deserialize, Serialize};

/// Range for `pixel_scale`: divisor of the output resolution. `4.0` renders
/// a coarse PS1-style grid of `size / 4` cells.
pub const PIXEL_SCALE_MIN: f32 = 1.0;
pub const PIXEL_SCALE_MAX: f32 = 16.0;
pub const PIXEL_SCALE_DEFAULT: f32 = 4.0;

/// Range for `vhs_intensity` (scanlines, chromatic aberration, noise, vignette).
pub const VHS_INTENSITY_MIN: f32 = 0.0;
pub const VHS_INTENSITY_MAX: f32 = 1.0;
pub const VHS_INTENSITY_DEFAULT: f32 = 0.6;

/// Range for `blur_radius` in texels of the final color target.
pub const BLUR_RADIUS_MIN: f32 = 0.0;
pub const BLUR_RADIUS_MAX: f32 = 16.0;
pub const BLUR_RADIUS_DEFAULT: f32 = 3.0;

/// Range for `border_thickness` in pixels of the final color target.
pub const BORDER_THICKNESS_MIN: f32 = 0.0;
pub const BORDER_THICKNESS_MAX: f32 = 128.0;
pub const BORDER_THICKNESS_DEFAULT: f32 = 8.0;

/// Default border color: saturated red, fully opaque.
pub const BORDER_COLOR_DEFAULT: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// Filter and parameter state for the camera present pass.
///
/// Serialized always in camera snapshots. Missing fields fall back to
/// [`CameraFilters::default`] through the container-level serde default.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraFilters {
    pub pixelated: bool,
    pub pixel_scale: f32,
    pub vhs: bool,
    pub vhs_intensity: f32,
    pub blur: bool,
    pub blur_radius: f32,
    pub color_borders: bool,
    /// RGBA in `0..=1`; alpha blends the border over the scene.
    pub border_color: [f32; 4],
    pub border_thickness: f32,
    pub black_and_white: bool,
}

impl Default for CameraFilters {
    fn default() -> Self {
        Self {
            pixelated: false,
            pixel_scale: PIXEL_SCALE_DEFAULT,
            vhs: false,
            vhs_intensity: VHS_INTENSITY_DEFAULT,
            blur: false,
            blur_radius: BLUR_RADIUS_DEFAULT,
            color_borders: false,
            border_color: BORDER_COLOR_DEFAULT,
            border_thickness: BORDER_THICKNESS_DEFAULT,
            black_and_white: false,
        }
    }
}

fn clamp_or(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback.clamp(min, max)
    }
}

impl CameraFilters {
    /// Clamps every parameter into its sane range (non-finite -> default).
    pub fn sanitize(&mut self) {
        self.pixel_scale = clamp_or(
            self.pixel_scale,
            PIXEL_SCALE_MIN,
            PIXEL_SCALE_MAX,
            PIXEL_SCALE_DEFAULT,
        );
        self.vhs_intensity = clamp_or(
            self.vhs_intensity,
            VHS_INTENSITY_MIN,
            VHS_INTENSITY_MAX,
            VHS_INTENSITY_DEFAULT,
        );
        self.blur_radius = clamp_or(
            self.blur_radius,
            BLUR_RADIUS_MIN,
            BLUR_RADIUS_MAX,
            BLUR_RADIUS_DEFAULT,
        );
        self.border_thickness = clamp_or(
            self.border_thickness,
            BORDER_THICKNESS_MIN,
            BORDER_THICKNESS_MAX,
            BORDER_THICKNESS_DEFAULT,
        );
        for channel in &mut self.border_color {
            *channel = clamp_or(*channel, 0.0, 1.0, 1.0);
        }
    }

    /// Sanitized copy (the stored value is left untouched).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    /// Whether any filter is enabled.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.pixelated || self.vhs || self.blur || self.color_borders || self.black_and_white
    }

    /// Enables or disables a filter by wire/script name. Returns `false`
    /// when the name is not a known filter.
    pub fn set_filter(&mut self, name: &str, enabled: bool) -> bool {
        match name {
            "pixelated" => self.pixelated = enabled,
            "vhs" => self.vhs = enabled,
            "blur" => self.blur = enabled,
            "color_borders" => self.color_borders = enabled,
            "black_and_white" => self.black_and_white = enabled,
            _ => return false,
        }
        true
    }

    /// Whether the named filter is enabled (`false` for unknown names).
    #[must_use]
    pub fn filter_enabled(&self, name: &str) -> bool {
        match name {
            "pixelated" => self.pixelated,
            "vhs" => self.vhs,
            "blur" => self.blur,
            "color_borders" => self.color_borders,
            "black_and_white" => self.black_and_white,
            _ => false,
        }
    }

    /// Sets a numeric parameter by name, clamped to its range. Returns
    /// `false` when the name is not a known parameter; the border color is
    /// set through [`Self::set_border_color`].
    pub fn set_param(&mut self, name: &str, value: f32) -> bool {
        match name {
            "pixel_scale" => {
                self.pixel_scale =
                    clamp_or(value, PIXEL_SCALE_MIN, PIXEL_SCALE_MAX, PIXEL_SCALE_DEFAULT)
            }
            "vhs_intensity" => {
                self.vhs_intensity = clamp_or(
                    value,
                    VHS_INTENSITY_MIN,
                    VHS_INTENSITY_MAX,
                    VHS_INTENSITY_DEFAULT,
                )
            }
            "blur_radius" => {
                self.blur_radius =
                    clamp_or(value, BLUR_RADIUS_MIN, BLUR_RADIUS_MAX, BLUR_RADIUS_DEFAULT)
            }
            "border_thickness" => {
                self.border_thickness = clamp_or(
                    value,
                    BORDER_THICKNESS_MIN,
                    BORDER_THICKNESS_MAX,
                    BORDER_THICKNESS_DEFAULT,
                )
            }
            _ => return false,
        }
        true
    }

    /// Sets the border color (RGBA `0..=1`, clamped per channel).
    pub fn set_border_color(&mut self, color: [f32; 4]) {
        self.border_color = color;
        self.sanitize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_all_off_with_sane_parameters() {
        let filters = CameraFilters::default();
        assert!(!filters.is_active());
        assert!(!filters.pixelated && !filters.vhs && !filters.blur);
        assert!(!filters.color_borders && !filters.black_and_white);
        assert_eq!(filters.pixel_scale, PIXEL_SCALE_DEFAULT);
        assert_eq!(filters.vhs_intensity, VHS_INTENSITY_DEFAULT);
        assert_eq!(filters.blur_radius, BLUR_RADIUS_DEFAULT);
        assert_eq!(filters.border_thickness, BORDER_THICKNESS_DEFAULT);
        assert_eq!(filters.border_color, BORDER_COLOR_DEFAULT);
    }

    #[test]
    fn sanitize_clamps_and_repairs_non_finite_values() {
        let mut filters = CameraFilters {
            pixel_scale: 999.0,
            vhs_intensity: -2.0,
            blur_radius: f32::NAN,
            border_thickness: f32::INFINITY,
            border_color: [2.0, -1.0, f32::NAN, 0.5],
            ..CameraFilters::default()
        };
        filters.sanitize();
        assert_eq!(filters.pixel_scale, PIXEL_SCALE_MAX);
        assert_eq!(filters.vhs_intensity, VHS_INTENSITY_MIN);
        assert_eq!(filters.blur_radius, BLUR_RADIUS_DEFAULT);
        assert_eq!(filters.border_thickness, BORDER_THICKNESS_DEFAULT);
        assert_eq!(filters.border_color, [1.0, 0.0, 1.0, 0.5]);
    }

    #[test]
    fn set_filter_and_param_by_name() {
        let mut filters = CameraFilters::default();
        assert!(filters.set_filter("pixelated", true));
        assert!(filters.set_filter("black_and_white", true));
        assert!(filters.filter_enabled("pixelated"));
        assert!(filters.is_active());
        assert!(!filters.set_filter("sepia", true));
        assert!(!filters.filter_enabled("sepia"));

        assert!(filters.set_param("pixel_scale", 8.0));
        assert_eq!(filters.pixel_scale, 8.0);
        assert!(filters.set_param("blur_radius", 100.0));
        assert_eq!(filters.blur_radius, BLUR_RADIUS_MAX);
        assert!(!filters.set_param("border_color", 1.0));

        filters.set_border_color([0.25, 2.0, 0.0, 1.0]);
        assert_eq!(filters.border_color, [0.25, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn serialization_roundtrip_always_carries_every_field() {
        let filters = CameraFilters {
            pixelated: true,
            pixel_scale: 6.0,
            color_borders: true,
            border_color: [0.1, 0.2, 0.3, 0.9],
            ..Default::default()
        };
        let value = serde_json::to_value(filters).expect("serialize");
        for field in [
            "pixelated",
            "pixel_scale",
            "vhs",
            "vhs_intensity",
            "blur",
            "blur_radius",
            "color_borders",
            "border_color",
            "border_thickness",
            "black_and_white",
        ] {
            assert!(value.get(field).is_some(), "missing {field} in {value}");
        }
        let back: CameraFilters = serde_json::from_value(value).expect("deserialize");
        assert_eq!(back, filters);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let filters: CameraFilters =
            serde_json::from_value(serde_json::json!({ "pixelated": true }))
                .expect("partial deserialize");
        assert!(filters.pixelated);
        assert_eq!(filters.pixel_scale, PIXEL_SCALE_DEFAULT);
        assert_eq!(filters.border_color, BORDER_COLOR_DEFAULT);
        assert!(!filters.is_active() || filters.pixelated);
    }
}
