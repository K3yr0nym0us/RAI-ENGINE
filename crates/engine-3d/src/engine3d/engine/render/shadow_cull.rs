//! Which casters each shadow cascade has to draw: pure math, no engine state.
//!
//! A caster matters when its shadow can fall on something the camera shows, so
//! the test volume is a slice of the view frustum swept toward the sun, each box
//! only as far as its shadow takes to reach the bottom of the scene. It is
//! rebuilt from the current camera every frame, so turning cannot outrun it.

use glam::{Vec3, Vec4};

use crate::engine3d::config_3d::lod_transition::fresh_level;
use crate::engine3d::config_3d::shadow_cascades::{CascadeCamera, slice_corners};
use crate::engine3d::particles::light::{
    MAX_SHADOWED_POINT_LIGHTS, POINT_LIGHT_NEAR, SelectedPointLight, cube_face_basis,
};

/// Widens the view frustum: TAA jitter and a margin at the screen edges.
const FOV_MARGIN: f32 = 1.1;
/// Added around the volume: PCF taps and the normal bias reach past a pixel.
const PAD_M: f32 = 2.0;
/// Vegetation whose radius is below these texels leaves the far cascades.
const TINY_RADIUS_TEXELS: f32 = 2.0;
/// Instances drawn along rather than splitting a run into two draws.
const MERGE_GAP: u32 = 16;
/// Six faces plus at most one side per frustum edge.
const MAX_PLANES: usize = 18;

/// Corners of the faces, in the order of [`slice_corners`]: near, far, left,
/// right, bottom and top.
const FACES: [[usize; 4]; 6] = [
    [0, 1, 3, 2],
    [4, 5, 7, 6],
    [0, 2, 6, 4],
    [1, 3, 7, 5],
    [0, 1, 5, 4],
    [2, 3, 7, 6],
];

/// The two corners of every edge and the two faces that share it.
const EDGES: [(usize, usize, usize, usize); 12] = [
    (0, 1, 0, 4),
    (1, 3, 0, 3),
    (3, 2, 0, 5),
    (2, 0, 0, 2),
    (4, 5, 1, 4),
    (5, 7, 1, 3),
    (7, 6, 1, 5),
    (6, 4, 1, 2),
    (0, 4, 2, 4),
    (1, 5, 3, 4),
    (3, 7, 3, 5),
    (2, 6, 2, 5),
];

/// Convex volume holding every caster of a frustum slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CasterVolume {
    /// Inward planes of the slice and of the sides of the sweep.
    planes: [Vec4; MAX_PLANES],
    /// How much each plane gives way per metre swept.
    give: [f32; MAX_PLANES],
    len: usize,
    reach: f32,
    /// Height gained per metre toward the sun.
    rise: f32,
    /// Lowest point that can receive a shadow.
    floor: f32,
}

impl CasterVolume {
    /// Sweeps the box of `corners` up to `reach` metres toward `light_dir`,
    /// over receivers no lower than `floor`.
    pub fn new(corners: &[Vec3; 8], light_dir: Vec3, reach: f32, floor: f32) -> Self {
        let light = light_dir.normalize_or_zero();
        let mut volume = Self {
            planes: [Vec4::ZERO; MAX_PLANES],
            give: [0.0; MAX_PLANES],
            len: 0,
            reach: reach.max(0.0),
            rise: light.y,
            floor: floor - PAD_M,
        };
        let inside = corners.iter().copied().sum::<Vec3>() / 8.0;
        let inward = |normal: Vec3, on_plane: Vec3| {
            if normal.dot(inside - on_plane) < 0.0 {
                -normal
            } else {
                normal
            }
        };
        // Whether each face stays put when swept; the others move with the sun.
        let mut still = [true; 6];
        for (face, &[a, b, _, d]) in FACES.iter().enumerate() {
            let origin = corners[a];
            let normal = (corners[b] - origin)
                .cross(corners[d] - origin)
                .normalize_or_zero();
            if normal == Vec3::ZERO {
                continue;
            }
            let normal = inward(normal, origin);
            let along = normal.dot(light);
            still[face] = along >= 0.0;
            volume.push(normal, origin, (-along).max(0.0));
        }
        // Sides of the sweep, along the edges of the silhouette seen by the sun.
        for &(a, b, first, second) in &EDGES {
            if still[first] == still[second] {
                continue;
            }
            let origin = corners[a];
            let normal = (corners[b] - origin).cross(light).normalize_or_zero();
            if normal != Vec3::ZERO {
                volume.push(inward(normal, origin), origin, 0.0);
            }
        }
        volume
    }

    fn push(&mut self, normal: Vec3, on_plane: Vec3, give: f32) {
        self.planes[self.len] = normal.extend(PAD_M - normal.dot(on_plane));
        self.give[self.len] = give;
        self.len += 1;
    }

    pub fn intersects_aabb(&self, center: Vec3, half: Vec3) -> bool {
        let sweep = if self.rise > 1e-3 {
            ((center.y + half.y - self.floor) / self.rise).clamp(0.0, self.reach)
        } else {
            self.reach
        };
        self.planes[..self.len]
            .iter()
            .zip(&self.give)
            .all(|(plane, give)| {
                let normal = plane.truncate();
                normal.dot(center) + plane.w + sweep * give >= -normal.abs().dot(half)
            })
    }
}

/// What one cascade draws.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CascadeCull {
    pub volume: CasterVolume,
    /// Coarsest detail its receivers are drawn with; casters need no more.
    pub level: u8,
    /// Vegetation smaller than this casts nothing visible in it.
    pub min_radius: f32,
}

/// Caster culling of a frame. The default draws no casters.
#[derive(Default)]
pub(crate) struct ShadowCulling {
    /// Every cascade together, for what is collected before them.
    pub union: Option<CasterVolume>,
    pub cascades: Vec<CascadeCull>,
}

impl ShadowCulling {
    /// `splits` and `extents` hold one entry per drawn cascade; `thresholds`
    /// are the LOD distances, empty with the LOD off. `floor` is the lowest point
    /// that can receive a shadow.
    pub fn new(
        camera: &CascadeCamera,
        splits: &[f32],
        extents: &[f32],
        map_size: u32,
        light_dir: Vec3,
        reach: f32,
        floor: f32,
        thresholds: &[f32],
    ) -> Self {
        let tan = camera.tan_half_fov_y * FOV_MARGIN;
        // Cascades are picked by distance to the eye, slices are cut by depth:
        // at the corners of the screen a distance is reached at less depth.
        let corner_cos = (1.0 + tan * tan * (1.0 + camera.aspect * camera.aspect))
            .sqrt()
            .recip();
        let volume = |near: f32, far: f32| {
            let corners = slice_corners(
                camera.eye,
                camera.forward,
                camera.right,
                camera.up,
                tan,
                camera.aspect,
                near,
                far,
            );
            CasterVolume::new(&corners, light_dir, reach, floor)
        };
        let mut previous = None;
        let cascades = splits
            .iter()
            .zip(extents)
            .map(|(&split, &extent)| {
                let near = previous.map_or(camera.near, |edge: f32| edge * corner_cos);
                // Levels 1 and 2 only: billboards cast nothing.
                let level = previous.map_or(0, |edge| {
                    fresh_level(edge, &thresholds[..thresholds.len().min(2)]) as u8
                });
                previous = Some(split);
                let texel = 2.0 * extent / map_size.max(1) as f32;
                CascadeCull {
                    volume: volume(near, split),
                    level,
                    min_radius: if level > 0 {
                        TINY_RADIUS_TEXELS * texel
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        Self {
            union: splits.last().map(|&far| volume(camera.near, far)),
            cascades,
        }
    }
}

/// Reach of one shadowed point light: used to collect casters near it and to
/// reject draw ranges that cannot appear on one of its shadow faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PointLightCull {
    pub position: Vec3,
    pub range: f32,
    pub near: f32,
    /// Casters intersecting this sphere around the light are host geometry
    /// (fire logs/lantern) and are not drawn into its shadow map.
    pub occluder_radius: f32,
}

impl PointLightCull {
    pub fn new(position: Vec3, range: f32, near: f32, occluder_radius: f32) -> Self {
        Self {
            position,
            range: range.max(0.0),
            near: if near.is_finite() {
                near.max(POINT_LIGHT_NEAR)
            } else {
                POINT_LIGHT_NEAR
            },
            occluder_radius: if occluder_radius.is_finite() {
                occluder_radius.max(0.0)
            } else {
                0.0
            },
        }
    }

    pub fn from_source(light: &crate::engine3d::particles::light::PointLightSource) -> Self {
        Self::new(
            Vec3::from_array(light.shadow_position),
            light.range,
            light.shadow_near,
            light.occluder_radius,
        )
    }

    /// Whether the light's range sphere intersects the AABB. A caster whose
    /// AABB reaches into the occluder sphere is the light's host and is skipped.
    pub fn intersects_aabb(&self, center: Vec3, half: Vec3) -> bool {
        if !self.range.is_finite() || self.range <= 0.0 {
            return false;
        }
        let abs_half = half.abs();
        let closest = self.position.clamp(center - abs_half, center + abs_half);
        let distance_sq = (closest - self.position).length_squared();
        if self.occluder_radius > 0.0 && distance_sq < self.occluder_radius * self.occluder_radius {
            return false;
        }
        distance_sq <= self.range * self.range
    }

    /// Conservative test of the 90° face frustum of `face` against the AABB.
    /// Mirrors the shader's dominant-axis face selection.
    pub fn face_intersects_aabb(&self, face: usize, center: Vec3, half: Vec3) -> bool {
        if !self.intersects_aabb(center, half) {
            return false;
        }
        let (forward, right, up) = cube_face_basis(face);
        let abs_half = half.abs();
        let rel = center - self.position;
        let z = rel.dot(forward);
        let ez = forward.dot(abs_half);
        let z_hi = z + ez;
        if z_hi <= self.near || z - ez >= self.range {
            return false;
        }
        let x = rel.dot(right);
        let ex = right.dot(abs_half);
        let y = rel.dot(up);
        let ey = up.dot(abs_half);
        x - ex <= z_hi && x + ex >= -z_hi && y - ey <= z_hi && y + ey >= -z_hi
    }
}

/// Culling data of the shadowed point lights, indexed by `shadow_slot`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PointLightCulling {
    lights: [Option<PointLightCull>; MAX_SHADOWED_POINT_LIGHTS],
}

impl PointLightCulling {
    pub fn from_selected(selected: &[SelectedPointLight]) -> Self {
        let mut culling = Self::default();
        for light in selected {
            let Some(slot) = light.shadow_slot else {
                continue;
            };
            if let Some(entry) = culling.lights.get_mut(usize::from(slot)) {
                *entry = Some(PointLightCull::from_source(&light.light));
            }
        }
        culling
    }

    #[cfg(test)]
    pub fn set(&mut self, slot: usize, position: Vec3, range: f32) {
        if let Some(entry) = self.lights.get_mut(slot) {
            *entry = Some(PointLightCull::new(position, range, POINT_LIGHT_NEAR, 0.0));
        }
    }

    pub fn get(&self, slot: usize) -> Option<&PointLightCull> {
        self.lights.get(slot).and_then(Option::as_ref)
    }

    pub fn is_empty(&self) -> bool {
        self.lights.iter().all(Option::is_none)
    }

    /// Whether any shadowed light range reaches the AABB.
    pub fn intersects_aabb(&self, center: Vec3, half: Vec3) -> bool {
        self.lights
            .iter()
            .flatten()
            .any(|light| light.intersects_aabb(center, half))
    }
}

/// A run of instances of a caster batch that lie in the same area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CasterRange {
    pub start: u32,
    pub count: u32,
    pub center: Vec3,
    pub half: Vec3,
    /// Size of the largest instance; infinite for what is never dropped.
    pub radius: f32,
}

/// Adds a range, growing the last one when it continues it.
pub(crate) fn push_range(ranges: &mut Vec<CasterRange>, range: CasterRange) {
    match ranges.last_mut() {
        Some(last)
            if last.start + last.count == range.start
                && last.center == range.center
                && last.half == range.half
                && last.radius == range.radius =>
        {
            last.count += range.count;
        }
        _ => ranges.push(range),
    }
}

/// Emits `(first, count)` for the instances of `ranges` accepted by `wanted`,
/// merging neighbouring runs that are at most `MERGE_GAP` apart.
pub(crate) fn caster_spans_where(
    ranges: &[CasterRange],
    wanted: impl Fn(&CasterRange) -> bool,
    mut emit: impl FnMut(u32, u32),
) {
    let mut open: Option<(u32, u32)> = None;
    for range in ranges.iter().filter(|range| wanted(range)) {
        let end = range.start + range.count;
        match &mut open {
            Some((_, last)) if range.start <= *last + MERGE_GAP => *last = end,
            _ => {
                if let Some((first, last)) = open.replace((range.start, end)) {
                    emit(first, last - first);
                }
            }
        }
    }
    if let Some((first, last)) = open {
        emit(first, last - first);
    }
}

/// Emits `(first, count)` for the instances of a batch `cascade` draws.
/// `ranges` are in instance order.
pub(crate) fn caster_spans(
    ranges: &[CasterRange],
    cascade: &CascadeCull,
    emit: impl FnMut(u32, u32),
) {
    caster_spans_where(
        ranges,
        |range| {
            range.radius >= cascade.min_radius
                && cascade.volume.intersects_aabb(range.center, range.half)
        },
        emit,
    );
}

/// Emits `(first, count)` of a caster batch that can project onto `face` of a
/// shadowed point light.
pub(crate) fn point_light_spans(
    ranges: &[CasterRange],
    light: &PointLightCull,
    face: usize,
    emit: impl FnMut(u32, u32),
) {
    caster_spans_where(
        ranges,
        |range| light.face_intersects_aabb(face, range.center, range.half),
        emit,
    );
}

/// Emits contiguous instance runs `(first, count)` of `bounds` that can
/// project onto `face` of a shadowed point light (skinned casters).
pub(crate) fn face_instance_runs(
    bounds: &[(Vec3, Vec3)],
    light: &PointLightCull,
    face: usize,
    mut emit: impl FnMut(u32, u32),
) {
    let mut open: Option<(u32, u32)> = None;
    for (index, &(center, half)) in bounds.iter().enumerate() {
        if light.face_intersects_aabb(face, center, half) {
            match &mut open {
                Some((_, count)) => *count += 1,
                None => open = Some((index as u32, 1)),
            }
        } else if let Some((first, count)) = open.take() {
            emit(first, count);
        }
    }
    if let Some((first, count)) = open {
        emit(first, count);
    }
}

#[cfg(test)]
mod tests;
