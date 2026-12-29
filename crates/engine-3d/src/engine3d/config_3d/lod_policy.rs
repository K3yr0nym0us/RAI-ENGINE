//! Which models simplify sooner than the configured distances: pure math.
//!
//! The LOD distances of `set_model_lod` are those of a large model. A smaller
//! one covers less of the screen at the same distance, so it takes a fraction of
//! them, the smaller the more triangles it spends there. Its own factor never gives it
//! longer distances than the configured ones; only [`view_scale`] can.
//!
//! The fraction is quantized in steps of a square root of two ("buckets"), so
//! that models that behave alike can be decided together.

use glam::Vec3;

/// Bounds radius from which a model follows the configured distances.
const REFERENCE_RADIUS_M: f32 = 2.5;
/// Models lighter than this hold on to their detail for longer.
const REFERENCE_TRIANGLES: f32 = 5_000.0;
/// Smallest fraction of the distances for static models.
pub const STATIC_MIN_SCALE: f32 = 0.35;
/// Characters are looked at, and their levels switch without a cross-fade.
pub const SKINNED_MIN_SCALE: f32 = 0.6;
/// Pixels per radian of the calibration view: 1080 lines, 45° of vertical FOV.
const REFERENCE_PIXELS: f32 = 1303.7;
/// How far the viewport and the FOV may move the distances.
const VIEW_SCALE_RANGE: (f32, f32) = (0.75, 1.5);

/// Heavy vegetation always gets a billboard.
const BILLBOARD_HEAVY_TRIANGLES: usize = 5_000;
/// Lighter vegetation gets one from here, if it stands upright.
pub const BILLBOARD_MIN_TRIANGLES: usize = 500;
/// Height over width below which crossed cards look wrong from above.
const BILLBOARD_MIN_UPRIGHT: f32 = 0.5;

/// Bucket of a model of bounds `radius` (m) that draws `triangles` at LOD 0:
/// 0 for the configured distances, negative for shorter ones.
pub fn bucket(radius: f32, triangles: usize, min_scale: f32) -> i8 {
    let size = radius / REFERENCE_RADIUS_M;
    if !size.is_finite() || size >= 1.0 {
        return 0;
    }
    // Never below the size itself, so that the scale reaches 1 without a jump.
    let density = (REFERENCE_TRIANGLES / triangles.max(1) as f32)
        .sqrt()
        .max(size);
    let scale = (size * density).clamp(min_scale, 1.0);
    (scale.log2() * 2.0).round() as i8
}

/// Start distances of a bucket.
pub fn scaled(thresholds: [f32; 3], bucket: i8) -> [f32; 3] {
    let scale = (f32::from(bucket) * 0.5).exp2();
    thresholds.map(|distance| distance * scale)
}

/// Factor of the distances for this viewport: more pixels or a narrower FOV
/// keep the detail farther.
pub fn view_scale(viewport_height: u32, fov_y: f32) -> f32 {
    let pixels = viewport_height as f32 / (2.0 * (fov_y * 0.5).tan().max(1e-4));
    (pixels / REFERENCE_PIXELS).clamp(VIEW_SCALE_RANGE.0, VIEW_SCALE_RANGE.1)
}

/// Mesh of `level` (1..=3) among the variants, or the nearest finer one: a level
/// that could not be simplified must not fall back to the full mesh.
pub fn variant_for(variants: &[Option<usize>; 3], level: usize) -> Option<usize> {
    variants
        .get(..level)?
        .iter()
        .rev()
        .flatten()
        .next()
        .copied()
}

/// Whether vegetation of `triangles` and bounds `extent` is drawn as a billboard
/// far away.
pub fn wants_billboard(triangles: usize, extent: Vec3) -> bool {
    triangles >= BILLBOARD_HEAVY_TRIANGLES
        || (triangles >= BILLBOARD_MIN_TRIANGLES
            && extent.y >= extent.x.max(extent.z) * BILLBOARD_MIN_UPRIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: [f32; 3] = [40.0, 100.0, 150.0];

    #[test]
    fn large_models_keep_the_configured_distances() {
        for triangles in [100, 20_000, 2_000_000] {
            assert_eq!(bucket(5.0, triangles, STATIC_MIN_SCALE), 0);
        }
        assert_eq!(scaled(DEFAULTS, 0), DEFAULTS);
    }

    #[test]
    fn small_heavy_models_simplify_first_and_none_later() {
        let grass = bucket(0.4, 900, STATIC_MIN_SCALE);
        let shrub = bucket(1.5, 3_000, STATIC_MIN_SCALE);
        let tree = bucket(5.0, 100_000, STATIC_MIN_SCALE);
        assert!(grass < shrub && shrub < tree, "{grass} {shrub} {tree}");
        assert!((scaled(DEFAULTS, grass)[0] - 14.14).abs() < 0.1);
        // Heavier means sooner at the same size.
        assert!(bucket(1.5, 50_000, STATIC_MIN_SCALE) < shrub);
        for radius in [0.05, 0.5, 1.0, 2.0, 2.49] {
            for triangles in [10, 900, 100_000] {
                assert!(bucket(radius, triangles, STATIC_MIN_SCALE) <= 0);
            }
        }
        // Just under the reference size there is no jump.
        assert_eq!(bucket(2.45, 1_000_000, STATIC_MIN_SCALE), 0);
        assert!(bucket(0.4, 30_000, SKINNED_MIN_SCALE) >= -1);
    }

    #[test]
    fn the_view_moves_the_distances_within_bounds() {
        let fov = 45_f32.to_radians();
        assert!((view_scale(1080, fov) - 1.0).abs() < 0.01);
        assert_eq!(view_scale(4320, fov), 1.5);
        assert_eq!(view_scale(200, fov), 0.75);
        assert!(view_scale(1080, fov * 0.5) > 1.4);
    }

    #[test]
    fn a_missing_level_takes_the_previous_one() {
        let variants = [Some(4), None, None];
        assert_eq!(variant_for(&variants, 0), None);
        assert_eq!(variant_for(&variants, 2), Some(4));
        assert_eq!(variant_for(&[Some(4), Some(5), Some(6)], 2), Some(5));
        assert_eq!(variant_for(&[None, None, Some(6)], 2), None);
    }

    #[test]
    fn light_vegetation_needs_to_stand_upright() {
        let clump = Vec3::new(0.8, 0.6, 0.8);
        let carpet = Vec3::new(2.0, 0.2, 2.0);
        assert!(wants_billboard(900, clump));
        assert!(!wants_billboard(900, carpet));
        assert!(wants_billboard(8_000, carpet));
        assert!(!wants_billboard(300, clump));
    }
}
