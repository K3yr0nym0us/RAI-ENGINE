//! Boolean cut of figures and merged entities (pure CPU geometry).
//!
//! The cut prism is built in world space from the requested shape, normal and
//! depth, transformed into the object's local space and subtracted with
//! Manifold. The result keeps the object's local origin, materials and part
//! boxes, so the same entity can be updated in place.

use std::sync::atomic::AtomicBool;

use glam::{DMat3, DMat4, DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::data::{MergedMesh, SculptOrigin};
use super::sources::merged_solid;
use super::union::{Material, SourceSolid, SourceTriangle, subtract_solid_with_progress};
use crate::engine3d::ecs::Transform;

/// Segments of the circular cut outline.
pub const CUT_CIRCLE_SEGMENTS: usize = 48;
/// Smallest accepted cut size, in world metres.
pub const CUT_MIN_SIZE: f32 = 0.01;
/// Largest accepted cut size, in world metres.
pub const CUT_MAX_SIZE: f32 = 1000.0;
/// Distance the cutter starts outside the surface to avoid coplanar faces.
const CUT_MARGIN: f32 = 0.002;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutShape {
    Circle,
    Square,
    Rectangle,
    Triangle,
}

impl CutShape {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "circle" => Ok(Self::Circle),
            "square" => Ok(Self::Square),
            "rectangle" => Ok(Self::Rectangle),
            "triangle" => Ok(Self::Triangle),
            other => Err(format!(
                "Invalid cut shape '{other}': use circle, square, rectangle or triangle"
            )),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::Rectangle => "rectangle",
            Self::Triangle => "triangle",
        }
    }

    /// Effective `(width, height)` of the shape; circle and square ignore height.
    fn extent(self, width: f32, height: f32) -> (f32, f32) {
        match self {
            Self::Circle | Self::Square => (width, width),
            Self::Rectangle | Self::Triangle => (width, height),
        }
    }
}

/// Validated geometric request for one cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutGeometry {
    pub shape: CutShape,
    pub position: Vec3,
    /// Unit cut direction, pointing into the object.
    pub normal: Vec3,
    pub width: f32,
    pub height: f32,
    /// Depth into the object from `position`; `None` cuts through.
    pub depth: Option<f32>,
    pub rotation_degrees: f32,
}

impl CutGeometry {
    pub fn validated(self) -> Result<Self, String> {
        let position = self.position;
        if !position.is_finite() {
            return Err("Cut position must be finite".into());
        }
        let normal = self
            .normal
            .try_normalize()
            .ok_or("Cut normal must be a non-zero finite vector")?;
        if !normal.is_finite() {
            return Err("Cut normal must be finite".into());
        }
        let size_ok =
            |value: f32| value.is_finite() && value >= CUT_MIN_SIZE && value <= CUT_MAX_SIZE;
        if !size_ok(self.width) {
            return Err(format!(
                "Cut width must be between {CUT_MIN_SIZE} and {CUT_MAX_SIZE} metres"
            ));
        }
        if matches!(self.shape, CutShape::Rectangle | CutShape::Triangle) && !size_ok(self.height) {
            return Err(format!(
                "Cut height must be between {CUT_MIN_SIZE} and {CUT_MAX_SIZE} metres"
            ));
        }
        if !self.rotation_degrees.is_finite() {
            return Err("Cut rotation must be finite".into());
        }
        if let Some(depth) = self.depth {
            if !depth.is_finite() || depth < CUT_MIN_SIZE || depth > CUT_MAX_SIZE {
                return Err(format!(
                    "Cut depth must be between {CUT_MIN_SIZE} and {CUT_MAX_SIZE} metres"
                ));
            }
        }
        Ok(Self {
            shape: self.shape,
            position,
            normal,
            width: self.width,
            height: self.shape.extent(self.width, self.height).1,
            depth: self.depth,
            rotation_degrees: self.rotation_degrees,
        })
    }
}

/// Right-handed basis `(u, v, n)` with `u × v = n`.
pub fn cut_basis(normal: Vec3) -> Option<(Vec3, Vec3, Vec3)> {
    let n = normal.try_normalize()?;
    let reference = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = reference.cross(n).normalize();
    let v = n.cross(u);
    Some((u, v, n))
}

/// Unrotated convex polygon of the shape, counter-clockwise in `(u, v)`.
fn outline_unrotated(shape: CutShape, width: f32, height: f32) -> Vec<[f32; 2]> {
    let (w, h) = shape.extent(width, height);
    let (hw, hh) = (w * 0.5, h * 0.5);
    match shape {
        CutShape::Circle => (0..CUT_CIRCLE_SEGMENTS)
            .map(|i| {
                let angle = std::f32::consts::TAU * i as f32 / CUT_CIRCLE_SEGMENTS as f32;
                [angle.cos() * hw, angle.sin() * hw]
            })
            .collect(),
        CutShape::Square | CutShape::Rectangle => {
            vec![[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]]
        }
        CutShape::Triangle => vec![[-hw, -hh], [hw, -hh], [0.0, hh]],
    }
}

/// Polygon outline rotated about the cut normal, counter-clockwise.
pub fn cut_outline(
    shape: CutShape,
    width: f32,
    height: f32,
    rotation_degrees: f32,
) -> Vec<[f32; 2]> {
    let unrotated = outline_unrotated(shape, width, height);
    rotate_outline(&unrotated, rotation_degrees)
}

fn rotate_outline(points: &[[f32; 2]], rotation_degrees: f32) -> Vec<[f32; 2]> {
    let (sin, cos) = rotation_degrees.to_radians().sin_cos();
    points
        .iter()
        .map(|&[x, y]| [x * cos - y * sin, x * sin + y * cos])
        .collect()
}

fn local_bounds_world_projection(mesh: &MergedMesh, matrix: DMat4, normal: DVec3) -> (f32, f32) {
    let (min, max) = mesh.bounds();
    let (min, max) = (min.as_dvec3(), max.as_dvec3());
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for ix in 0..2 {
        for iy in 0..2 {
            for iz in 0..2 {
                let corner = DVec3::new(
                    if ix == 0 { min.x } else { max.x },
                    if iy == 0 { min.y } else { max.y },
                    if iz == 0 { min.z } else { max.z },
                );
                let world = matrix.transform_point3(corner);
                let projection = world.dot(normal) as f32;
                low = low.min(projection);
                high = high.max(projection);
            }
        }
    }
    (low, high)
}

fn cut_world_range(
    mesh: &MergedMesh,
    matrix: DMat4,
    position: DVec3,
    normal: DVec3,
    depth: Option<f32>,
) -> (f64, f64) {
    let along = position.dot(normal);
    match depth {
        Some(depth) => (along - f64::from(CUT_MARGIN), along + f64::from(depth)),
        None => {
            let (low, high) = local_bounds_world_projection(mesh, matrix, normal);
            (
                f64::from(low) - f64::from(CUT_MARGIN),
                f64::from(high) + f64::from(CUT_MARGIN),
            )
        }
    }
}

/// World projection range `(start, end)` of the cutter along `normal`.
pub fn cut_extrusion_range(
    mesh: &MergedMesh,
    transform: &Transform,
    position: Vec3,
    normal: Vec3,
    depth: Option<f32>,
) -> Option<(f32, f32)> {
    let scale = transform.scale.as_dvec3();
    if scale.abs().min_element() < 1e-4 {
        return None;
    }
    let normal = normal.try_normalize()?;
    let rotation = transform.rotation.as_dquat().normalize();
    let matrix =
        DMat4::from_scale_rotation_translation(scale, rotation, transform.position.as_dvec3());
    let (start, end) = cut_world_range(mesh, matrix, position.as_dvec3(), normal.as_dvec3(), depth);
    (start.is_finite() && end.is_finite() && end > start).then_some((start as f32, end as f32))
}

fn clip_polygon(poly: &mut Vec<Vec3>, plane_normal: Vec3, plane_offset: f32) -> bool {
    const EPS: f32 = 1e-5;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let da = plane_normal.dot(a) - plane_offset;
        let db = plane_normal.dot(b) - plane_offset;
        let (a_inside, b_inside) = (da >= -EPS, db >= -EPS);
        if a_inside {
            out.push(a);
        }
        if a_inside != b_inside {
            let denom = da - db;
            if denom.abs() > 1e-8 {
                let t = (da / denom).clamp(0.0, 1.0);
                out.push(a.lerp(b, t));
            }
        }
    }
    *poly = out;
    !poly.is_empty()
}

/// `true` when the cutter prism overlaps the surface of `mesh` under `transform`.
pub fn cut_intersects_mesh(mesh: &MergedMesh, transform: &Transform, cut: &CutGeometry) -> bool {
    let Ok(cut) = cut.validated() else {
        return false;
    };
    let scale = transform.scale.as_dvec3();
    if scale.abs().min_element() < 1e-4 {
        return false;
    }
    let Some((u, v, n)) = cut_basis(cut.normal) else {
        return false;
    };
    let rotation = transform.rotation.as_dquat().normalize();
    let matrix =
        DMat4::from_scale_rotation_translation(scale, rotation, transform.position.as_dvec3());
    let (start, end) = cut_world_range(
        mesh,
        matrix,
        cut.position.as_dvec3(),
        n.as_dvec3(),
        cut.depth,
    );
    let along = cut.position.dot(n);
    let (t0, t1) = (start as f32 - along, end as f32 - along);
    if !t0.is_finite() || !t1.is_finite() || t1 <= t0 {
        return false;
    }
    let outline = rotate_outline(
        &outline_unrotated(cut.shape, cut.width, cut.height),
        cut.rotation_degrees,
    );
    if outline.len() < 3 {
        return false;
    }
    let mut planes = Vec::with_capacity(outline.len() + 2);
    planes.push((n, along + t0));
    planes.push((-n, -(along + t1)));
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let edge = [b[0] - a[0], b[1] - a[1]];
        let len = edge[0].hypot(edge[1]);
        if len < 1e-6 {
            continue;
        }
        let left = [-edge[1] / len, edge[0] / len];
        let side_normal = u * left[0] + v * left[1];
        if side_normal.length_squared() < 1e-8 {
            continue;
        }
        let point = cut.position + u * a[0] + v * a[1];
        planes.push((side_normal, side_normal.dot(point)));
    }
    let (mut prism_min, mut prism_max) =
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for t in [t0, t1] {
        for point in &outline {
            let world = cut.position + u * point[0] + v * point[1] + n * t;
            prism_min = prism_min.min(world);
            prism_max = prism_max.max(world);
        }
    }
    let (local_min, local_max) = mesh.bounds();
    let (mut mesh_min, mut mesh_max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for ix in 0..2 {
        for iy in 0..2 {
            for iz in 0..2 {
                let corner = DVec3::new(
                    f64::from(if ix == 0 { local_min.x } else { local_max.x }),
                    f64::from(if iy == 0 { local_min.y } else { local_max.y }),
                    f64::from(if iz == 0 { local_min.z } else { local_max.z }),
                );
                let world = matrix.transform_point3(corner).as_vec3();
                mesh_min = mesh_min.min(world);
                mesh_max = mesh_max.max(world);
            }
        }
    }
    if mesh_max.x < prism_min.x
        || mesh_min.x > prism_max.x
        || mesh_max.y < prism_min.y
        || mesh_min.y > prism_max.y
        || mesh_max.z < prism_min.z
        || mesh_min.z > prism_max.z
    {
        return false;
    }
    let mut poly = Vec::with_capacity(8);
    for sub in &mesh.submeshes {
        let world: Vec<Vec3> = sub
            .positions
            .iter()
            .map(|p| {
                matrix
                    .transform_point3(Vec3::from_array(*p).as_dvec3())
                    .as_vec3()
            })
            .collect();
        for tri in sub.indices.chunks_exact(3) {
            let a = world[tri[0] as usize];
            let b = world[tri[1] as usize];
            let c = world[tri[2] as usize];
            let tri_min = a.min(b).min(c);
            let tri_max = a.max(b).max(c);
            if tri_max.x < prism_min.x
                || tri_min.x > prism_max.x
                || tri_max.y < prism_min.y
                || tri_min.y > prism_max.y
                || tri_max.z < prism_min.z
                || tri_min.z > prism_max.z
            {
                continue;
            }
            poly.clear();
            poly.extend_from_slice(&[a, b, c]);
            let mut inside = true;
            for &(plane_normal, plane_offset) in &planes {
                if !clip_polygon(&mut poly, plane_normal, plane_offset) {
                    inside = false;
                    break;
                }
            }
            if inside {
                return true;
            }
        }
    }
    false
}

/// Material repeat used for the interior faces of the cut (material 0).
fn cut_repeat(mesh: &MergedMesh) -> [f32; 2] {
    if let Some(sub) = mesh.submeshes.first() {
        return [
            sub.texture_repeat[0].max(0.001),
            sub.texture_repeat[1].max(0.001),
        ];
    }
    match &mesh.origin {
        Some(SculptOrigin::Figure(shape)) => [
            shape.texture_repeat[0].max(0.001),
            shape.texture_repeat[1].max(0.001),
        ],
        _ => [1.0, 1.0],
    }
}

fn world_cutter(
    mesh: &MergedMesh,
    transform: &Transform,
    cut: &CutGeometry,
) -> Result<SourceSolid, String> {
    let scale = transform.scale.as_dvec3();
    let rotation = transform.rotation.as_dquat().normalize();
    let position = transform.position.as_dvec3();
    if scale.abs().min_element() < 1e-4 {
        return Err("The entity has zero size".into());
    }
    let matrix = DMat4::from_scale_rotation_translation(scale, rotation, position);
    let (u, v, n) = cut_basis(cut.normal).ok_or("Cut normal must be non-zero")?;
    let (n64, p64) = (n.as_dvec3(), cut.position.as_dvec3());
    let (start, end) = cut_world_range(mesh, matrix, p64, n64, cut.depth);
    let length = (end - start) as f32;
    if !length.is_finite() || length <= 0.0 {
        return Err("The cut has no depth".into());
    }
    let along = p64.dot(n64) as f32;
    let origin = cut.position + n * (((start + end) * 0.5) as f32 - along);
    let bottom_at = -length * 0.5;
    let top_at = length * 0.5;
    let (w, h) = cut.shape.extent(cut.width, cut.height);
    let repeat = cut_repeat(mesh);
    let unrotated = outline_unrotated(cut.shape, cut.width, cut.height);
    let rotated = rotate_outline(&unrotated, cut.rotation_degrees);
    let count = rotated.len();
    let world_at = |point: [f32; 2], t: f32| origin + u * point[0] + v * point[1] + n * t;
    let cap_uv = |point: [f32; 2]| {
        [
            (point[0] / w.max(1e-6) + 0.5) * repeat[0],
            (point[1] / h.max(1e-6) + 0.5) * repeat[1],
        ]
    };
    let triangle = |p: [DVec3; 3], normal: [DVec3; 3], uv: [DVec2; 3]| SourceTriangle {
        p,
        n: normal,
        uv,
        material: 0,
    };
    let n_pos = n.as_dvec3();
    let n_neg = -n_pos;
    let mut triangles = Vec::with_capacity(count * 4 + 4);
    // Caps: fan from vertex 0 (all shapes are convex).
    for i in 1..count - 1 {
        let [a, b, c] = [0, i, i + 1];
        let top = [a, b, c].map(|k| world_at(rotated[k], top_at).as_dvec3());
        let top_uv = [a, b, c].map(|k| {
            let uv = cap_uv(unrotated[k]);
            DVec2::new(uv[0] as f64, uv[1] as f64)
        });
        triangles.push(triangle(top, [n_pos; 3], top_uv));
        let bottom = [0, i + 1, i].map(|k| world_at(rotated[k], bottom_at).as_dvec3());
        let bottom_uv = [0, i + 1, i].map(|k| {
            let uv = cap_uv(unrotated[k]);
            DVec2::new(uv[0] as f64, uv[1] as f64)
        });
        triangles.push(triangle(bottom, [n_neg; 3], bottom_uv));
    }
    // Sides: rings around the outline extruded along the cut normal.
    let mut arc = 0.0_f32;
    for i in 0..count {
        let j = (i + 1) % count;
        let (pi, pj) = (rotated[i], rotated[j]);
        let edge = (pj[0] - pi[0]).hypot(pj[1] - pi[1]);
        let u0 = arc / w.max(1e-6) * repeat[0];
        arc += edge;
        let u1 = arc / w.max(1e-6) * repeat[0];
        let v_top = length / w.max(1e-6) * repeat[1];
        let bi = world_at(pi, bottom_at).as_dvec3();
        let bj = world_at(pj, bottom_at).as_dvec3();
        let ti = world_at(pi, top_at).as_dvec3();
        let tj = world_at(pj, top_at).as_dvec3();
        let (ni, nj) = if cut.shape == CutShape::Circle {
            let radial = |point: [f32; 2]| {
                let len = point[0].hypot(point[1]).max(1e-6);
                (u * (point[0] / len) + v * (point[1] / len))
                    .normalize_or(n)
                    .as_dvec3()
            };
            (radial(pi), radial(pj))
        } else {
            let len = edge.max(1e-6);
            let outward = (u * (pj[1] - pi[1]) / len - v * (pj[0] - pi[0]) / len)
                .normalize_or(n)
                .as_dvec3();
            (outward, outward)
        };
        let uv = |uu: f32, vv: f32| DVec2::new(uu as f64, vv as f64);
        triangles.push(triangle(
            [bi, bj, tj],
            [ni, nj, nj],
            [uv(u0, 0.0), uv(u1, 0.0), uv(u1, v_top)],
        ));
        triangles.push(triangle(
            [bi, tj, ti],
            [ni, nj, ni],
            [uv(u0, 0.0), uv(u1, v_top), uv(u0, v_top)],
        ));
    }
    Ok(SourceSolid {
        triangles,
        boxes: Vec::new(),
    })
}

fn transform_cutter_to_local(
    triangles: &[SourceTriangle],
    transform: &Transform,
) -> Result<SourceSolid, String> {
    let scale = transform.scale.as_dvec3();
    let rotation = transform.rotation.as_dquat().normalize();
    let position = transform.position.as_dvec3();
    let matrix = DMat4::from_scale_rotation_translation(scale, rotation, position);
    if matrix.determinant().abs() < 1e-8 {
        return Err("The entity has zero size".into());
    }
    let inverse = matrix.inverse();
    let linear = DMat3::from_mat4(matrix);
    let normal_matrix = linear.transpose();
    let mirrored = linear.determinant() < 0.0;
    let order = if mirrored { [0, 2, 1] } else { [0, 1, 2] };
    let triangles = triangles
        .iter()
        .map(|t| SourceTriangle {
            p: order.map(|k| inverse.transform_point3(t.p[k])),
            n: order.map(|k| (normal_matrix * t.n[k]).normalize_or_zero()),
            uv: order.map(|k| t.uv[k]),
            material: 0,
        })
        .collect();
    Ok(SourceSolid {
        triangles,
        boxes: Vec::new(),
    })
}

/// Subtracts the cut from `mesh` under `transform`, returning the new local
/// mesh (same local origin) with the source origin kept for reset.
pub fn subtract_cut(
    mesh: &MergedMesh,
    transform: &Transform,
    cut: &CutGeometry,
    cancel: &AtomicBool,
    progress: impl FnMut(u32, u32),
) -> Result<MergedMesh, String> {
    let cut = cut.validated()?;
    let mut materials: Vec<Material> = Vec::new();
    let object = merged_solid(mesh, &Transform::default(), &mut materials)?;
    let world = world_cutter(mesh, transform, &cut)?;
    let cutter = transform_cutter_to_local(&world.triangles, transform)?;
    let mut result = subtract_solid_with_progress(&object, &cutter, &materials, cancel, progress)?;
    result.origin = mesh.origin.clone();
    Ok(result)
}
