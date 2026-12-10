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
pub const TERRAFORM_DEFAULT_SIZE: f32 = 3.0;
/// Fraction of the footprint over which the falloff transitions 1 -> 0.
pub const TERRAFORM_EDGE_FALLOFF_FRACTION: f32 = 0.25;
/// Brush rotation speed while Q/E is held (rad/s, 90 degrees per second).
/// Q turns counter-clockwise seen from above, E clockwise.
pub const TERRAFORM_ROTATE_SPEED_RAD_PER_S: f32 = std::f32::consts::FRAC_PI_2;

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
    /// Brush rotation about +Y in radians (positive = counter-clockwise
    /// seen from above). `0` for segments recorded before rotation existed.
    #[serde(default)]
    pub rotation: f32,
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
        Self::new_rotated(shape, center_x, center_z, size, delta_height, 0.0)
    }

    #[must_use]
    pub fn new_rotated(
        shape: TerraformShape,
        center_x: f32,
        center_z: f32,
        size: f32,
        delta_height: f32,
        rotation: f32,
    ) -> Self {
        Self {
            shape,
            center_x,
            center_z,
            size: size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE),
            delta_height,
            rotation,
        }
    }
}

/// Rotates an XZ offset about the +Y axis (the same convention as a Y
/// yaw: positive angles turn counter-clockwise seen from above, with
/// -Z north). This is the single rotation every footprint definition
/// (falloff, outline, extents) shares.
fn rotate_offset_y(dx: f32, dz: f32, angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [dx * cos + dz * sin, -dx * sin + dz * cos]
}

/// Brush rotation after rotating in `direction` (+1 Q, -1 E or 0) for
/// `dt` seconds at [`TERRAFORM_ROTATE_SPEED_RAD_PER_S`], wrapped to
/// `[0, TAU)`. Holding a key is just `direction != 0` every frame.
#[must_use]
pub fn terraform_rotation_after(current: f32, direction: f32, dt: f32) -> f32 {
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    (current + direction * TERRAFORM_ROTATE_SPEED_RAD_PER_S * dt).rem_euclid(std::f32::consts::TAU)
}

/// Held-state of the Q/E rotate keys: a key stays active from its
/// keydown until its keyup, OS auto-repeat presses are ignored, and
/// when both are held the most recently pressed one wins — releasing
/// it resumes the other still-held key. Directions never add up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerraformRotateHeld {
    q_held: bool,
    e_held: bool,
    last_is_q: bool,
}

impl TerraformRotateHeld {
    /// Records a keydown (`q = true` for Q, `false` for E). Auto-repeat
    /// events (`repeat = true`) never change the state.
    pub fn press(&mut self, q: bool, repeat: bool) {
        if repeat {
            return;
        }
        if q {
            self.q_held = true;
            self.last_is_q = true;
        } else {
            self.e_held = true;
            self.last_is_q = false;
        }
    }

    /// Records a keyup; the other still-held key (if any) takes over.
    pub fn release(&mut self, q: bool) {
        if q {
            self.q_held = false;
        } else {
            self.e_held = false;
        }
    }

    /// Forgets every held key (tool exit, focus loss, reactivation).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Current rotation direction: +1 (Q), -1 (E) or 0 (none held).
    #[must_use]
    pub fn direction(&self) -> f32 {
        if self.last_is_q && self.q_held {
            1.0
        } else if !self.last_is_q && self.e_held {
            -1.0
        } else if self.q_held {
            1.0
        } else if self.e_held {
            -1.0
        } else {
            0.0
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
    terraform_falloff_rotated(shape, center_x, center_z, size, 0.0, x, z)
}

/// Falloff of a brush rotated by `rotation` about +Y at `(x, z)`: the
/// world offset is un-rotated into shape space and evaluated there, so
/// the support is exactly the rotated outline.
#[must_use]
pub fn terraform_falloff_rotated(
    shape: TerraformShape,
    center_x: f32,
    center_z: f32,
    size: f32,
    rotation: f32,
    x: f32,
    z: f32,
) -> f32 {
    let size = size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
    let [dx, dz] = rotate_offset_y(x - center_x, z - center_z, -rotation);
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
        let falloff = terraform_falloff_rotated(
            segment.shape,
            segment.center_x,
            segment.center_z,
            segment.size,
            segment.rotation,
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
    terraform_outline_points_rotated(shape, size, 0.0, segments_per_edge)
}

/// Outline of a brush rotated by `rotation` about +Y. The points are the
/// unrotated outline turned by the same rotation the falloff un-applies,
/// so preview and sculpted supports coincide at any angle.
#[must_use]
pub fn terraform_outline_points_rotated(
    shape: TerraformShape,
    size: f32,
    rotation: f32,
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
    if rotation == 0.0 {
        return points;
    }
    points
        .iter()
        .map(|&[dx, dz]| rotate_offset_y(dx, dz, rotation))
        .collect()
}

/// Axis-aligned half-extents (X, Z) of the rotated footprint: the box a
/// rotated brush can touch, used to (un)select terrain meshes and to
/// replay recorded segments. Rotation grows a square's box towards its
/// diagonal; circle and triangle stay within `size`.
#[must_use]
pub fn terraform_footprint_half_extents(
    shape: TerraformShape,
    size: f32,
    rotation: f32,
) -> [f32; 2] {
    let size = size.clamp(TERRAFORM_MIN_SIZE, TERRAFORM_MAX_SIZE);
    match shape {
        TerraformShape::Circle => [size, size],
        TerraformShape::Square => {
            let (sin, cos) = rotation.sin_cos();
            let extent = size * (sin.abs() + cos.abs());
            [extent, extent]
        }
        TerraformShape::Triangle => {
            let mut extents = [0.0_f32; 2];
            for [dx, dz] in triangle_vertices(size) {
                let [x, z] = rotate_offset_y(dx, dz, rotation);
                extents[0] = extents[0].max(x.abs());
                extents[1] = extents[1].max(z.abs());
            }
            extents
        }
    }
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
    fn outline_matches_falloff_support() {
        // The preview contour and the sculpted area share one support:
        // outline points sit exactly where the falloff reaches 0, a hair
        // inside still moves terrain and a hair outside never does. This
        // ties `terraform_outline_points` to `terraform_falloff` so their
        // size semantics cannot drift apart per shape.
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            for size in [TERRAFORM_DEFAULT_SIZE, 17.5] {
                assert_eq!(
                    terraform_falloff(shape, 0.0, 0.0, size, 0.0, 0.0),
                    1.0,
                    "{shape:?} centre at size {size}"
                );
                let points = terraform_outline_points(shape, size, 16);
                assert!(!points.is_empty(), "{shape:?} at size {size}");
                for [x, z] in &points {
                    let edge = terraform_falloff(shape, 0.0, 0.0, size, *x, *z);
                    assert!(
                        edge <= 1e-4,
                        "{shape:?} size {size} outline point ({x},{z}) falloff {edge}"
                    );
                    assert!(
                        terraform_falloff(shape, 0.0, 0.0, size, x * 0.99, z * 0.99) > 0.0,
                        "{shape:?} size {size} just inside ({x},{z}) must move"
                    );
                    assert_eq!(
                        terraform_falloff(shape, 0.0, 0.0, size, x * 1.01, z * 1.01),
                        0.0,
                        "{shape:?} size {size} just outside ({x},{z}) must not move"
                    );
                }
                // `size` means the same half-extent on both sides.
                match shape {
                    TerraformShape::Circle => {
                        for [x, z] in &points {
                            assert!(
                                (x.hypot(*z) - size).abs() < 1e-4 * size,
                                "circle outline radius at size {size}"
                            );
                        }
                    }
                    TerraformShape::Square => {
                        for corner in [[size, size], [size, -size], [-size, -size], [-size, size]] {
                            assert!(
                                points.contains(&corner),
                                "square corner {corner:?} at size {size}"
                            );
                        }
                    }
                    TerraformShape::Triangle => {
                        for vertex in [
                            [0.0, -size],
                            [-size * 0.866_025_4, size * 0.5],
                            [size * 0.866_025_4, size * 0.5],
                        ] {
                            assert!(
                                points.iter().any(|p| {
                                    (p[0] - vertex[0]).abs() < 1e-4 * size
                                        && (p[1] - vertex[1]).abs() < 1e-4 * size
                                }),
                                "triangle vertex {vertex:?} at size {size}"
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(TERRAFORM_DEFAULT_SIZE, 3.0);
    }

    #[test]
    fn rotation_swaps_inside_and_outside_square() {
        let quarter_turn = std::f32::consts::FRAC_PI_4;
        // (0.9S, 0.9S): inside the square, outside it turned 45 degrees.
        assert!(terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, 0.9 * S, 0.9 * S) > 0.0);
        assert_eq!(
            terraform_falloff_rotated(
                TerraformShape::Square,
                0.0,
                0.0,
                S,
                quarter_turn,
                0.9 * S,
                0.9 * S
            ),
            0.0
        );
        // (1.2S, 0): outside unrotated, inside the 45-degree diamond
        // whose vertices reach S*sqrt(2) along the axes.
        assert_eq!(
            terraform_falloff(TerraformShape::Square, 0.0, 0.0, S, 1.2 * S, 0.0),
            0.0
        );
        assert!(
            terraform_falloff_rotated(
                TerraformShape::Square,
                0.0,
                0.0,
                S,
                quarter_turn,
                1.2 * S,
                0.0
            ) > 0.0
        );
    }

    #[test]
    fn rotation_turns_triangle_with_its_outline() {
        let quarter_turn = std::f32::consts::FRAC_PI_2;
        // +90 degrees about +Y moves the apex (0,-S) to (-S, 0).
        let outline =
            terraform_outline_points_rotated(TerraformShape::Triangle, S, quarter_turn, 4);
        assert!(
            outline
                .iter()
                .any(|p| (p[0] + S).abs() < 1e-4 * S && p[1].abs() < 1e-4 * S),
            "rotated apex missing: {outline:?}"
        );
        assert_eq!(
            terraform_falloff_rotated(TerraformShape::Triangle, 0.0, 0.0, S, quarter_turn, -S, 0.0),
            0.0,
            "rotated apex is on the support edge"
        );
        assert!(
            terraform_falloff_rotated(
                TerraformShape::Triangle,
                0.0,
                0.0,
                S,
                quarter_turn,
                -0.9 * S,
                0.0
            ) > 0.0,
            "just inside the rotated apex must move"
        );
        // The unrotated apex (0,-S) is outside the rotated triangle.
        assert_eq!(
            terraform_falloff_rotated(TerraformShape::Triangle, 0.0, 0.0, S, quarter_turn, 0.0, -S),
            0.0
        );
        assert!(terraform_falloff(TerraformShape::Triangle, 0.0, 0.0, S, 0.0, -0.9 * S) > 0.0);
    }

    #[test]
    fn rotated_outline_matches_rotated_falloff_support() {
        // Preview and sculpt share the rotation: every rotated outline
        // point is a zero of the rotated falloff, a hair inside moves.
        let rotation = 0.7;
        for shape in [
            TerraformShape::Circle,
            TerraformShape::Square,
            TerraformShape::Triangle,
        ] {
            for [x, z] in terraform_outline_points_rotated(shape, S, rotation, 16) {
                assert!(
                    terraform_falloff_rotated(shape, 0.0, 0.0, S, rotation, x, z) <= 1e-4,
                    "{shape:?} rotated outline point ({x},{z})"
                );
                assert!(
                    terraform_falloff_rotated(shape, 0.0, 0.0, S, rotation, x * 0.99, z * 0.99)
                        > 0.0,
                    "{shape:?} rotated just-inside ({x},{z})"
                );
                assert_eq!(
                    terraform_falloff_rotated(shape, 0.0, 0.0, S, rotation, x * 1.01, z * 1.01),
                    0.0,
                    "{shape:?} rotated just-outside ({x},{z})"
                );
            }
        }
        // Centre keeps full falloff at any angle; a segment recorded in
        // old saves (no rotation field) deserializes as unrotated.
        assert_eq!(
            terraform_falloff_rotated(TerraformShape::Square, 3.0, -2.0, S, rotation, 3.0, -2.0),
            1.0
        );
        let segment: TerraformSegment = serde_json::from_value(serde_json::json!({
            "shape": "square",
            "center_x": 0.0,
            "center_z": 0.0,
            "size": S,
            "delta_height": 1.0
        }))
        .unwrap();
        assert_eq!(segment.rotation, 0.0);
        // Rotated square footprint grows towards its diagonal.
        let extents = terraform_footprint_half_extents(
            TerraformShape::Square,
            S,
            std::f32::consts::FRAC_PI_4,
        );
        assert!((extents[0] - S * std::f32::consts::SQRT_2).abs() < 1e-4 * S);
        assert_eq!(
            terraform_footprint_half_extents(TerraformShape::Circle, S, rotation),
            [S, S]
        );
    }

    #[test]
    fn held_rotation_integrates_speed_times_dt_and_wraps() {
        // 90 degrees per second while held: 0.5 s of Q is a 45-degree turn.
        let start = 0.3;
        let turned = terraform_rotation_after(start, 1.0, 0.5);
        assert!((turned - (start + TERRAFORM_ROTATE_SPEED_RAD_PER_S * 0.5)).abs() < 1e-6);
        // Accumulating frames matches one long hold (no per-event steps).
        let mut angle = start;
        for _ in 0..30 {
            angle = terraform_rotation_after(angle, -1.0, 1.0 / 60.0);
        }
        assert!(
            (angle - terraform_rotation_after(start, -1.0, 0.5)).abs() < 1e-5,
            "frame accumulation {angle}"
        );
        // Wraps into [0, TAU) in both directions.
        let wrapped = terraform_rotation_after(std::f32::consts::TAU - 0.1, 1.0, 1.0);
        assert!((0.0..std::f32::consts::TAU).contains(&wrapped));
        assert!((wrapped - (TERRAFORM_ROTATE_SPEED_RAD_PER_S - 0.1)).abs() < 1e-6);
        let wrapped_back = terraform_rotation_after(0.1, -1.0, 1.0);
        assert!((0.0..std::f32::consts::TAU).contains(&wrapped_back));
        // No direction (or a bogus dt) never moves the brush.
        assert_eq!(terraform_rotation_after(start, 0.0, 1.0), start);
        assert_eq!(terraform_rotation_after(start, 1.0, 0.0), start);
        assert_eq!(terraform_rotation_after(start, 1.0, f32::NAN), start);
    }

    #[test]
    fn held_keys_last_press_wins_and_other_resumes() {
        let mut held = TerraformRotateHeld::default();
        assert_eq!(held.direction(), 0.0);
        held.press(true, false);
        assert_eq!(held.direction(), 1.0, "Q held");
        // OS auto-repeat does not create new presses or flip anything.
        held.press(true, true);
        assert_eq!(held.direction(), 1.0);
        held.press(false, false);
        assert_eq!(held.direction(), -1.0, "E pressed last wins");
        held.press(true, true);
        assert_eq!(held.direction(), -1.0, "Q auto-repeat must not retake");
        held.release(false);
        assert_eq!(held.direction(), 1.0, "Q still held resumes");
        held.release(true);
        assert_eq!(held.direction(), 0.0);
        // Releasing a key that is not held is harmless; clear forgets all.
        held.release(false);
        held.press(false, false);
        held.clear();
        assert_eq!(held.direction(), 0.0);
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
