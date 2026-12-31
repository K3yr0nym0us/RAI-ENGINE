//! Procedural rounded cube geometry with one fillet radius per edge.
//!
//! Local box axes: right=+X, top=+Y, front=-Z. Edge order:
//! 0 front_left, 1 front_right, 2 back_right, 3 back_left (vertical);
//! 4 top_front, 5 top_right, 6 top_back, 7 top_left;
//! 8 bottom_front, 9 bottom_right, 10 bottom_back, 11 bottom_left.
//!
//! Radii are world metres (independent of the entity scale). Clamp rule:
//! 1. Every edge radius is limited to half the smallest box dimension measured
//!    perpendicular to that edge, so opposite edges on every face can never
//!    overlap (two capped radii sum to at most the face dimension):
//!    - edges along X (4, 6, 8, 10): `<= 0.5 * min(height, depth)`
//!    - edges along Y (0, 1, 2, 3): `<= 0.5 * min(width, depth)`
//!    - edges along Z (5, 7, 9, 11): `<= 0.5 * min(width, height)`
//! 2. For geometry generation, each corner with at least two rounded incident
//!    edges also applies triangle compatibility: the largest radius is reduced
//!    until it is at most the sum of the other positive radii. This keeps the
//!    corner blend and its truncated faces valid when neighbouring edges have
//!    very different radii without changing the stored radii of other edges.
//! A zero radius is sharp (no fillet); a corner with fewer than two rounded
//! incident edges is a plain sharp/arc transition without a corner patch.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::mesh::vertex::Vertex;
use crate::engine3d::mesh::{BoxShapeKind, build_shape_cpu, generate_tangents, upload};
use rai_engine_vulkan::SharedGpu;

/// Canonical edge names in edge-index order.
pub const EDGE_NAMES: [&str; 12] = [
    "front_left",
    "front_right",
    "back_right",
    "back_left",
    "top_front",
    "top_right",
    "top_back",
    "top_left",
    "bottom_front",
    "bottom_right",
    "bottom_back",
    "bottom_left",
];

const ARC_SEGMENTS: usize = 6;

const FRONT: usize = 0;
const BACK: usize = 1;
const RIGHT: usize = 2;
const LEFT: usize = 3;
const TOP: usize = 4;
const BOTTOM: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShapeMeshKey {
    pub kind: u8,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub repeat: [u32; 2],
    pub steps: u32,
    pub radii: [u32; 12],
}

impl ShapeMeshKey {
    pub fn for_shape(shape: &BoxShapeSnapshot) -> Self {
        let mut clean = shape.clone();
        sanitize_box_shape_geometry(&mut clean);
        let radii = clean.edge_radii.unwrap_or([0.0; 12]);
        Self {
            kind: BoxShapeKind::parse(&clean.shape) as u8,
            width: clean.width.to_bits(),
            height: clean.height.to_bits(),
            depth: clean.depth.to_bits(),
            repeat: [
                clean.texture_repeat[0].to_bits(),
                clean.texture_repeat[1].to_bits(),
            ],
            steps: clean.steps,
            radii: radii.map(f32::to_bits),
        }
    }
}

/// Clamps per-edge fillet radii so opposite edges on every face never overlap.
pub fn clamp_edge_radii(radii: [f32; 12], size: [f32; 3]) -> [f32; 12] {
    let [width, height, depth] = sanitize_size(size);
    let cap_x = 0.5 * height.min(depth);
    let cap_y = 0.5 * width.min(depth);
    let cap_z = 0.5 * width.min(height);
    let mut out = [0.0_f32; 12];
    for (index, slot) in out.iter_mut().enumerate() {
        let raw = radii[index];
        if !raw.is_finite() || raw <= 0.0 {
            continue;
        }
        let cap = match index {
            4 | 6 | 8 | 10 => cap_x,
            0..=3 => cap_y,
            _ => cap_z,
        };
        *slot = raw.min(cap);
    }
    out
}

fn corner_compatible_radii(mut out: [f32; 12]) -> [f32; 12] {
    for _ in 0..32 {
        let mut changed = false;
        for &sx in &[-1.0_f32, 1.0] {
            for &sy in &[-1.0_f32, 1.0] {
                for &sz in &[-1.0_f32, 1.0] {
                    let incident = [
                        edge_along_x_index(sy, sz),
                        edge_along_y_index(sx, sz),
                        edge_along_z_index(sx, sy),
                    ];
                    let positive: Vec<usize> = incident
                        .into_iter()
                        .filter(|index| out[*index] > 0.0)
                        .collect();
                    if positive.len() < 2 {
                        continue;
                    }
                    let mut largest = positive[0];
                    for &index in &positive {
                        if out[index] > out[largest] {
                            largest = index;
                        }
                    }
                    let sum: f32 = positive
                        .iter()
                        .filter(|index| **index != largest)
                        .map(|index| out[*index])
                        .sum();
                    if out[largest] > sum + 1e-7 {
                        out[largest] = sum;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    out
}

fn sanitize_size(size: [f32; 3]) -> [f32; 3] {
    size.map(|value| {
        if value.is_finite() {
            value.abs().max(0.05)
        } else {
            0.05
        }
    })
}

/// Sanitizes dimensions, clamps radii, drops all-zero radii to `None` and
/// removes edge radii from non-cube shapes.
pub fn sanitize_box_shape_geometry(shape: &mut BoxShapeSnapshot) {
    for value in [&mut shape.width, &mut shape.height, &mut shape.depth] {
        *value = if value.is_finite() {
            value.abs().max(0.05)
        } else {
            0.05
        };
    }
    shape.texture_repeat[0] = shape.texture_repeat[0].abs().max(0.01);
    shape.texture_repeat[1] = shape.texture_repeat[1].abs().max(0.01);
    shape.steps = shape.steps.clamp(1, 64);
    if BoxShapeKind::parse(&shape.shape) != BoxShapeKind::Cube {
        shape.edge_radii = None;
        return;
    }
    if let Some(radii) = shape.edge_radii {
        let clamped = clamp_edge_radii(radii, [shape.width, shape.height, shape.depth]);
        shape.edge_radii = clamped
            .iter()
            .any(|radius| *radius > 0.0)
            .then_some(clamped);
    }
}

/// CPU geometry for any figure; rounded cube when positive edge radii exist.
pub fn build_box_shape_cpu(shape: &BoxShapeSnapshot) -> (Vec<Vertex>, Vec<u32>, &'static str) {
    let kind = BoxShapeKind::parse(&shape.shape);
    let size = sanitize_size([shape.width, shape.height, shape.depth]);
    if kind == BoxShapeKind::Cube
        && let Some(radii) = shape.edge_radii.map(|r| clamp_edge_radii(r, size))
        && radii.iter().any(|radius| *radius > 0.0)
    {
        let (vertices, indices) = build_rounded_cube(shape.texture_repeat, size, radii);
        return (vertices, indices, "shape-cube");
    }
    build_shape_cpu(kind, shape.texture_repeat, shape.steps)
}

pub fn create_box_shape_mesh(
    gpu: &SharedGpu,
    shape: &BoxShapeSnapshot,
) -> crate::engine3d::mesh::Mesh {
    let (mut vertices, indices, label) = build_box_shape_cpu(shape);
    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, label, None)
}

#[derive(Clone, Copy)]
struct EdgeDef {
    axis: usize,
    p: usize,
    q: usize,
    sp: f32,
    sq: f32,
    face_p: usize,
    face_q: usize,
}

const EDGES: [EdgeDef; 12] = [
    EdgeDef {
        axis: 1,
        p: 0,
        q: 2,
        sp: -1.0,
        sq: -1.0,
        face_p: LEFT,
        face_q: FRONT,
    },
    EdgeDef {
        axis: 1,
        p: 0,
        q: 2,
        sp: 1.0,
        sq: -1.0,
        face_p: RIGHT,
        face_q: FRONT,
    },
    EdgeDef {
        axis: 1,
        p: 0,
        q: 2,
        sp: 1.0,
        sq: 1.0,
        face_p: RIGHT,
        face_q: BACK,
    },
    EdgeDef {
        axis: 1,
        p: 0,
        q: 2,
        sp: -1.0,
        sq: 1.0,
        face_p: LEFT,
        face_q: BACK,
    },
    EdgeDef {
        axis: 0,
        p: 1,
        q: 2,
        sp: 1.0,
        sq: -1.0,
        face_p: TOP,
        face_q: FRONT,
    },
    EdgeDef {
        axis: 2,
        p: 0,
        q: 1,
        sp: 1.0,
        sq: 1.0,
        face_p: RIGHT,
        face_q: TOP,
    },
    EdgeDef {
        axis: 0,
        p: 1,
        q: 2,
        sp: 1.0,
        sq: 1.0,
        face_p: TOP,
        face_q: BACK,
    },
    EdgeDef {
        axis: 2,
        p: 0,
        q: 1,
        sp: -1.0,
        sq: 1.0,
        face_p: LEFT,
        face_q: TOP,
    },
    EdgeDef {
        axis: 0,
        p: 1,
        q: 2,
        sp: -1.0,
        sq: -1.0,
        face_p: BOTTOM,
        face_q: FRONT,
    },
    EdgeDef {
        axis: 2,
        p: 0,
        q: 1,
        sp: 1.0,
        sq: -1.0,
        face_p: RIGHT,
        face_q: BOTTOM,
    },
    EdgeDef {
        axis: 0,
        p: 1,
        q: 2,
        sp: -1.0,
        sq: 1.0,
        face_p: BOTTOM,
        face_q: BACK,
    },
    EdgeDef {
        axis: 2,
        p: 0,
        q: 1,
        sp: -1.0,
        sq: -1.0,
        face_p: LEFT,
        face_q: BOTTOM,
    },
];

struct FaceDef {
    face: usize,
    normal_axis: usize,
    normal_sign: f32,
    u_axis: usize,
    v_axis: usize,
}

const FACES: [FaceDef; 6] = [
    FaceDef {
        face: FRONT,
        normal_axis: 2,
        normal_sign: -1.0,
        u_axis: 0,
        v_axis: 1,
    },
    FaceDef {
        face: BACK,
        normal_axis: 2,
        normal_sign: 1.0,
        u_axis: 0,
        v_axis: 1,
    },
    FaceDef {
        face: RIGHT,
        normal_axis: 0,
        normal_sign: 1.0,
        u_axis: 2,
        v_axis: 1,
    },
    FaceDef {
        face: LEFT,
        normal_axis: 0,
        normal_sign: -1.0,
        u_axis: 2,
        v_axis: 1,
    },
    FaceDef {
        face: TOP,
        normal_axis: 1,
        normal_sign: 1.0,
        u_axis: 0,
        v_axis: 2,
    },
    FaceDef {
        face: BOTTOM,
        normal_axis: 1,
        normal_sign: -1.0,
        u_axis: 0,
        v_axis: 2,
    },
];

#[derive(Clone, Copy)]
struct Corner {
    sx: f32,
    sy: f32,
    sz: f32,
    rx: f32,
    ry: f32,
    rz: f32,
}

fn edge_along_x_index(sy: f32, sz: f32) -> usize {
    match (sy > 0.0, sz > 0.0) {
        (true, false) => 4,
        (true, true) => 6,
        (false, false) => 8,
        (false, true) => 10,
    }
}

fn edge_along_y_index(sx: f32, sz: f32) -> usize {
    match (sx > 0.0, sz > 0.0) {
        (false, false) => 0,
        (true, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    }
}

fn edge_along_z_index(sx: f32, sy: f32) -> usize {
    match (sx > 0.0, sy > 0.0) {
        (true, true) => 5,
        (false, true) => 7,
        (true, false) => 9,
        (false, false) => 11,
    }
}

fn corner_from_signs(sx: f32, sy: f32, sz: f32, radii: &[f32; 12]) -> Corner {
    Corner {
        sx,
        sy,
        sz,
        rx: radii[edge_along_x_index(sy, sz)],
        ry: radii[edge_along_y_index(sx, sz)],
        rz: radii[edge_along_z_index(sx, sy)],
    }
}

fn face_normal(face: usize) -> [f32; 3] {
    match face {
        FRONT => [0.0, 0.0, -1.0],
        BACK => [0.0, 0.0, 1.0],
        RIGHT => [1.0, 0.0, 0.0],
        LEFT => [-1.0, 0.0, 0.0],
        TOP => [0.0, 1.0, 0.0],
        _ => [0.0, -1.0, 0.0],
    }
}

fn face_bounds(face: usize, r: &[f32; 12], size: [f32; 3]) -> [[f32; 2]; 3] {
    let [w, h, d] = size;
    let (a, b, c) = (w * 0.5, h * 0.5, d * 0.5);
    match face {
        FRONT => [[-a + r[0], a - r[1]], [-b + r[8], b - r[4]], [-c, -c]],
        BACK => [[-a + r[3], a - r[2]], [-b + r[10], b - r[6]], [c, c]],
        RIGHT => [[a, a], [-b + r[9], b - r[5]], [-c + r[1], c - r[2]]],
        LEFT => [[-a, -a], [-b + r[11], b - r[7]], [-c + r[0], c - r[3]]],
        TOP => [[-a + r[7], a - r[5]], [b, b], [-c + r[4], c - r[6]]],
        _ => [[-a + r[11], a - r[9]], [-b, -b], [-c + r[8], c - r[10]]],
    }
}

fn project_uv(face: usize, p: [f32; 3], size: [f32; 3], repeat: [f32; 2]) -> [f32; 2] {
    let [w, h, d] = size;
    let u = repeat[0].max(0.001);
    let v = repeat[1].max(0.001);
    let [x, y, z] = p;
    match face {
        FRONT => [((w * 0.5 - x) / w) * u, ((y + h * 0.5) / h) * v],
        BACK => [((x + w * 0.5) / w) * u, ((y + h * 0.5) / h) * v],
        RIGHT => [((d * 0.5 - z) / d) * u, ((y + h * 0.5) / h) * v],
        LEFT => [((z + d * 0.5) / d) * u, ((y + h * 0.5) / h) * v],
        TOP => [((x + w * 0.5) / w) * u, ((d * 0.5 - z) / d) * v],
        _ => [((x + w * 0.5) / w) * u, ((z + d * 0.5) / d) * v],
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn angle_fraction(opposite: f32, adjacent: f32) -> f32 {
    if opposite == 0.0 && adjacent == 0.0 {
        0.0
    } else {
        (2.0 / PI) * opposite.atan2(adjacent)
    }
}

fn corner_sample(c: &Corner, d: [f32; 3], half: [f32; 3]) -> [f32; 3] {
    let [dx, dy, dz] = d;
    let tx = angle_fraction(dz, dy);
    let ty = angle_fraction(dx, dz);
    let tz = angle_fraction(dy, dx);
    let fx = (1.0 - dx) * lerp(c.rz, c.ry, tx);
    let fy = (1.0 - dy) * lerp(c.rx, c.rz, ty);
    let fz = (1.0 - dz) * lerp(c.ry, c.rx, tz);
    [
        c.sx * (half[0] - fx),
        c.sy * (half[1] - fy),
        c.sz * (half[2] - fz),
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-8 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn push_world_vertex(
    vertices: &mut Vec<Vertex>,
    world_position: [f32; 3],
    world_normal: [f32; 3],
    uv: [f32; 2],
    size: [f32; 3],
) -> usize {
    let position = [
        world_position[0] / size[0],
        world_position[1] / size[1],
        world_position[2] / size[2],
    ];
    let normal = normalize([
        world_normal[0] * size[0],
        world_normal[1] * size[1],
        world_normal[2] * size[2],
    ]);
    vertices.push(Vertex {
        position,
        normal,
        uv,
        tangent: [1.0, 0.0, 0.0, 1.0],
    });
    vertices.len() - 1
}

fn push_oriented_triangle(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    a: usize,
    b: usize,
    c: usize,
) {
    let pa = vertices[a].position;
    let g = cross(sub(vertices[b].position, pa), sub(vertices[c].position, pa));
    let na = vertices[a].normal;
    let nb = vertices[b].normal;
    let nc = vertices[c].normal;
    let dot = g[0] * (na[0] + nb[0] + nc[0])
        + g[1] * (na[1] + nb[1] + nc[1])
        + g[2] * (na[2] + nb[2] + nc[2]);
    if dot < 0.0 {
        indices.extend_from_slice(&[a as u32, c as u32, b as u32]);
    } else {
        indices.extend_from_slice(&[a as u32, b as u32, c as u32]);
    }
}

fn push_reference_triangle(
    vertices: &[Vertex],
    indices: &mut Vec<u32>,
    a: usize,
    b: usize,
    c: usize,
    reference: [f32; 3],
) {
    let pa = vertices[a].position;
    let g = cross(sub(vertices[b].position, pa), sub(vertices[c].position, pa));
    let dot = g[0] * reference[0] + g[1] * reference[1] + g[2] * reference[2];
    if dot < 0.0 {
        indices.extend_from_slice(&[a as u32, c as u32, b as u32]);
    } else {
        indices.extend_from_slice(&[a as u32, b as u32, c as u32]);
    }
}

fn build_rounded_cube(
    uv_repeat: [f32; 2],
    size: [f32; 3],
    radii: [f32; 12],
) -> (Vec<Vertex>, Vec<u32>) {
    let size = sanitize_size(size);
    let r = corner_compatible_radii(clamp_edge_radii(radii, size));
    let half = [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5];

    let mut sin_tab = [0.0_f32; ARC_SEGMENTS + 1];
    for (i, value) in sin_tab.iter_mut().enumerate() {
        *value = if i == 0 {
            0.0
        } else if i == ARC_SEGMENTS {
            1.0
        } else {
            (i as f32 * FRAC_PI_2 / ARC_SEGMENTS as f32).sin()
        };
    }
    let mut cos_tab = [0.0_f32; ARC_SEGMENTS + 1];
    for (i, value) in cos_tab.iter_mut().enumerate() {
        *value = sin_tab[ARC_SEGMENTS - i];
    }

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // Flat faces: fan over the trimmed rectangle with perpendicular edge arcs
    // clipping corners where needed.
    for def in FACES.iter() {
        let bounds = face_bounds(def.face, &r, size);
        let na = def.normal_axis;
        let ua = def.u_axis;
        let va = def.v_axis;
        let (u0, u1) = (bounds[ua][0], bounds[ua][1]);
        let (v0, v1) = (bounds[va][0], bounds[va][1]);
        let corners = [
            (u0, v0, -1.0_f32, -1.0_f32),
            (u1, v0, 1.0, -1.0),
            (u1, v1, 1.0, 1.0),
            (u0, v1, -1.0, 1.0),
        ];
        let mut loop_2d: Vec<[f32; 2]> = Vec::new();
        for (k, &(u_rect, v_rect, su, sv)) in corners.iter().enumerate() {
            let mut signs = [0.0_f32; 3];
            signs[na] = def.normal_sign;
            signs[ua] = su;
            signs[va] = sv;
            let corner = corner_from_signs(signs[0], signs[1], signs[2], &r);
            let rp = match na {
                0 => corner.rx,
                1 => corner.ry,
                _ => corner.rz,
            };
            let u_ext = half[ua];
            let v_ext = half[va];
            let cu = if su > 0.0 { u_ext - rp } else { -(u_ext - rp) };
            let cv = if sv > 0.0 { v_ext - rp } else { -(v_ext - rp) };
            let du = if su > 0.0 { u_rect - cu } else { cu - u_rect };
            let dv = if sv > 0.0 { v_rect - cv } else { cv - v_rect };
            let active = rp > 1e-7 && du > 0.0 && dv > 0.0 && du * du + dv * dv > rp * rp + 1e-12;
            if !active {
                loop_2d.push([u_rect, v_rect]);
                continue;
            }
            let u_hit = cu + su * (rp * rp - dv * dv).max(0.0).sqrt();
            let v_hit = cv + sv * (rp * rp - du * du).max(0.0).sqrt();
            let (p_in, p_out) = match k {
                0 => ([u_rect, v_hit], [u_hit, v_rect]),
                1 => ([u_hit, v_rect], [u_rect, v_hit]),
                2 => ([u_rect, v_hit], [u_hit, v_rect]),
                _ => ([u_hit, v_rect], [u_rect, v_hit]),
            };
            let a0 = (p_in[1] - cv).atan2(p_in[0] - cu);
            let a1 = (p_out[1] - cv).atan2(p_out[0] - cu);
            let mut delta = a1 - a0;
            while delta > PI {
                delta -= TAU;
            }
            while delta < -PI {
                delta += TAU;
            }
            for i in 0..=ARC_SEGMENTS {
                let angle = a0 + delta * i as f32 / ARC_SEGMENTS as f32;
                loop_2d.push([cu + rp * angle.cos(), cv + rp * angle.sin()]);
            }
        }
        let to_world = |u: f32, v: f32| -> [f32; 3] {
            let mut p = [0.0_f32; 3];
            p[na] = def.normal_sign * half[na];
            p[ua] = u;
            p[va] = v;
            p
        };
        let normal = face_normal(def.face);
        let center = to_world((u0 + u1) * 0.5, (v0 + v1) * 0.5);
        let center_uv = project_uv(def.face, center, size, uv_repeat);
        let center_index = push_world_vertex(&mut vertices, center, normal, center_uv, size);
        let loop_start = vertices.len();
        for point in &loop_2d {
            let p = to_world(point[0], point[1]);
            let uv = project_uv(def.face, p, size, uv_repeat);
            push_world_vertex(&mut vertices, p, normal, uv, size);
        }
        for i in 0..loop_2d.len() {
            let a = loop_start + i;
            let b = loop_start + (i + 1) % loop_2d.len();
            push_oriented_triangle(&mut vertices, &mut indices, center_index, a, b);
        }
    }

    // Corner blends (quadratic Coons patch over the three cylinder boundary
    // curves) for corners with at least two rounded incident edges.
    for &sx in &[-1.0_f32, 1.0] {
        for &sy in &[-1.0_f32, 1.0] {
            for &sz in &[-1.0_f32, 1.0] {
                let corner = corner_from_signs(sx, sy, sz, &r);
                let rounded = [corner.rx, corner.ry, corner.rz]
                    .into_iter()
                    .filter(|radius| *radius > 0.0)
                    .count();
                if rounded < 2 {
                    continue;
                }
                let grid = ARC_SEGMENTS + 1;
                let a_point = corner_sample(&corner, [0.0, 0.0, 1.0], half);
                let b_point = corner_sample(&corner, [1.0, 0.0, 0.0], half);
                let ref_signs = [sx, sy, sz];
                let base = vertices.len();
                let mut positions = vec![[0.0_f32; 3]; grid * grid];
                for l in 0..grid {
                    let r0 = corner_sample(&corner, [0.0, sin_tab[l], cos_tab[l]], half);
                    let r1 = corner_sample(&corner, [cos_tab[l], sin_tab[l], 0.0], half);
                    for k in 0..grid {
                        let u = k as f32 / ARC_SEGMENTS as f32;
                        let t = l as f32 / ARC_SEGMENTS as f32;
                        let b0 = corner_sample(&corner, [sin_tab[k], 0.0, cos_tab[k]], half);
                        let mut p = [0.0_f32; 3];
                        for axis in 0..3 {
                            p[axis] = (1.0 - u) * r0[axis] + u * r1[axis] + (1.0 - t) * b0[axis]
                                - (1.0 - u) * (1.0 - t) * a_point[axis]
                                - u * (1.0 - t) * b_point[axis];
                        }
                        positions[l * grid + k] = p;
                        push_world_vertex(&mut vertices, p, ref_signs, [0.0, 0.0], size);
                    }
                }
                let triangle_start = indices.len();
                for l in 0..ARC_SEGMENTS {
                    for k in 0..ARC_SEGMENTS {
                        let a = base + l * grid + k;
                        let b = a + 1;
                        let c = a + grid;
                        let d = c + 1;
                        push_reference_triangle(&vertices, &mut indices, a, b, d, ref_signs);
                        push_reference_triangle(&vertices, &mut indices, a, d, c, ref_signs);
                    }
                }
                let mut accumulated = vec![[0.0_f32; 3]; grid * grid];
                for tri in indices[triangle_start..].as_chunks::<3>().0 {
                    let ia = tri[0] as usize;
                    let ib = tri[1] as usize;
                    let ic = tri[2] as usize;
                    let g = cross(
                        sub(vertices[ib].position, vertices[ia].position),
                        sub(vertices[ic].position, vertices[ia].position),
                    );
                    for vertex_index in [ia, ib, ic] {
                        let slot = &mut accumulated[vertex_index - base];
                        slot[0] += g[0];
                        slot[1] += g[1];
                        slot[2] += g[2];
                    }
                }
                for (local, slot) in accumulated.iter().enumerate() {
                    let vertex_index = base + local;
                    let n = normalize(*slot);
                    vertices[vertex_index].normal = n;
                    let p = positions[local];
                    let face_x = if sx > 0.0 { RIGHT } else { LEFT };
                    let face_y = if sy > 0.0 { TOP } else { BOTTOM };
                    let face_z = if sz > 0.0 { BACK } else { FRONT };
                    let wx = (n[0] * sx / size[0]).max(0.0);
                    let wy = (n[1] * sy / size[1]).max(0.0);
                    let wz = (n[2] * sz / size[2]).max(0.0);
                    let sum = (wx + wy + wz).max(1e-8);
                    let px = project_uv(face_x, p, size, uv_repeat);
                    let py = project_uv(face_y, p, size, uv_repeat);
                    let pz = project_uv(face_z, p, size, uv_repeat);
                    vertices[vertex_index].uv = [
                        (wx * px[0] + wy * py[0] + wz * pz[0]) / sum,
                        (wx * px[1] + wy * py[1] + wz * pz[1]) / sum,
                    ];
                }
            }
        }
    }

    // Rounded edges: quarter cylinders between the adjacent flat faces.
    for (radius, def) in r.iter().zip(EDGES.iter()) {
        if *radius <= 0.0 {
            continue;
        }
        let mut sign_pq = [1.0_f32; 3];
        sign_pq[def.p] = def.sp;
        sign_pq[def.q] = def.sq;
        let mut end_positions = [[[0.0_f32; 3]; 2]; ARC_SEGMENTS + 1];
        for (k, ends) in end_positions.iter_mut().enumerate() {
            let mut comp = [0.0_f32; 3];
            comp[def.p] = cos_tab[k];
            comp[def.q] = sin_tab[k];
            for (side, axis_sign) in [-1.0_f32, 1.0].into_iter().enumerate() {
                let mut signs = sign_pq;
                signs[def.axis] = axis_sign;
                let corner = corner_from_signs(signs[0], signs[1], signs[2], &r);
                ends[side] = corner_sample(&corner, comp, half);
            }
        }
        let base = vertices.len();
        for (k, ends) in end_positions.iter().enumerate() {
            let (pa, pb) = (ends[0], ends[1]);
            let mut normal_world = [0.0_f32; 3];
            normal_world[def.p] = def.sp * cos_tab[k];
            normal_world[def.q] = def.sq * sin_tab[k];
            let wp = cos_tab[k];
            let wq = sin_tab[k];
            for t in 0..2 {
                let f = t as f32;
                let p = [
                    lerp(pa[0], pb[0], f),
                    lerp(pa[1], pb[1], f),
                    lerp(pa[2], pb[2], f),
                ];
                let uv_p = project_uv(def.face_p, p, size, uv_repeat);
                let uv_q = project_uv(def.face_q, p, size, uv_repeat);
                let sum = (wp + wq).max(1e-8);
                let uv = [
                    (wp * uv_p[0] + wq * uv_q[0]) / sum,
                    (wp * uv_p[1] + wq * uv_q[1]) / sum,
                ];
                push_world_vertex(&mut vertices, p, normal_world, uv, size);
            }
        }
        for k in 0..ARC_SEGMENTS {
            let a = base + k * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            push_oriented_triangle(&mut vertices, &mut indices, a, b, d);
            push_oriented_triangle(&mut vertices, &mut indices, a, d, c);
        }
    }

    (vertices, indices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    type PosKey = (i32, i32, i32);

    fn cross_len(g: [f32; 3]) -> f32 {
        (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt()
    }

    fn pos_key(p: [f32; 3]) -> PosKey {
        (
            (p[0] * 100_000.0).round() as i32,
            (p[1] * 100_000.0).round() as i32,
            (p[2] * 100_000.0).round() as i32,
        )
    }

    fn validate_geometry(vertices: &[Vertex], indices: &[u32], context: &str) {
        let mut edges: HashMap<(PosKey, PosKey), i32> = HashMap::new();
        let mut triangles = 0usize;
        for tri in indices.as_chunks::<3>().0 {
            let [ia, ib, ic] = tri.map(|i| i as usize);
            let (pa, pb, pc) = (
                vertices[ia].position,
                vertices[ib].position,
                vertices[ic].position,
            );
            for p in [pa, pb, pc] {
                for (axis, &value) in p.iter().enumerate() {
                    assert!(
                        (-0.5 - 1e-4..=0.5 + 1e-4).contains(&value),
                        "{context}: vertex out of unit box axis {axis}: {p:?}"
                    );
                }
            }
            let g = cross(sub(pb, pa), sub(pc, pa));
            let gl = cross_len(g);
            if gl < 1e-6 {
                continue;
            }
            triangles += 1;
            for vi in [ia, ib, ic] {
                let n = vertices[vi].normal;
                let nl = cross_len(n);
                assert!(nl > 1e-4, "{context}: zero normal");
                assert!(
                    g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 1e-4 * gl,
                    "{context}: winding/normal mismatch"
                );
            }
            let keys = [pos_key(pa), pos_key(pb), pos_key(pc)];
            for (from, to) in [(keys[0], keys[1]), (keys[1], keys[2]), (keys[2], keys[0])] {
                if from != to {
                    *edges.entry((from, to)).or_insert(0) += 1;
                }
            }
        }
        assert!(triangles > 0, "{context}: no triangles");
        for ((from, to), count) in &edges {
            assert_eq!(
                *count, 1,
                "{context}: duplicate directed edge {from:?}->{to:?}"
            );
            assert_eq!(
                edges.get(&(*to, *from)).copied().unwrap_or(0),
                1,
                "{context}: open/seam edge {from:?}->{to:?}"
            );
        }
    }

    #[test]
    fn single_edge_rounds_only_that_edge() {
        let mut radii = [0.0_f32; 12];
        radii[0] = 0.1;
        let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], radii);
        validate_geometry(&vertices, &indices, "single edge");
        let has_cylinder_vertex = vertices.iter().any(|vert| {
            let p = vert.position;
            let dx = p[0] - (-0.5 + 0.1);
            let dz = p[2] - (-0.5 + 0.1);
            (dx * dx + dz * dz).sqrt() < 0.11 && dx.abs() > 1e-4 && dz.abs() > 1e-4
        });
        assert!(has_cylinder_vertex, "rounded edge cylinder missing");
    }

    #[test]
    fn corner_with_different_radii_is_watertight() {
        let mut radii = [0.0_f32; 12];
        radii[2] = 0.06;
        radii[5] = 0.12;
        radii[6] = 0.09;
        let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], radii);
        validate_geometry(&vertices, &indices, "different corner radii");
        let mut top = [0.0_f32; 12];
        top[4] = 0.1;
        top[5] = 0.1;
        top[6] = 0.1;
        top[7] = 0.1;
        let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], top);
        validate_geometry(&vertices, &indices, "top edges");
        let mut two = [0.0_f32; 12];
        two[2] = 0.08;
        two[5] = 0.12;
        let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], two);
        validate_geometry(&vertices, &indices, "two edges different");
    }

    #[test]
    fn clamp_prevents_overlap_and_keeps_corners_compatible() {
        let size = [2.0, 4.0, 6.0];
        let clamped = clamp_edge_radii([10.0; 12], size);
        for index in [4, 6, 8, 10] {
            assert!((clamped[index] - 2.0).abs() < 1e-6, "x edge {index}");
        }
        for index in 0..=3 {
            assert!((clamped[index] - 1.0).abs() < 1e-6, "y edge {index}");
        }
        for index in [5, 7, 9, 11] {
            assert!((clamped[index] - 1.0).abs() < 1e-6, "z edge {index}");
        }
        assert!(clamped[0] + clamped[1] <= size[0] + 1e-6);
        assert!(clamped[3] + clamped[2] <= size[0] + 1e-6);
        assert!(clamped[4] + clamped[8] <= size[1] + 1e-6);
        assert!(clamped[5] + clamped[9] <= size[1] + 1e-6);
        let (vertices, indices) = build_rounded_cube([1.0, 1.0], size, [10.0; 12]);
        validate_geometry(&vertices, &indices, "clamped");
        assert_eq!(clamp_edge_radii([0.0; 12], size), [0.0; 12]);
        assert_eq!(clamp_edge_radii([-1.0; 12], size), [0.0; 12]);
    }

    #[test]
    fn shape_snapshot_serde_is_backward_compatible() {
        let mut old = serde_json::json!({
            "shape": "cube",
            "width": 1.0,
            "height": 1.0,
            "depth": 1.0,
            "color": [0.8, 0.8, 0.8, 1.0],
            "texture_path": null,
            "texture_repeat": [1.0, 1.0],
            "steps": 6,
            "collision": true
        });
        let parsed: BoxShapeSnapshot = serde_json::from_value(old.clone()).expect("old shape");
        assert_eq!(parsed.edge_radii, None);
        let serialized = serde_json::to_value(&parsed).expect("serialize");
        assert!(serialized.get("edge_radii").is_none());
        let radii = [0.1_f32; 12];
        old["edge_radii"] = serde_json::json!(radii);
        let parsed: BoxShapeSnapshot = serde_json::from_value(old).expect("new shape");
        assert_eq!(parsed.edge_radii, Some(radii));
        let roundtrip: BoxShapeSnapshot =
            serde_json::from_value(serde_json::to_value(&parsed).expect("serialize"))
                .expect("roundtrip");
        assert_eq!(roundtrip.edge_radii, Some(radii));
    }
}
