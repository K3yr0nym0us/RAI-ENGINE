//! Pure terraforming math shared by the editor tool (engine-3d only).
//!
//! `size` is the outer half-extent in metres: circle radius, square
//! half-side and triangle circumradius all fit inside a `2 * size` box.
//! The falloff is 1 at the centre, 0 at the edge and outside, with the
//! smooth transition covering the outer 25% of the footprint.

use serde::{Deserialize, Serialize};

/// Sculpt rate while a mouse button is held (metres per second at the centre).
pub const TERRAFORM_RATE_M_PER_S: f32 = 2.0;
/// Smallest brush half-extent (m).
pub const TERRAFORM_MIN_SIZE: f32 = 0.5;
/// Largest brush half-extent (m); deliberately generous.
pub const TERRAFORM_MAX_SIZE: f32 = 500.0;
/// Brush half-extent when the tool is first activated (m).
pub const TERRAFORM_DEFAULT_SIZE: f32 = 6.0;
/// Fraction of the footprint over which the falloff transitions 1 -> 0.
pub const TERRAFORM_EDGE_FALLOFF_FRACTION: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TerraformShape {
    Circle,
    Square,
    Triangle,
}

impl TerraformShape {
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "circle" => Some(Self::Circle),
            "square" => Some(Self::Square),
            "triangle" => Some(Self::Triangle),
            _ => None,
        }
    }

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Triangle => "triangle",
        }
    }
}

/// One frame of sculpting: a signed height delta already scaled by duration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TerraformSegment {
    pub shape: TerraformShape,
    pub center_x: f32,
    pub center_z: f32,
    pub size: f32,
    pub delta_height: f32,
}

impl TerraformSegment {
    #[must_use]
    pub fn new(
        shape: TerraformShape,
        center_x: f32,
        center_z: f32,
        size: f32,
        delta_height: f32,
    ) -> Self {
        Self {
            shape,
            center_x,
            center_z,
            size: size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE),
            delta_height,
        }
    }
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Triangle vertices (pointing -Z) for a circumradius of `size`.
fn triangle_vertices(size: f32) -> [[f32; 2]; 3] {
    let s = size.max(0.0);
    let half_base = s * (0.866_025_4);
    [[0.0, -s], [-half_base, s * 0.5], [half_base, s * 0.5]]
}

/// Signed distance to a triangle (negative inside, positive outside).
fn triangle_signed_distance(px: f32, pz: f32, verts: [[f32; 2]; 3]) -> f32 {
    let inside = |px: f32, pz: f32, a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> bool {
        let sign = |x1: f32, z1: f32, x2: f32, z2: f32, x3: f32, z3: f32| {
            (x1 - x3) * (z2 - z3) - (x2 - x3) * (z1 - z3)
        };
        let d1 = sign(px, pz, a[0], a[1], b[0], b[1]);
        let d2 = sign(px, pz, b[0], b[1], c[0], c[1]);
        let d3 = sign(px, pz, c[0], c[1], a[0], a[1]);
        let neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
        let pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
        !(neg && pos)
    };
    let edge_dist = (0..3)
        .map(|i| {
            let a = verts[i];
            let b = verts[(i + 1) % 3];
            crate::point_to_segment_2d(px, pz, a[0], a[1], b[0], b[1])
        })
        .fold(f32::INFINITY, f32::min);
    if inside(px, pz, verts[0], verts[1], verts[2]) {
        -edge_dist
    } else {
        edge_dist
    }
}

/// Falloff in `[0, 1]` of the brush footprint at world point `(x, z)`.
#[must_use]
pub fn terraform_falloff(
    shape: TerraformShape,
    center_x: f32,
    center_z: f32,
    size: f32,
    x: f32,
    z: f32,
) -> f32 {
    let size = size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
    let dx = x - center_x;
    let dz = z - center_z;
    // Normalized distance outside the shape: <= 0 deep inside, 1+ outside.
    let t: f32 = match shape {
        TerraformShape::Circle => dx.hypot(dz) / size,
        TerraformShape::Square => dx.abs().max(dz.abs()) / size,
        TerraformShape::Triangle => {
            let sd = triangle_signed_distance(dx, dz, triangle_vertices(size));
            // Map signed distance to the same 0..1 scale as the others:
            // the edge band is the outer 25% of the circumradius.
            1.0 + sd / size
        }
    };
    let edge_start = 1.0 - TERRAFORM_EDGE_FALLOFF_FRACTION;
    if t >= 1.0 {
        0.0
    } else if t <= edge_start {
        1.0
    } else {
        smooth01((1.0 - t) / TERRAFORM_EDGE_FALLOFF_FRACTION)
    }
}

/// Applies one segment to a heightfield (heights at `(xs[i], zs[i])`).
/// Heights are clamped to `[min_y, max_y]`; points outside the footprint
/// are left untouched.
pub fn apply_terraform_heights(
    heights: &mut [f32],
    xs: &[f32],
    zs: &[f32],
    segment: &TerraformSegment,
    min_y: f32,
    max_y: f32,
) {
    let (min_y, max_y) = if min_y <= max_y {
        (min_y, max_y)
    } else {
        (max_y, min_y)
    };
    for (i, height) in heights.iter_mut().enumerate() {
        let (Some(&x), Some(&z)) = (xs.get(i), zs.get(i)) else {
            continue;
        };
        let falloff = terraform_falloff(
            segment.shape,
            segment.center_x,
            segment.center_z,
            segment.size,
            x,
            z,
        );
        if falloff <= 0.0 || !height.is_finite() {
            continue;
        }
        *height = (*height + falloff * segment.delta_height).clamp(min_y, max_y);
    }
}

/// Closed outline of the footprint as XZ points (relative offsets), with
/// roughly `segments_per_edge` subdivisions per edge. Used for the
/// viewport preview contour.
#[must_use]
pub fn terraform_outline_points(
    shape: TerraformShape,
    size: f32,
    segments_per_edge: usize,
) -> Vec<[f32; 2]> {
    let size = size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
    let per = segments_per_edge.max(1);
    let mut points = Vec::new();
    match shape {
        TerraformShape::Circle => {
            let total = (per * 4).max(8);
            for i in 0..total {
                let angle = std::f32::consts::TAU * i as f32 / total as f32;
                points.push([angle.cos() * size, angle.sin() * size]);
            }
        }
        TerraformShape::Square => {
            let corners = [[-size, -size], [size, -size], [size, size], [-size, size]];
            for edge in 0..4 {
                let a = corners[edge];
                let b = corners[(edge + 1) % 4];
                for i in 0..per {
                    let t = i as f32 / per as f32;
                    points.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
        }
        TerraformShape::Triangle => {
            let verts = triangle_vertices(size);
            for edge in 0..3 {
                let a = verts[edge];
                let b = verts[(edge + 1) % 3];
                for i in 0..per {
                    let t = i as f32 / per as f32;
                    points.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f32 = 10.0;

    fn seg(shape: TerraformShape, delta: f32) -> TerraformSegment {
        TerraformSegment::new(shape, 0.0, 0.0, S, delta)
    }

    #[test]
    fn falloff_center_is_one_for_all_shapes() {
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            assert_eq!(
                terraform_falloff(shape, 0.0, 0.0, S, 0.0, 0.0),
                1.0,
                "{shape:?} centre"
            );
        }
    }

    #[test]
    fn falloff_edge_is_zero_and_outside_is_zero() {
        // Circle: on the rim and beyond.
        assert_eq!(
            terraform_falloff(TerraformShape::Circle, 0.0, 0.0, S, S, 0.0),
            0.0
        );
        assert_eq!(
            terraform_falloff(TerraformShape::Circle, 0.0, 0.0, S, S * 2.0, 0.0),
            0.0
        );
        // Square: edge midpoint and corner and beyond.
        assert_eq!(
            terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, S, 0.3 * S),
            0.0
        );
        assert_eq!(
            terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, S, S),
            0.0
        );
        assert_eq!(
            terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, -S * 1.5, 0.0),
            0.0
        );
        // Triangle: apex, base midpoint and a far point.
        assert_eq!(
            terraform_falloff(TerraformShape::Triangle, 0.0, 0.0, S, 0.0, -S),
            0.0
        );
        assert_eq!(
            terraform_falloff(TerraformShape::Triangle, 0.0, 0.0, S, 0.0, S * 0.5),
            0.0
        );
        assert_eq!(
            terraform_falloff(TerraformShape::Triangle, 0.0, 0.0, S, S * 3.0, S * 3.0),
            0.0
        );
    }

    #[test]
    fn falloff_interior_plateau_and_smooth_edge() {
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            // Well inside the edge band (75% of the extent) stays at 1.
            assert_eq!(
                terraform_falloff(shape, 0.0, 0.0, S, 0.0, 0.0),
                1.0,
                "{shape:?}"
            );
        }
        let circle_inner = terraform_falloff(TerraformShape::Circle, 0.0, 0.0, S, S * 0.5, 0.0);
        assert_eq!(circle_inner, 1.0);
        let circle_edge_band =
            terraform_falloff(TerraformShape::Circle, 0.0, 0.0, S, S * 0.875, 0.0);
        assert!(
            (circle_edge_band - 0.5).abs() < 1e-4,
            "mid edge band = {circle_edge_band}"
        );
        let square_corner_inner =
            terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, S * 0.9, S * 0.9);
        assert!(square_corner_inner > 0.0 && square_corner_inner < 1.0);
        let tri_inner = terraform_falloff(TerraformShape::Triangle, 0.0, 0.0, S, 0.0, -S * 0.8);
        assert!(
            tri_inner > 0.0 && tri_inner <= 1.0,
            "triangle near apex inside: {tri_inner}"
        );
    }

    #[test]
    fn apply_raises_and_lowers_symmetrically() {
        let xs = [0.0, 0.0, 100.0];
        let zs = [0.0, 5.0, 100.0];
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            let mut up = [0.0_f32; 3];
            apply_terraform_heights(&mut up, &xs, &zs, &seg(shape, 2.0), -100.0, 100.0);
            let mut down = [0.0_f32; 3];
            apply_terraform_heights(&mut down, &xs, &zs, &seg(shape, -2.0), -100.0, 100.0);
            assert_eq!(up[0], 2.0, "{shape:?} centre up");
            assert_eq!(down[0], -2.0, "{shape:?} centre down");
            assert_eq!(up[0] + down[0], 0.0, "{shape:?} symmetric");
            assert_eq!(up[2], 0.0, "{shape:?} far point untouched");
            assert_eq!(down[2], 0.0, "{shape:?} far point untouched");
        }
    }

    #[test]
    fn apply_outside_footprint_never_mutates() {
        let xs = [50.0, -50.0, 0.0];
        let zs = [50.0, 0.0, -50.0];
        let mut heights = [3.0_f32, -1.0, 7.0];
        let before = heights;
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            apply_terraform_heights(&mut heights, &xs, &zs, &seg(shape, 5.0), -100.0, 100.0);
            assert_eq!(heights, before, "{shape:?} outside must not mutate");
        }
    }

    #[test]
    fn apply_clamps_heights() {
        let mut heights = [99.0_f32];
        apply_terraform_heights(
            &mut heights,
            &[0.0],
            &[0.0],
            &seg(TerraformShape::Circle, 50.0),
            -10.0,
            100.0,
        );
        assert_eq!(heights[0], 100.0);
        let mut heights = [-99.0_f32];
        apply_terraform_heights(
            &mut heights,
            &[0.0],
            &[0.0],
            &seg(TerraformShape::Circle, -50.0),
            -10.0,
            100.0,
        );
        assert_eq!(heights[0], -10.0);
    }

    #[test]
    fn outline_is_closed_loop_inside_footprint() {
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            let points = terraform_outline_points(shape, S, 4);
            assert!(!points.is_empty(), "{shape:?}");
            for [x, z] in &points {
                assert!(terraform_falloff(shape, 0.0, 0.0, S, *x, *z) <= 1.0);
                assert!(
                    x.abs() <= S * 1.0001 && z.abs() <= S * 1.0001,
                    "{shape:?} point {x},{z}"
                );
            }
        }
        assert_eq!(
            terraform_outline_points(TerraformShape::Circle, S, 4).len(),
            16
        );
        assert_eq!(
            terraform_outline_points(TerraformShape::Square, S, 3).len(),
            12
        );
        assert_eq!(
            terraform_outline_points(TerraformShape::Triangle, S, 3).len(),
            9
        );
    }

    #[test]
    fn shape_keys_roundtrip() {
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            assert_eq!(TerraformShape::from_key(shape.key()), Some(shape));
        }
        assert_eq!(TerraformShape::from_key("hexagon"), None);
    }
}
