//! Point lights emitted by particle emitters (`MaterialKind::Light` and `MaterialKind::Fire`).
//!
//! Pure CPU logic: which lights reach the frame (bounded count, chosen by
//! relevance to the camera), which of them get an omnidirectional shadow map,
//! the six face matrices used to render those depth maps, and the deterministic
//! fire-light scaling/flicker. The GPU side (`vulkan/frame/types.rs` +
//! `forward.frag`) mirrors these constants and the face basis; tests below keep
//! the CPU matrices and the shader contract in sync.

use glam::{Mat4, Vec3};

/// Bounded number of point lights that can reach the forward shader in a frame.
pub const MAX_ACTIVE_POINT_LIGHTS: usize = 8;
/// Bounded number of active point lights that can cast shadows in a frame.
pub const MAX_SHADOWED_POINT_LIGHTS: usize = 4;
/// Faces per omnidirectional shadow map (2D depth array, 6 layers per light).
pub const POINT_SHADOW_FACES: usize = 6;
/// Side of each light shadow face (px).
pub const POINT_SHADOW_MAP_SIZE: u32 = 512;
/// Near plane of the point-light shadow projection (m).
pub const POINT_LIGHT_NEAR: f32 = 0.05;

/// Reference flame size/rate of the fire preset; a preset-sized flame scales light by 1.
const FIRE_REF_SIZE: f32 = 0.35;
const FIRE_REF_RATE: f32 = 120.0;

/// One emitter (light orb or fire) as seen by the lighting selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLightSource {
    pub id: u64,
    /// Visual light position (fire sways this subtly with flicker).
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub cast_shadows: bool,
    /// Stable position used for ranking and for the shadow map/lookup. Flicker
    /// never moves it, so selection and shadows stay stable frame to frame.
    pub shadow_position: [f32; 3],
    /// Near plane of this light's shadow faces (m); also increases depth precision.
    pub shadow_near: f32,
    /// Casters whose AABB intersects this radius around the light do not cast
    /// shadows for it (fire's logs/lantern; 0 = none).
    pub occluder_radius: f32,
}

/// A source chosen for this frame plus its shadow-map slot (`0..MAX_SHADOWED_POINT_LIGHTS`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectedPointLight {
    pub light: PointLightSource,
    pub shadow_slot: Option<u8>,
}

/// Picks the active lights for a frame: invalid/invisible lights are dropped,
/// the rest are ranked by how much their reach covers the camera (distance
/// minus range, then distance, then id for determinism) and capped to
/// `MAX_ACTIVE_POINT_LIGHTS`. The first `MAX_SHADOWED_POINT_LIGHTS` active
/// lights with `cast_shadows` get a shadow slot.
///
/// Ranking uses `shadow_position` (unflickered anchor), so flicker never swaps
/// lights in or out of the 8 active / 4 shadowed slots.
pub fn select_point_lights(
    sources: &[PointLightSource],
    camera_position: [f32; 3],
) -> Vec<SelectedPointLight> {
    if !camera_position.iter().all(|value| value.is_finite()) {
        return Vec::new();
    }
    let camera = Vec3::from_array(camera_position);
    let mut ranked: Vec<(f32, f32, PointLightSource)> = sources
        .iter()
        .filter(|light| {
            light.intensity.is_finite()
                && light.intensity > 0.0
                && light.range.is_finite()
                && light.range > 1.0e-3
                && light.position.iter().all(|value| value.is_finite())
                && light.shadow_position.iter().all(|value| value.is_finite())
        })
        .map(|&light| {
            let distance = (Vec3::from_array(light.shadow_position) - camera).length();
            (distance - light.range, distance, light)
        })
        .collect();
    ranked.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    });
    let mut next_shadow_slot = 0u8;
    ranked
        .into_iter()
        .take(MAX_ACTIVE_POINT_LIGHTS)
        .map(|(_, _, light)| {
            let shadow_slot = if light.cast_shadows
                && usize::from(next_shadow_slot) < MAX_SHADOWED_POINT_LIGHTS
            {
                let slot = next_shadow_slot;
                next_shadow_slot += 1;
                Some(slot)
            } else {
                None
            };
            SelectedPointLight { light, shadow_slot }
        })
        .collect()
}

/// Face basis `(forward, right, up)` for the six faces of a point light shadow.
///
/// The cube is split by the dominant world axis of the light-to-fragment
/// direction: +X, -X, +Y, -Y, +Z, -Z. `forward` points out of the light along
/// the face, `right`/`up` span the face and are mirrored in `forward.frag`.
pub fn cube_face_basis(face: usize) -> (Vec3, Vec3, Vec3) {
    match face % POINT_SHADOW_FACES {
        0 => (Vec3::X, Vec3::Z, Vec3::Y),
        1 => (Vec3::NEG_X, Vec3::NEG_Z, Vec3::Y),
        2 => (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        3 => (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        4 => (Vec3::Z, Vec3::NEG_X, Vec3::Y),
        _ => (Vec3::NEG_Z, Vec3::X, Vec3::Y),
    }
}

/// View-projection for one face of a point light shadow (Vulkan depth 0..1).
///
/// `forward.frag` computes the same uv/depth analytically from the face basis
/// and the same `near` plane, so writing with this matrix and sampling by the
/// shader's face selection agree exactly.
pub fn cube_face_view_proj(
    light_position: [f32; 3],
    range: f32,
    near: f32,
    face: usize,
) -> [[f32; 4]; 4] {
    let near = if near.is_finite() {
        near.max(POINT_LIGHT_NEAR)
    } else {
        POINT_LIGHT_NEAR
    };
    let far = range.max(near * 2.0);
    let light = Vec3::from_array(light_position);
    let (forward, right, up) = cube_face_basis(face);
    let a = far / (far - near);
    let b = far * near / (far - near);
    // 90° vertical and horizontal FOV: clip.x = dot(p, right), clip.w = dot(p, forward).
    let row0 = [right.x, right.y, right.z, -right.dot(light)];
    let row1 = [up.x, up.y, up.z, -up.dot(light)];
    let row2 = [
        forward.x * a,
        forward.y * a,
        forward.z * a,
        -forward.dot(light) * a - b,
    ];
    let row3 = [forward.x, forward.y, forward.z, -forward.dot(light)];
    let cols = [
        [row0[0], row1[0], row2[0], row3[0]],
        [row0[1], row1[1], row2[1], row3[1]],
        [row0[2], row1[2], row2[2], row3[2]],
        [row0[3], row1[3], row2[3], row3[3]],
    ];
    Mat4::from_cols_array_2d(&cols).to_cols_array_2d()
}

/// Size/rate scale of a fire's light relative to the preset flame (1 at preset).
///
/// `rate` is the effective rate (already reduced by particle LOD), so distant
/// fires also emit proportionally less light.
pub fn fire_light_scale(size: f32, rate: f32) -> f32 {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let rate = if rate.is_finite() { rate.max(0.0) } else { 0.0 };
    let size_factor = (size / FIRE_REF_SIZE).clamp(0.25, 4.0);
    let rate_factor = (rate / FIRE_REF_RATE).sqrt().clamp(0.25, 4.0);
    (size_factor.powf(0.65) * rate_factor.powf(0.35)).clamp(0.25, 4.0)
}

/// Light position at the flame body (rises with velocity/life, never the floor).
pub fn fire_light_body(origin: [f32; 3], velocity_y: f32, life: f32, size: f32) -> [f32; 3] {
    let velocity_y = if velocity_y.is_finite() {
        velocity_y.max(0.0)
    } else {
        0.0
    };
    let life = if life.is_finite() { life.max(0.0) } else { 0.0 };
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let rise = (velocity_y * life * 0.35).clamp(0.0, (size * 2.5).min(1.5));
    [origin[0], origin[1] + rise, origin[2]]
}

/// Reach of a fire light: the configured range scaled gently with flame size.
pub fn fire_light_range(base_range: f32, scale: f32) -> f32 {
    if !base_range.is_finite() || base_range <= 0.0 {
        return 0.0;
    }
    let scale = if scale.is_finite() {
        scale.max(0.0)
    } else {
        1.0
    };
    base_range * (0.75 + 0.25 * scale).clamp(0.5, 2.0)
}

/// Base intensity of a fire light before per-frame flicker.
pub fn fire_light_intensity(base_intensity: f32, scale: f32) -> f32 {
    if !base_intensity.is_finite() || base_intensity <= 0.0 {
        return 0.0;
    }
    let scale = if scale.is_finite() {
        scale.max(0.0)
    } else {
        1.0
    };
    (base_intensity * scale).max(0.0)
}

/// Radius around the flame body whose casters (logs, lantern, host mesh) are
/// excluded from this fire's shadows and clipped by its near plane.
pub fn fire_light_suppression(radius: f32, size: f32) -> f32 {
    let radius = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    radius.max(size * 0.75).clamp(0.12, 1.0)
}

/// Deterministic flicker sample for one fire emitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireFlicker {
    /// Multiplier around 1 for intensity.
    pub intensity: f32,
    /// Per-channel multiplier around 1 for the warm light color.
    pub color: [f32; 3],
    /// Position offset (m) applied only to the visual light position.
    pub position: [f32; 3],
}

fn noise_hash(seed: u64, channel: u64, cell: i64) -> f32 {
    let mut hash = seed
        ^ channel.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (cell as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94D0_49BB_1331_11EB);
    hash ^= hash >> 31;
    ((hash >> 40) as f32) * (1.0 / 16_777_216.0)
}

/// Smooth value noise in `[-1, 1]`, frame-rate independent (pure function of time).
fn smooth_noise(seed: u64, channel: u64, time: f32) -> f32 {
    let position = time.floor();
    let fraction = time - position;
    let blend = fraction * fraction * (3.0 - 2.0 * fraction);
    let cell = position as i64;
    let a = noise_hash(seed, channel, cell);
    let b = noise_hash(seed, channel, cell + 1);
    (a + (b - a) * blend) * 2.0 - 1.0
}

/// Samples smooth deterministic flicker for a fire emitter.
///
/// The result depends only on `(seed, time, amount, sway)` — never on frame
/// rate — and performs no allocation. `amount = 0` returns a neutral sample.
pub fn fire_flicker(seed: u64, time: f32, amount: f32, sway: f32) -> FireFlicker {
    let amount = if amount.is_finite() {
        amount.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if amount <= 0.0 {
        return FireFlicker {
            intensity: 1.0,
            color: [1.0; 3],
            position: [0.0; 3],
        };
    }
    let time = if time.is_finite() { time } else { 0.0 };
    let slow = 0.62 * smooth_noise(seed, 0, time * 5.3) + 0.38 * smooth_noise(seed, 1, time * 11.7);
    let fast =
        0.55 * smooth_noise(seed, 2, time * 13.1) + 0.45 * smooth_noise(seed, 3, time * 23.9);
    let intensity = (1.0 + amount * (0.28 * slow + 0.14 * fast)).max(0.05);
    let warm = smooth_noise(seed, 4, time * 4.1);
    let cool = smooth_noise(seed, 5, time * 7.3);
    let color = [
        (1.0 + amount * 0.06 * warm).max(0.0),
        (1.0 + amount * 0.09 * slow).max(0.0),
        (1.0 + amount * 0.12 * cool).max(0.0),
    ];
    let sway = if sway.is_finite() { sway.max(0.0) } else { 0.0 } * amount;
    let position = [
        sway * 0.7 * smooth_noise(seed, 6, time * 3.7),
        sway * 0.4 * smooth_noise(seed, 7, time * 4.9),
        sway * 0.6 * smooth_noise(seed, 8, time * 4.3),
    ];
    FireFlicker {
        intensity,
        color,
        position,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: u64, position: [f32; 3], range: f32, cast_shadows: bool) -> PointLightSource {
        PointLightSource {
            id,
            position,
            color: [1.0, 1.0, 1.0],
            intensity: 1.0,
            range,
            cast_shadows,
            shadow_position: position,
            shadow_near: POINT_LIGHT_NEAR,
            occluder_radius: 0.0,
        }
    }

    #[test]
    fn selection_caps_active_lights_and_shadowed_lights() {
        let sources: Vec<_> = (0..12)
            .map(|index| {
                source(
                    index,
                    [index as f32, 0.0, 0.0],
                    10.0,
                    index.is_multiple_of(2),
                )
            })
            .collect();
        let selected = select_point_lights(&sources, [0.0, 0.0, 0.0]);
        assert_eq!(selected.len(), MAX_ACTIVE_POINT_LIGHTS);
        let shadowed = selected
            .iter()
            .filter(|light| light.shadow_slot.is_some())
            .count();
        assert_eq!(shadowed, MAX_SHADOWED_POINT_LIGHTS);
        // Shadow slots are dense and unique.
        let mut slots: Vec<u8> = selected
            .iter()
            .filter_map(|light| light.shadow_slot)
            .collect();
        slots.sort_unstable();
        assert_eq!(slots, vec![0, 1, 2, 3]);
    }

    #[test]
    fn selection_prefers_lights_that_reach_the_camera() {
        let sources = vec![
            source(1, [50.0, 0.0, 0.0], 5.0, false),
            source(2, [0.0, 10.0, 0.0], 20.0, false),
            source(3, [3.0, 0.0, 0.0], 2.0, false),
        ];
        let selected = select_point_lights(&sources, [0.0, 0.0, 0.0]);
        let ids: Vec<u64> = selected.iter().map(|light| light.light.id).collect();
        assert_eq!(ids, vec![2, 3, 1]);
    }

    #[test]
    fn selection_drops_invalid_or_invisible_lights() {
        let mut dark = source(1, [0.0, 0.0, 0.0], 5.0, true);
        dark.intensity = 0.0;
        let mut short = source(2, [0.0, 0.0, 0.0], 0.0, true);
        short.intensity = 2.0;
        let mut nan = source(3, [f32::NAN, 0.0, 0.0], 5.0, true);
        nan.intensity = 1.0;
        let valid = source(4, [1.0, 0.0, 0.0], 5.0, true);
        let selected = select_point_lights(&[dark, short, nan, valid], [0.0; 3]);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].light.id, 4);
        assert_eq!(selected[0].shadow_slot, Some(0));
    }

    #[test]
    fn non_shadowed_lights_do_not_consume_shadow_slots() {
        let sources = vec![
            source(1, [0.0, 0.0, 0.0], 5.0, false),
            source(2, [1.0, 0.0, 0.0], 5.0, true),
        ];
        let selected = select_point_lights(&sources, [0.0; 3]);
        assert_eq!(selected[0].shadow_slot, None);
        assert_eq!(selected[1].shadow_slot, Some(0));
    }

    #[test]
    fn flickering_visual_position_does_not_change_selection() {
        let base = |id: u64| source(id, [0.0, 1.0, 0.0], 8.0, true);
        let first: Vec<_> = (0..12).map(base).collect();
        let mut second = first.clone();
        for (index, light) in second.iter_mut().enumerate() {
            // Same stable anchor, slightly swayed visual position and intensity.
            light.position[0] += if index % 2 == 0 { 0.03 } else { -0.03 };
            light.intensity = 1.0 + (index as f32 % 3.0) * 0.1;
        }
        let a: Vec<u64> = select_point_lights(&first, [0.0; 3])
            .iter()
            .map(|light| light.light.id)
            .collect();
        let b: Vec<u64> = select_point_lights(&second, [0.0; 3])
            .iter()
            .map(|light| light.light.id)
            .collect();
        assert_eq!(a, b);
        assert_eq!(a.len(), MAX_ACTIVE_POINT_LIGHTS);
    }

    #[test]
    fn cube_face_matrices_map_face_directions_into_clip_space() {
        let light = [1.0, 2.0, 3.0];
        let range = 12.0;
        for face in 0..POINT_SHADOW_FACES {
            let (forward, right, up) = cube_face_basis(face);
            assert!((forward.dot(right)).abs() < 1e-5);
            assert!((forward.dot(up)).abs() < 1e-5);
            let matrix = Mat4::from_cols_array_2d(&cube_face_view_proj(
                light,
                range,
                POINT_LIGHT_NEAR,
                face,
            ));
            let near_point = Vec3::from_array(light) + forward * POINT_LIGHT_NEAR;
            let clip = matrix * near_point.extend(1.0);
            assert!(clip.w > 0.0);
            assert!((clip.z / clip.w).abs() < 1e-3, "near depth in face {face}");
            let far_point = Vec3::from_array(light) + forward * range;
            let clip = matrix * far_point.extend(1.0);
            assert!(
                (clip.z / clip.w - 1.0).abs() < 1e-3,
                "far depth in face {face}"
            );
            // A point off-axis projects by its right/up components over forward.
            let offset = Vec3::from_array(light) + forward * 4.0 + right * 2.0 + up;
            let clip = matrix * offset.extend(1.0);
            assert!((clip.x / clip.w - 0.5).abs() < 1e-4);
            assert!((clip.y / clip.w - 0.25).abs() < 1e-4);
        }
    }

    #[test]
    fn fire_light_scales_with_flame_size_and_rate() {
        assert!((fire_light_scale(0.35, 120.0) - 1.0).abs() < 1e-5);
        assert!(fire_light_scale(0.7, 120.0) > 1.0);
        assert!(fire_light_scale(0.35, 240.0) > 1.0);
        assert!(fire_light_scale(0.1, 20.0) < 1.0);
        assert_eq!(fire_light_intensity(4.0, 1.0), 4.0);
        assert!(fire_light_intensity(4.0, 2.0) > 4.0);
        assert_eq!(fire_light_range(8.0, 1.0), 8.0);
        assert!(fire_light_range(8.0, 2.0) > 8.0);
        assert_eq!(fire_light_range(0.0, 1.0), 0.0);
    }

    #[test]
    fn fire_light_sits_at_the_flame_body_not_the_floor() {
        let body = fire_light_body([0.0, 0.35, 0.0], 2.4, 0.5, 0.35);
        assert!((body[1] - 0.77).abs() < 1e-4);
        assert_eq!(body[0], 0.0);
        assert_eq!(body[2], 0.0);
        // Suppression covers the flame and never grows past the range cap.
        let near = fire_light_suppression(0.18, 0.35);
        assert!(near >= 0.26);
        assert!(near <= 1.0);
        assert!(fire_light_suppression(0.0, 0.35) >= 0.12);
    }

    #[test]
    fn fire_flicker_is_deterministic_smooth_and_frame_rate_independent() {
        let a = fire_flicker(0x1234, 1.25, 0.5, 0.04);
        let b = fire_flicker(0x1234, 1.25, 0.5, 0.04);
        assert_eq!(a, b);
        let other = fire_flicker(0x5678, 1.25, 0.5, 0.04);
        assert_ne!(a.intensity.to_bits(), other.intensity.to_bits());
        // Nearby times differ only slightly (smooth noise, no per-frame hash jumps).
        let next = fire_flicker(0x1234, 1.25 + 1.0 / 240.0, 0.5, 0.04);
        assert!((next.intensity - a.intensity).abs() < 0.05);
        assert!((next.position[0] - a.position[0]).abs() < 0.01);
        // Independent of step size: the same absolute time gives the same sample.
        let coarse = fire_flicker(0x1234, 1.25, 0.5, 0.04);
        assert_eq!(coarse, a);
    }

    #[test]
    fn fire_flicker_zero_amount_is_neutral_and_clamps_inputs() {
        let neutral = fire_flicker(7, 12.0, 0.0, 0.04);
        assert_eq!(neutral.intensity, 1.0);
        assert_eq!(neutral.color, [1.0; 3]);
        assert_eq!(neutral.position, [0.0; 3]);
        let bad = fire_flicker(7, f32::NAN, 9.0, f32::NAN);
        assert!(bad.intensity.is_finite() && bad.intensity > 0.0);
        assert!(bad.color.iter().all(|value| value.is_finite()));
        assert_eq!(bad.position, [0.0; 3]);
        let strong = fire_flicker(7, 3.0, 1.0, 0.04);
        assert!(strong.intensity > 0.2 && strong.intensity < 1.8);
        assert!(strong.position[0].abs() <= 0.05);
    }
}
