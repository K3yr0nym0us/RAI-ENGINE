//! Point lights emitted by `MaterialKind::Light` particles.
//!
//! Pure CPU logic: which lights reach the frame (bounded count, chosen by
//! relevance to the camera), which of them get an omnidirectional shadow map,
//! and the six face matrices used to render those depth maps. The GPU side
//! (`vulkan/frame/types.rs` + `forward.frag`) mirrors these constants and the
//! face basis; tests below keep the CPU matrices and the shader contract in
//! sync.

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

/// One `MaterialKind::Light` emitter as seen by the lighting selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLightSource {
    pub id: u64,
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub cast_shadows: bool,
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
        })
        .map(|&light| {
            let distance = (Vec3::from_array(light.position) - camera).length();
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
/// `forward.frag` computes the same uv/depth analytically from the face basis,
/// so writing with this matrix and sampling by the shader's face selection
/// agree exactly.
pub fn cube_face_view_proj(light_position: [f32; 3], range: f32, face: usize) -> [[f32; 4]; 4] {
    let near = POINT_LIGHT_NEAR;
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
    fn cube_face_matrices_map_face_directions_into_clip_space() {
        let light = [1.0, 2.0, 3.0];
        let range = 12.0;
        for face in 0..POINT_SHADOW_FACES {
            let (forward, right, up) = cube_face_basis(face);
            assert!((forward.dot(right)).abs() < 1e-5);
            assert!((forward.dot(up)).abs() < 1e-5);
            let matrix = Mat4::from_cols_array_2d(&cube_face_view_proj(light, range, face));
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
}
