use crate::engine3d::mesh::vertex::Vertex;
use crate::engine3d::mesh::{Mesh, generate_tangents, upload};
use rai_engine_vulkan::SharedGpu;
use std::f32::consts::TAU;

/// Supported procedural shapes for editor/user shape tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxShapeKind {
    Cube,
    Cylinder,
    Sphere,
    Ramp,
    Stairs,
    Cone,
    Pyramid,
    TriangularPrism,
    HexagonalPrism,
    Capsule,
    Hemisphere,
    Torus,
    Tube,
    Arch,
}

impl BoxShapeKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cylinder" => Self::Cylinder,
            "sphere" => Self::Sphere,
            "ramp" => Self::Ramp,
            "stairs" | "stair" => Self::Stairs,
            "cone" => Self::Cone,
            "pyramid" => Self::Pyramid,
            "triangular_prism" | "triangularprism" | "tri-prism" => Self::TriangularPrism,
            "hexagonal_prism" | "hexagonalprism" | "hex-prism" => Self::HexagonalPrism,
            "capsule" => Self::Capsule,
            "hemisphere" | "half_sphere" | "halfsphere" => Self::Hemisphere,
            "torus" | "donut" => Self::Torus,
            "tube" | "pipe" => Self::Tube,
            "arch" | "doorway" => Self::Arch,
            _ => Self::Cube,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cube => "cube",
            Self::Cylinder => "cylinder",
            Self::Sphere => "sphere",
            Self::Ramp => "ramp",
            Self::Stairs => "stairs",
            Self::Cone => "cone",
            Self::Pyramid => "pyramid",
            Self::TriangularPrism => "triangular_prism",
            Self::HexagonalPrism => "hexagonal_prism",
            Self::Capsule => "capsule",
            Self::Hemisphere => "hemisphere",
            Self::Torus => "torus",
            Self::Tube => "tube",
            Self::Arch => "arch",
        }
    }

    pub fn all() -> &'static [BoxShapeKind] {
        &[
            Self::Cube,
            Self::Cylinder,
            Self::Sphere,
            Self::Ramp,
            Self::Stairs,
            Self::Cone,
            Self::Pyramid,
            Self::TriangularPrism,
            Self::HexagonalPrism,
            Self::Capsule,
            Self::Hemisphere,
            Self::Torus,
            Self::Tube,
            Self::Arch,
        ]
    }

    /// Shapes whose single box collider would block an opening the mesh leaves free.
    pub fn uses_simple_box_collider(self) -> bool {
        !matches!(self, Self::Tube | Self::Arch | Self::Torus)
    }
}

pub fn create_shape_mesh(
    gpu: &SharedGpu,
    kind: BoxShapeKind,
    uv_repeat: [f32; 2],
    steps: u32,
) -> Mesh {
    let (mut vertices, indices, label) = build_shape_cpu(kind, uv_repeat, steps);
    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, label, None)
}

pub fn build_shape_cpu(
    kind: BoxShapeKind,
    uv_repeat: [f32; 2],
    steps: u32,
) -> (Vec<Vertex>, Vec<u32>, &'static str) {
    let rep_u = uv_repeat[0].max(0.001);
    let rep_v = uv_repeat[1].max(0.001);
    match kind {
        BoxShapeKind::Cube => (cube_vertices(rep_u, rep_v), cube_indices(), "shape-cube"),
        BoxShapeKind::Cylinder => {
            let (v, i) = cylinder_vertices(rep_u, rep_v, 24);
            (v, i, "shape-cylinder")
        }
        BoxShapeKind::Sphere => {
            let (v, i) = uv_sphere_vertices(rep_u, rep_v, 20);
            (v, i, "shape-sphere")
        }
        BoxShapeKind::Ramp => (ramp_vertices(rep_u, rep_v), ramp_indices(), "shape-ramp"),
        BoxShapeKind::Stairs => {
            let (v, i) = stairs_vertices(rep_u, rep_v, steps.clamp(1, 64));
            (v, i, "shape-stairs")
        }
        BoxShapeKind::Cone => {
            let (v, i) = cone_vertices(rep_u, rep_v, 24);
            (v, i, "shape-cone")
        }
        BoxShapeKind::Pyramid => {
            let (v, i) = pyramid_vertices(rep_u, rep_v);
            (v, i, "shape-pyramid")
        }
        BoxShapeKind::TriangularPrism => {
            let (v, i) = triangular_prism_vertices(rep_u, rep_v);
            (v, i, "shape-tri-prism")
        }
        BoxShapeKind::HexagonalPrism => {
            let (v, i) = hex_prism_vertices(rep_u, rep_v);
            (v, i, "shape-hex-prism")
        }
        BoxShapeKind::Capsule => {
            let (v, i) = capsule_vertices(rep_u, rep_v, 16, 8);
            (v, i, "shape-capsule")
        }
        BoxShapeKind::Hemisphere => {
            let (v, i) = hemisphere_vertices(rep_u, rep_v, 20);
            (v, i, "shape-hemisphere")
        }
        BoxShapeKind::Torus => {
            let (v, i) = torus_vertices(rep_u, rep_v, 20, 12);
            (v, i, "shape-torus")
        }
        BoxShapeKind::Tube => {
            let (v, i) = tube_vertices(rep_u, rep_v, 24);
            (v, i, "shape-tube")
        }
        BoxShapeKind::Arch => {
            let (v, i) = arch_vertices(rep_u, rep_v, 16);
            (v, i, "shape-arch")
        }
    }
}
fn v(pos: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Vertex {
    Vertex {
        position: pos,
        normal,
        uv,
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}
fn nrm(x: f32, y: f32, z: f32) -> [f32; 3] {
    let l = (x * x + y * y + z * z).sqrt().max(1e-6);
    [x / l, y / l, z / l]
}
fn cube_vertices(rep_u: f32, rep_v: f32) -> Vec<Vertex> {
    let p = 0.5f32;
    vec![
        v([-p, -p, p], [0.0, 0.0, 1.0], [0.0, 0.0]),
        v([p, -p, p], [0.0, 0.0, 1.0], [rep_u, 0.0]),
        v([p, p, p], [0.0, 0.0, 1.0], [rep_u, rep_v]),
        v([-p, p, p], [0.0, 0.0, 1.0], [0.0, rep_v]),
        v([p, -p, -p], [0.0, 0.0, -1.0], [0.0, 0.0]),
        v([-p, -p, -p], [0.0, 0.0, -1.0], [rep_u, 0.0]),
        v([-p, p, -p], [0.0, 0.0, -1.0], [rep_u, rep_v]),
        v([p, p, -p], [0.0, 0.0, -1.0], [0.0, rep_v]),
        v([p, -p, p], [1.0, 0.0, 0.0], [0.0, 0.0]),
        v([p, -p, -p], [1.0, 0.0, 0.0], [rep_u, 0.0]),
        v([p, p, -p], [1.0, 0.0, 0.0], [rep_u, rep_v]),
        v([p, p, p], [1.0, 0.0, 0.0], [0.0, rep_v]),
        v([-p, -p, -p], [-1.0, 0.0, 0.0], [0.0, 0.0]),
        v([-p, -p, p], [-1.0, 0.0, 0.0], [rep_u, 0.0]),
        v([-p, p, p], [-1.0, 0.0, 0.0], [rep_u, rep_v]),
        v([-p, p, -p], [-1.0, 0.0, 0.0], [0.0, rep_v]),
        v([-p, p, p], [0.0, 1.0, 0.0], [0.0, 0.0]),
        v([p, p, p], [0.0, 1.0, 0.0], [rep_u, 0.0]),
        v([p, p, -p], [0.0, 1.0, 0.0], [rep_u, rep_v]),
        v([-p, p, -p], [0.0, 1.0, 0.0], [0.0, rep_v]),
        v([-p, -p, -p], [0.0, -1.0, 0.0], [0.0, 0.0]),
        v([p, -p, -p], [0.0, -1.0, 0.0], [rep_u, 0.0]),
        v([p, -p, p], [0.0, -1.0, 0.0], [rep_u, rep_v]),
        v([-p, -p, p], [0.0, -1.0, 0.0], [0.0, rep_v]),
    ]
}
fn cube_indices() -> Vec<u32> {
    let mut idx = Vec::with_capacity(36);
    for face in 0..6u32 {
        let b = face * 4;
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    idx
}
fn cylinder_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    let seg = segments.max(3);
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let half = 0.5f32;
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let u0 = rep_u * (i as f32) / (seg as f32);
        let u1 = rep_u * ((i + 1) as f32) / (seg as f32);
        let b = verts.len() as u32;
        verts.push(v([c0 * half, -half, s0 * half], [c0, 0.0, s0], [u0, 0.0]));
        verts.push(v([c1 * half, -half, s1 * half], [c1, 0.0, s1], [u1, 0.0]));
        verts.push(v([c1 * half, half, s1 * half], [c1, 0.0, s1], [u1, rep_v]));
        verts.push(v([c0 * half, half, s0 * half], [c0, 0.0, s0], [u0, rep_v]));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    for (top, ny) in [(true, 1.0f32), (false, -1.0f32)] {
        let y = if top { half } else { -half };
        let center = verts.len() as u32;
        verts.push(v([0.0, y, 0.0], [0.0, ny, 0.0], [rep_u * 0.5, rep_v * 0.5]));
        for i in 0..seg {
            let a = TAU * (i as f32) / (seg as f32);
            let (c, s) = (a.cos(), a.sin());
            verts.push(v(
                [c * half, y, s * half],
                [0.0, ny, 0.0],
                [rep_u * (c * 0.5 + 0.5), rep_v * (s * 0.5 + 0.5)],
            ));
        }
        for i in 0..seg {
            let i0 = center + 1 + i;
            let i1 = center + 1 + ((i + 1) % seg);
            if top {
                idx.extend_from_slice(&[center, i1, i0]);
            } else {
                idx.extend_from_slice(&[center, i0, i1]);
            }
        }
    }
    (verts, idx)
}
fn uv_sphere_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    let seg = segments.max(3) as usize;
    let rings = (seg / 2).max(2);
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let r = 0.5f32;
    for y in 0..=rings {
        let vtx = y as f32 / rings as f32;
        let phi = (vtx - 0.5) * std::f32::consts::PI;
        let (sp, cp) = (phi.sin(), phi.cos());
        for x in 0..=seg {
            let utx = x as f32 / seg as f32;
            let theta = utx * TAU;
            let (st, ct) = (theta.sin(), theta.cos());
            let normal = [cp * ct, sp, cp * st];
            verts.push(v(
                [r * normal[0], r * normal[1], r * normal[2]],
                normal,
                [utx * rep_u, vtx * rep_v],
            ));
        }
    }
    let row = seg + 1;
    for y in 0..rings {
        for x in 0..seg {
            let a = (y * row + x) as u32;
            let b = a + row as u32;
            let c = b + 1;
            let d = a + 1;
            idx.extend_from_slice(&[a, b, d, b, c, d]);
        }
    }
    (verts, idx)
}
fn ramp_vertices(rep_u: f32, rep_v: f32) -> Vec<Vertex> {
    let p = 0.5f32;
    let slope_n = nrm(0.0, 1.0, 1.0);
    vec![
        v([-p, -p, -p], [0.0, -1.0, 0.0], [0.0, 0.0]),
        v([p, -p, -p], [0.0, -1.0, 0.0], [rep_u, 0.0]),
        v([p, -p, p], [0.0, -1.0, 0.0], [rep_u, rep_v]),
        v([-p, -p, p], [0.0, -1.0, 0.0], [0.0, rep_v]),
        v([p, -p, -p], [0.0, 0.0, -1.0], [0.0, 0.0]),
        v([-p, -p, -p], [0.0, 0.0, -1.0], [rep_u, 0.0]),
        v([-p, p, -p], [0.0, 0.0, -1.0], [rep_u, rep_v]),
        v([p, p, -p], [0.0, 0.0, -1.0], [0.0, rep_v]),
        v([-p, -p, p], slope_n, [0.0, 0.0]),
        v([p, -p, p], slope_n, [rep_u, 0.0]),
        v([p, p, -p], slope_n, [rep_u, rep_v]),
        v([-p, p, -p], slope_n, [0.0, rep_v]),
        v([-p, -p, -p], [-1.0, 0.0, 0.0], [0.0, 0.0]),
        v([-p, -p, p], [-1.0, 0.0, 0.0], [rep_u, 0.0]),
        v([-p, p, -p], [-1.0, 0.0, 0.0], [0.0, rep_v]),
        v([p, -p, p], [1.0, 0.0, 0.0], [0.0, 0.0]),
        v([p, -p, -p], [1.0, 0.0, 0.0], [rep_u, 0.0]),
        v([p, p, -p], [1.0, 0.0, 0.0], [rep_u, rep_v]),
    ]
}
fn ramp_indices() -> Vec<u32> {
    vec![
        0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 15, 16, 17,
    ]
}
fn stairs_vertices(rep_u: f32, rep_v: f32, steps: u32) -> (Vec<Vertex>, Vec<u32>) {
    let steps = steps.clamp(1, 64) as usize;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let p = 0.5f32;
    let step_w = 1.0 / steps as f32;
    let step_h = 1.0 / steps as f32;
    for i in 0..steps {
        let z0 = -p + i as f32 * step_w;
        let z1 = z0 + step_w;
        let y = -p + (i + 1) as f32 * step_h;
        let y_prev = -p + i as f32 * step_h;
        let u0 = rep_u * (i as f32 / steps as f32);
        let u1 = rep_u * ((i + 1) as f32 / steps as f32);
        let v0 = rep_v * (i as f32 / steps as f32);
        let v1 = rep_v * ((i + 1) as f32 / steps as f32);

        // top face (+Y)
        let b = verts.len() as u32;
        verts.push(v([-p, y, z0], [0.0, 1.0, 0.0], [0.0, u0]));
        verts.push(v([p, y, z0], [0.0, 1.0, 0.0], [rep_u, u0]));
        verts.push(v([p, y, z1], [0.0, 1.0, 0.0], [rep_u, u1]));
        verts.push(v([-p, y, z1], [0.0, 1.0, 0.0], [0.0, u1]));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);

        // riser (-Z) at z0, from previous step top to current step top
        let b = verts.len() as u32;
        verts.push(v([p, y_prev, z0], [0.0, 0.0, -1.0], [0.0, v0]));
        verts.push(v([-p, y_prev, z0], [0.0, 0.0, -1.0], [rep_u, v0]));
        verts.push(v([-p, y, z0], [0.0, 0.0, -1.0], [rep_u, v1]));
        verts.push(v([p, y, z0], [0.0, 0.0, -1.0], [0.0, v1]));
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);

        // sides: split by y-level so edges match risers and adjacent steps
        for j in 0..=i {
            let yy0 = -p + j as f32 * step_h;
            let yy1 = yy0 + step_h;
            let vv0 = rep_v * (j as f32 / steps as f32);
            let vv1 = rep_v * ((j + 1) as f32 / steps as f32);

            // left side (-X)
            let b = verts.len() as u32;
            verts.push(v([-p, yy0, z0], [-1.0, 0.0, 0.0], [u0, vv0]));
            verts.push(v([-p, yy0, z1], [-1.0, 0.0, 0.0], [u1, vv0]));
            verts.push(v([-p, yy1, z1], [-1.0, 0.0, 0.0], [u1, vv1]));
            verts.push(v([-p, yy1, z0], [-1.0, 0.0, 0.0], [u0, vv1]));
            idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);

            // right side (+X)
            let b = verts.len() as u32;
            verts.push(v([p, yy0, z1], [1.0, 0.0, 0.0], [u0, vv0]));
            verts.push(v([p, yy0, z0], [1.0, 0.0, 0.0], [u1, vv0]));
            verts.push(v([p, yy1, z0], [1.0, 0.0, 0.0], [u1, vv1]));
            verts.push(v([p, yy1, z1], [1.0, 0.0, 0.0], [u0, vv1]));
            idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }

        // bottom (-Y) strip for this step span
        let b = verts.len() as u32;
        verts.push(v([-p, -p, z0], [0.0, -1.0, 0.0], [0.0, u0]));
        verts.push(v([p, -p, z0], [0.0, -1.0, 0.0], [rep_u, u0]));
        verts.push(v([p, -p, z1], [0.0, -1.0, 0.0], [rep_u, u1]));
        verts.push(v([-p, -p, z1], [0.0, -1.0, 0.0], [0.0, u1]));
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);

        // front (+Z) strip at z=+p for this step height
        let b = verts.len() as u32;
        verts.push(v([-p, y_prev, p], [0.0, 0.0, 1.0], [0.0, v0]));
        verts.push(v([p, y_prev, p], [0.0, 0.0, 1.0], [rep_u, v0]));
        verts.push(v([p, y, p], [0.0, 0.0, 1.0], [rep_u, v1]));
        verts.push(v([-p, y, p], [0.0, 0.0, 1.0], [0.0, v1]));
        idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    (verts, idx)
}
fn cone_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    let seg = segments.max(3);
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let half = 0.5f32;
    let apex = [0.0, half, 0.0];
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let n0 = nrm(c0, 0.5, s0);
        let n1 = nrm(c1, 0.5, s1);
        let b = verts.len() as u32;
        verts.push(v(
            [c0 * half, -half, s0 * half],
            n0,
            [rep_u * (i as f32 / seg as f32), 0.0],
        ));
        verts.push(v(
            [c1 * half, -half, s1 * half],
            n1,
            [rep_u * ((i + 1) as f32 / seg as f32), 0.0],
        ));
        verts.push(v(
            apex,
            nrm((c0 + c1) * 0.5, 0.5, (s0 + s1) * 0.5),
            [rep_u * ((i as f32 + 0.5) / seg as f32), rep_v],
        ));
        idx.extend_from_slice(&[b, b + 2, b + 1]);
    }
    let center = verts.len() as u32;
    verts.push(v(
        [0.0, -half, 0.0],
        [0.0, -1.0, 0.0],
        [rep_u * 0.5, rep_v * 0.5],
    ));
    for i in 0..seg {
        let a = TAU * (i as f32) / (seg as f32);
        let (c, s) = (a.cos(), a.sin());
        verts.push(v(
            [c * half, -half, s * half],
            [0.0, -1.0, 0.0],
            [rep_u * (c * 0.5 + 0.5), rep_v * (s * 0.5 + 0.5)],
        ));
    }
    for i in 0..seg {
        let i0 = center + 1 + i;
        let i1 = center + 1 + ((i + 1) % seg);
        idx.extend_from_slice(&[center, i0, i1]);
    }
    (verts, idx)
}
fn pyramid_vertices(rep_u: f32, rep_v: f32) -> (Vec<Vertex>, Vec<u32>) {
    let p = 0.5f32;
    let apex = [0.0, p, 0.0];
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let faces = [
        ([-p, -p, p], [p, -p, p], nrm(0.0, 0.5, 1.0)),
        ([p, -p, p], [p, -p, -p], nrm(1.0, 0.5, 0.0)),
        ([p, -p, -p], [-p, -p, -p], nrm(0.0, 0.5, -1.0)),
        ([-p, -p, -p], [-p, -p, p], nrm(-1.0, 0.5, 0.0)),
    ];
    for (i, (a, b, n)) in faces.iter().enumerate() {
        let base = verts.len() as u32;
        let u0 = rep_u * (i as f32 / 4.0);
        let u1 = rep_u * ((i + 1) as f32 / 4.0);
        verts.push(v(*a, *n, [u0, 0.0]));
        verts.push(v(*b, *n, [u1, 0.0]));
        verts.push(v(apex, *n, [(u0 + u1) * 0.5, rep_v]));
        idx.extend_from_slice(&[base, base + 1, base + 2]);
    }
    let b = verts.len() as u32;
    verts.push(v([-p, -p, -p], [0.0, -1.0, 0.0], [0.0, 0.0]));
    verts.push(v([p, -p, -p], [0.0, -1.0, 0.0], [rep_u, 0.0]));
    verts.push(v([p, -p, p], [0.0, -1.0, 0.0], [rep_u, rep_v]));
    verts.push(v([-p, -p, p], [0.0, -1.0, 0.0], [0.0, rep_v]));
    idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    (verts, idx)
}
fn triangular_prism_vertices(rep_u: f32, rep_v: f32) -> (Vec<Vertex>, Vec<u32>) {
    let p = 0.5f32;
    let t0 = [-p, -p];
    let t1 = [p, -p];
    let t2 = [0.0, p];
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    // top (+Y)
    let b = verts.len() as u32;
    verts.push(v([t0[0], p, t0[1]], [0.0, 1.0, 0.0], [0.0, 0.0]));
    verts.push(v([t1[0], p, t1[1]], [0.0, 1.0, 0.0], [rep_u, 0.0]));
    verts.push(v([t2[0], p, t2[1]], [0.0, 1.0, 0.0], [rep_u * 0.5, rep_v]));
    idx.extend_from_slice(&[b, b + 2, b + 1]);
    // bottom (-Y)
    let b = verts.len() as u32;
    verts.push(v([t0[0], -p, t0[1]], [0.0, -1.0, 0.0], [0.0, 0.0]));
    verts.push(v(
        [t2[0], -p, t2[1]],
        [0.0, -1.0, 0.0],
        [rep_u * 0.5, rep_v],
    ));
    verts.push(v([t1[0], -p, t1[1]], [0.0, -1.0, 0.0], [rep_u, 0.0]));
    idx.extend_from_slice(&[b, b + 2, b + 1]);
    let sides = [
        (t0, t1, [0.0, 0.0, -1.0]),
        (t1, t2, nrm(1.0, 0.0, 0.5)),
        (t2, t0, nrm(-1.0, 0.0, 0.5)),
    ];
    for (a2, b2, nn) in sides {
        let b = verts.len() as u32;
        verts.push(v([a2[0], -p, a2[1]], nn, [0.0, 0.0]));
        verts.push(v([b2[0], -p, b2[1]], nn, [rep_u, 0.0]));
        verts.push(v([b2[0], p, b2[1]], nn, [rep_u, rep_v]));
        verts.push(v([a2[0], p, a2[1]], nn, [0.0, rep_v]));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    (verts, idx)
}
fn hex_prism_vertices(rep_u: f32, rep_v: f32) -> (Vec<Vertex>, Vec<u32>) {
    let p = 0.5f32;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let pts: [[f32; 2]; 6] = std::array::from_fn(|i| {
        let a = TAU * (i as f32) / 6.0;
        [a.cos() * p, a.sin() * p]
    });
    let ctop = verts.len() as u32;
    verts.push(v(
        [0.0, p, 0.0],
        [0.0, 1.0, 0.0],
        [rep_u * 0.5, rep_v * 0.5],
    ));
    for pt in &pts {
        verts.push(v(
            [pt[0], p, pt[1]],
            [0.0, 1.0, 0.0],
            [rep_u * (pt[0] + 0.5), rep_v * (pt[1] + 0.5)],
        ));
    }
    for i in 0..6 {
        let i0 = ctop + 1 + i as u32;
        let i1 = ctop + 1 + ((i + 1) % 6) as u32;
        idx.extend_from_slice(&[ctop, i1, i0]);
    }
    let cbot = verts.len() as u32;
    verts.push(v(
        [0.0, -p, 0.0],
        [0.0, -1.0, 0.0],
        [rep_u * 0.5, rep_v * 0.5],
    ));
    for pt in &pts {
        verts.push(v(
            [pt[0], -p, pt[1]],
            [0.0, -1.0, 0.0],
            [rep_u * (pt[0] + 0.5), rep_v * (pt[1] + 0.5)],
        ));
    }
    for i in 0..6 {
        let i0 = cbot + 1 + i as u32;
        let i1 = cbot + 1 + ((i + 1) % 6) as u32;
        idx.extend_from_slice(&[cbot, i0, i1]);
    }
    for i in 0..6 {
        let a2 = pts[i];
        let b2 = pts[(i + 1) % 6];
        let mid = [(a2[0] + b2[0]) * 0.5, (a2[1] + b2[1]) * 0.5];
        let nn = nrm(mid[0], 0.0, mid[1]);
        let b = verts.len() as u32;
        let u0 = rep_u * (i as f32 / 6.0);
        let u1 = rep_u * ((i + 1) as f32 / 6.0);
        verts.push(v([a2[0], -p, a2[1]], nn, [u0, 0.0]));
        verts.push(v([b2[0], -p, b2[1]], nn, [u1, 0.0]));
        verts.push(v([b2[0], p, b2[1]], nn, [u1, rep_v]));
        verts.push(v([a2[0], p, a2[1]], nn, [u0, rep_v]));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    (verts, idx)
}
fn capsule_vertices(rep_u: f32, rep_v: f32, segments: u32, rings: u32) -> (Vec<Vertex>, Vec<u32>) {
    // Capsule along Y: cylinder middle + top/bottom hemispheres. Total height 1.
    let seg = segments.max(3) as usize;
    let rg = rings.max(2) as usize;
    let r = 0.25f32;
    let cyl_h = 0.5f32;
    let half = cyl_h / 2.0;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    // cylinder body
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let u0 = rep_u * (i as f32 / seg as f32);
        let u1 = rep_u * ((i + 1) as f32 / seg as f32);
        let b = verts.len() as u32;
        verts.push(v([c0 * r, -half, s0 * r], [c0, 0.0, s0], [u0, 0.0]));
        verts.push(v([c1 * r, -half, s1 * r], [c1, 0.0, s1], [u1, 0.0]));
        verts.push(v([c1 * r, half, s1 * r], [c1, 0.0, s1], [u1, rep_v * 0.5]));
        verts.push(v([c0 * r, half, s0 * r], [c0, 0.0, s0], [u0, rep_v * 0.5]));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    // hemispheres
    for (top, y_off) in [(true, half), (false, -half)] {
        for y in 0..rg {
            let v0t = y as f32 / rg as f32;
            let v1t = (y + 1) as f32 / rg as f32;
            let phi0 = if top {
                v0t * std::f32::consts::FRAC_PI_2
            } else {
                -std::f32::consts::FRAC_PI_2 + v0t * std::f32::consts::FRAC_PI_2
            };
            let phi1 = if top {
                v1t * std::f32::consts::FRAC_PI_2
            } else {
                -std::f32::consts::FRAC_PI_2 + v1t * std::f32::consts::FRAC_PI_2
            };
            let (sp0, cp0) = (phi0.sin(), phi0.cos());
            let (sp1, cp1) = (phi1.sin(), phi1.cos());
            for x in 0..seg {
                let u0t = x as f32 / seg as f32;
                let u1t = (x + 1) as f32 / seg as f32;
                let th0 = u0t * TAU;
                let th1 = u1t * TAU;
                let (st0, ct0) = (th0.sin(), th0.cos());
                let (st1, ct1) = (th1.sin(), th1.cos());
                let n00 = [cp0 * ct0, sp0, cp0 * st0];
                let n10 = [cp0 * ct1, sp0, cp0 * st1];
                let n11 = [cp1 * ct1, sp1, cp1 * st1];
                let n01 = [cp1 * ct0, sp1, cp1 * st0];
                let p00 = [r * n00[0], y_off + r * n00[1], r * n00[2]];
                let p10 = [r * n10[0], y_off + r * n10[1], r * n10[2]];
                let p11 = [r * n11[0], y_off + r * n11[1], r * n11[2]];
                let p01 = [r * n01[0], y_off + r * n01[1], r * n01[2]];
                let b = verts.len() as u32;
                verts.push(v(p00, n00, [u0t * rep_u, v0t * rep_v]));
                verts.push(v(p10, n10, [u1t * rep_u, v0t * rep_v]));
                verts.push(v(p11, n11, [u1t * rep_u, v1t * rep_v]));
                verts.push(v(p01, n01, [u0t * rep_u, v1t * rep_v]));
                idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
            }
        }
    }
    (verts, idx)
}
fn hemisphere_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    let seg = segments.max(3) as usize;
    let rings = (seg / 2).max(2);
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let r = 0.5f32;
    // Dome: upper hemisphere on a flat base, centred in the unit box.
    // Semi-ellipsoid filling the box: base at y = -0.5, apex at y = 0.5, radius 0.5 in X/Z.
    for y in 0..rings {
        let v0t = y as f32 / rings as f32;
        let v1t = (y + 1) as f32 / rings as f32;
        let phi0 = v0t * std::f32::consts::FRAC_PI_2;
        let phi1 = v1t * std::f32::consts::FRAC_PI_2;
        let (sp0, cp0) = (phi0.sin(), phi0.cos());
        let (sp1, cp1) = (phi1.sin(), phi1.cos());
        for x in 0..seg {
            let u0t = x as f32 / seg as f32;
            let u1t = (x + 1) as f32 / seg as f32;
            let th0 = u0t * TAU;
            let th1 = u1t * TAU;
            let (st0, ct0) = (th0.sin(), th0.cos());
            let (st1, ct1) = (th1.sin(), th1.cos());
            // Ellipsoid normal for radii (0.5, 1.0, 0.5).
            let n00 = nrm(cp0 * ct0 * 2.0, sp0, cp0 * st0 * 2.0);
            let n10 = nrm(cp0 * ct1 * 2.0, sp0, cp0 * st1 * 2.0);
            let n11 = nrm(cp1 * ct1 * 2.0, sp1, cp1 * st1 * 2.0);
            let n01 = nrm(cp1 * ct0 * 2.0, sp1, cp1 * st0 * 2.0);
            let p00 = [r * cp0 * ct0, -0.5 + sp0, r * cp0 * st0];
            let p10 = [r * cp0 * ct1, -0.5 + sp0, r * cp0 * st1];
            let p11 = [r * cp1 * ct1, -0.5 + sp1, r * cp1 * st1];
            let p01 = [r * cp1 * ct0, -0.5 + sp1, r * cp1 * st0];
            let b = verts.len() as u32;
            verts.push(v(p00, n00, [u0t * rep_u, v0t * rep_v]));
            verts.push(v(p10, n10, [u1t * rep_u, v0t * rep_v]));
            verts.push(v(p11, n11, [u1t * rep_u, v1t * rep_v]));
            verts.push(v(p01, n01, [u0t * rep_u, v1t * rep_v]));
            idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
        }
    }
    // Flat base cap at y = -0.5
    let center = verts.len() as u32;
    verts.push(v(
        [0.0, -0.5, 0.0],
        [0.0, -1.0, 0.0],
        [rep_u * 0.5, rep_v * 0.5],
    ));
    for i in 0..seg {
        let a = TAU * (i as f32) / (seg as f32);
        let (c, s) = (a.cos(), a.sin());
        verts.push(v(
            [c * r, -0.5, s * r],
            [0.0, -1.0, 0.0],
            [rep_u * (c * 0.5 + 0.5), rep_v * (s * 0.5 + 0.5)],
        ));
    }
    for i in 0..seg {
        let i0 = center + 1 + i as u32;
        let i1 = center + 1 + ((i + 1) % seg) as u32;
        idx.extend_from_slice(&[center, i0, i1]);
    }
    (verts, idx)
}
fn torus_vertices(
    rep_u: f32,
    rep_v: f32,
    major_seg: u32,
    minor_seg: u32,
) -> (Vec<Vertex>, Vec<u32>) {
    let maj = major_seg.max(3) as usize;
    let min = minor_seg.max(3) as usize;
    let r_major = 0.35f32;
    let r_minor = 0.15f32;
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    for i in 0..=maj {
        let u = i as f32 / maj as f32;
        let a = u * TAU;
        let (ca, sa) = (a.cos(), a.sin());
        for j in 0..=min {
            let vv = j as f32 / min as f32;
            let b = vv * TAU;
            let (cb, sb) = (b.cos(), b.sin());
            let nx = ca * cb;
            let ny = sb;
            let nz = sa * cb;
            let px = (r_major + r_minor * cb) * ca;
            let py = r_minor * sb;
            let pz = (r_major + r_minor * cb) * sa;
            verts.push(v([px, py, pz], [nx, ny, nz], [u * rep_u, vv * rep_v]));
        }
    }
    let row = min + 1;
    for i in 0..maj {
        for j in 0..min {
            let a = (i * row + j) as u32;
            let b = a + row as u32;
            let c = b + 1;
            let d = a + 1;
            idx.extend_from_slice(&[a, d, b, b, d, c]);
        }
    }
    (verts, idx)
}
fn tube_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    // Hollow cylinder (pipe) with thickness.
    let seg = segments.max(3);
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let half = 0.5f32;
    let outer = 0.5f32;
    let inner = 0.35f32;
    // outer side
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let u0 = rep_u * (i as f32 / seg as f32);
        let u1 = rep_u * ((i + 1) as f32 / seg as f32);
        let b = verts.len() as u32;
        verts.push(v([c0 * outer, -half, s0 * outer], [c0, 0.0, s0], [u0, 0.0]));
        verts.push(v([c1 * outer, -half, s1 * outer], [c1, 0.0, s1], [u1, 0.0]));
        verts.push(v(
            [c1 * outer, half, s1 * outer],
            [c1, 0.0, s1],
            [u1, rep_v],
        ));
        verts.push(v(
            [c0 * outer, half, s0 * outer],
            [c0, 0.0, s0],
            [u0, rep_v],
        ));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    // inner side (reversed normals)
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let u0 = rep_u * (i as f32 / seg as f32);
        let u1 = rep_u * ((i + 1) as f32 / seg as f32);
        let b = verts.len() as u32;
        verts.push(v(
            [c1 * inner, -half, s1 * inner],
            [-c1, 0.0, -s1],
            [u1, 0.0],
        ));
        verts.push(v(
            [c0 * inner, -half, s0 * inner],
            [-c0, 0.0, -s0],
            [u0, 0.0],
        ));
        verts.push(v(
            [c0 * inner, half, s0 * inner],
            [-c0, 0.0, -s0],
            [u0, rep_v],
        ));
        verts.push(v(
            [c1 * inner, half, s1 * inner],
            [-c1, 0.0, -s1],
            [u1, rep_v],
        ));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    // top ring
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let b = verts.len() as u32;
        verts.push(v(
            [c0 * outer, half, s0 * outer],
            [0.0, 1.0, 0.0],
            [c0 * 0.5 + 0.5, s0 * 0.5 + 0.5],
        ));
        verts.push(v(
            [c1 * outer, half, s1 * outer],
            [0.0, 1.0, 0.0],
            [c1 * 0.5 + 0.5, s1 * 0.5 + 0.5],
        ));
        verts.push(v(
            [c1 * inner, half, s1 * inner],
            [0.0, 1.0, 0.0],
            [c1 * 0.35 + 0.5, s1 * 0.35 + 0.5],
        ));
        verts.push(v(
            [c0 * inner, half, s0 * inner],
            [0.0, 1.0, 0.0],
            [c0 * 0.35 + 0.5, s0 * 0.35 + 0.5],
        ));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    // bottom ring
    for i in 0..seg {
        let a0 = TAU * (i as f32) / (seg as f32);
        let a1 = TAU * ((i + 1) as f32) / (seg as f32);
        let (c0, s0) = (a0.cos(), a0.sin());
        let (c1, s1) = (a1.cos(), a1.sin());
        let b = verts.len() as u32;
        verts.push(v(
            [c1 * outer, -half, s1 * outer],
            [0.0, -1.0, 0.0],
            [c1 * 0.5 + 0.5, s1 * 0.5 + 0.5],
        ));
        verts.push(v(
            [c0 * outer, -half, s0 * outer],
            [0.0, -1.0, 0.0],
            [c0 * 0.5 + 0.5, s0 * 0.5 + 0.5],
        ));
        verts.push(v(
            [c0 * inner, -half, s0 * inner],
            [0.0, -1.0, 0.0],
            [c0 * 0.35 + 0.5, s0 * 0.35 + 0.5],
        ));
        verts.push(v(
            [c1 * inner, -half, s1 * inner],
            [0.0, -1.0, 0.0],
            [c1 * 0.35 + 0.5, s1 * 0.35 + 0.5],
        ));
        idx.extend_from_slice(&[b, b + 2, b + 1, b, b + 3, b + 2]);
    }
    (verts, idx)
}
fn arch_vertices(rep_u: f32, rep_v: f32, segments: u32) -> (Vec<Vertex>, Vec<u32>) {
    // Rounded arch extruded as one strip (right leg, semicircle, left leg), so
    // legs and ring share their edges and no seam shows.
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let w = 0.5f32;
    let h = 0.5f32;
    let d = 0.25f32;
    let inner_r = w - 0.18;
    let seg = segments.max(8);
    // Cross sections as (outer, inner) points on the XY outline.
    let mut sections = vec![([w, -h], [inner_r, -h])];
    for i in 0..=seg {
        let (s, c) = (std::f32::consts::PI * (i as f32) / (seg as f32)).sin_cos();
        sections.push(([w * c, w * s], [inner_r * c, inner_r * s]));
    }
    sections.push(([-w, -h], [-inner_r, -h]));
    let last = sections.len() - 2;
    for (i, pair) in sections.windows(2).enumerate() {
        let ((outer0, inner0), (outer1, inner1)) = (pair[0], pair[1]);
        push_prism_caps(
            &mut verts,
            &mut idx,
            outer0,
            outer1,
            inner1,
            inner0,
            d,
            rep_u,
            rep_v,
            i == 0,
            i == last,
        );
    }
    (verts, idx)
}
fn push_prism_caps(
    verts: &mut Vec<Vertex>,
    idx: &mut Vec<u32>,
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    d: f32,
    rep_u: f32,
    rep_v: f32,
    cap_start: bool,
    cap_end: bool,
) {
    // p0..p3 are front-face (+z) quad vertices in CCW order seen from +Z.
    let front = [
        [p0[0], p0[1], d],
        [p1[0], p1[1], d],
        [p2[0], p2[1], d],
        [p3[0], p3[1], d],
    ];
    let back = [
        [p0[0], p0[1], -d],
        [p1[0], p1[1], -d],
        [p2[0], p2[1], -d],
        [p3[0], p3[1], -d],
    ];

    let mut push_face = |a: [f32; 3], b: [f32; 3], c: [f32; 3], dd: [f32; 3]| {
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = nrm(
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        );
        let base = verts.len() as u32;
        verts.push(v(a, n, [0.0, 0.0]));
        verts.push(v(b, n, [rep_u, 0.0]));
        verts.push(v(c, n, [rep_u, rep_v]));
        verts.push(v(dd, n, [0.0, rep_v]));
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    // Front (+Z)
    push_face(front[0], front[1], front[2], front[3]);
    // Back (-Z) - reversed winding
    push_face(back[1], back[0], back[3], back[2]);
    // Outer side (p0-p1)
    push_face(front[0], back[0], back[1], front[1]);
    // Inner side (p2-p3)
    push_face(front[2], back[2], back[3], front[3]);
    // End caps only at the ring ends (keeps a single closed, manifold mesh).
    if cap_end {
        push_face(front[1], back[1], back[2], front[2]); // p1-p2
    }
    if cap_start {
        push_face(front[3], back[3], back[0], front[0]); // p3-p0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_cpu_builders_return_valid_geometry() {
        for kind in BoxShapeKind::all().iter().copied() {
            let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
            let (vtx, idx, _) = build_shape_cpu(kind, [2.0, 3.0], steps);
            assert!(!vtx.is_empty(), "{kind:?}");
            assert!(!idx.is_empty(), "{kind:?}");
            assert_eq!(idx.len() % 3, 0, "{kind:?}");
            assert!(idx.iter().all(|&i| (i as usize) < vtx.len()), "{kind:?}");
        }
    }

    #[test]
    fn uv_repeat_scales_cube_uvs() {
        let (vtx, _, _) = build_shape_cpu(BoxShapeKind::Cube, [2.0, 4.0], 1);
        assert!(vtx.iter().any(|vert| (vert.uv[0] - 2.0).abs() < 0.001));
        assert!(vtx.iter().any(|vert| (vert.uv[1] - 4.0).abs() < 0.001));
    }

    #[test]
    fn stairs_step_count_changes_geometry() {
        let (v1, _, _) = build_shape_cpu(BoxShapeKind::Stairs, [1.0, 1.0], 2);
        let (v2, _, _) = build_shape_cpu(BoxShapeKind::Stairs, [1.0, 1.0], 8);
        assert!(v2.len() > v1.len());
    }

    #[test]
    fn hollow_shapes_report_no_simple_box_collider() {
        assert!(!BoxShapeKind::Arch.uses_simple_box_collider());
        assert!(!BoxShapeKind::Tube.uses_simple_box_collider());
        assert!(!BoxShapeKind::Torus.uses_simple_box_collider());
        assert!(BoxShapeKind::Cube.uses_simple_box_collider());
        assert!(BoxShapeKind::Cylinder.uses_simple_box_collider());
    }

    #[test]
    fn parse_recognizes_new_shapes() {
        assert_eq!(BoxShapeKind::parse("cone"), BoxShapeKind::Cone);
        assert_eq!(BoxShapeKind::parse("pyramid"), BoxShapeKind::Pyramid);
        assert_eq!(
            BoxShapeKind::parse("triangular_prism"),
            BoxShapeKind::TriangularPrism
        );
        assert_eq!(
            BoxShapeKind::parse("hexagonal_prism"),
            BoxShapeKind::HexagonalPrism
        );
        assert_eq!(BoxShapeKind::parse("capsule"), BoxShapeKind::Capsule);
        assert_eq!(BoxShapeKind::parse("hemisphere"), BoxShapeKind::Hemisphere);
        assert_eq!(BoxShapeKind::parse("torus"), BoxShapeKind::Torus);
        assert_eq!(BoxShapeKind::parse("tube"), BoxShapeKind::Tube);
        assert_eq!(BoxShapeKind::parse("arch"), BoxShapeKind::Arch);
    }

    #[test]
    fn all_shapes_have_consistent_winding_closed_surface_and_unit_bounds() {
        use std::collections::HashMap;

        type PosKey = (i32, i32, i32);
        fn pos_key(p: [f32; 3]) -> PosKey {
            (
                (p[0] * 100_000.0).round() as i32,
                (p[1] * 100_000.0).round() as i32,
                (p[2] * 100_000.0).round() as i32,
            )
        }
        fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
            [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
        }
        fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        }
        fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
            a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
        }
        fn len(a: [f32; 3]) -> f32 {
            dot(a, a).sqrt()
        }

        for kind in BoxShapeKind::all().iter().copied() {
            let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
            let (verts, idx, _) = build_shape_cpu(kind, [1.0, 1.0], steps);
            assert!(!verts.is_empty(), "{kind:?}: no vertices");
            assert_eq!(idx.len() % 3, 0, "{kind:?}: indices not multiple of 3");

            // Vertices fit the unit box.
            for (vi, vert) in verts.iter().enumerate() {
                for (axis, &p) in vert.position.iter().enumerate() {
                    assert!(
                        (-0.5 - 1e-4..=0.5 + 1e-4).contains(&p),
                        "{kind:?}: vertex {vi} axis {axis} out of unit box: {p}"
                    );
                }
            }

            let mut edge_counts: HashMap<(PosKey, PosKey), i32> = HashMap::new();
            let mut tri_count = 0usize;
            for tri in idx.as_chunks::<3>().0 {
                let ia = tri[0] as usize;
                let ib = tri[1] as usize;
                let ic = tri[2] as usize;
                let pa = verts[ia].position;
                let pb = verts[ib].position;
                let pc = verts[ic].position;
                let gn = cross(sub(pb, pa), sub(pc, pa));
                let gn_len = len(gn);
                if gn_len < 1e-6 {
                    continue; // degenerate
                }
                tri_count += 1;
                let gn = [gn[0] / gn_len, gn[1] / gn_len, gn[2] / gn_len];

                // Geometric normal agrees with vertex normals (same winding convention as cube).
                for vi in [ia, ib, ic] {
                    let vn = verts[vi].normal;
                    let vn_len = len(vn);
                    assert!(vn_len > 1e-4, "{kind:?}: vertex {vi} has zero normal");
                    let vn = [vn[0] / vn_len, vn[1] / vn_len, vn[2] / vn_len];
                    let d = dot(gn, vn);
                    assert!(
                        d > 1e-3,
                        "{kind:?}: tri ({ia},{ib},{ic}) geometric normal {gn:?} disagrees with vertex {vi} normal {vn:?} (dot={d})"
                    );
                }

                // Closed/consistent surface (match edges by position).
                let ka = pos_key(pa);
                let kb = pos_key(pb);
                let kc = pos_key(pc);
                for (from, to) in [(ka, kb), (kb, kc), (kc, ka)] {
                    if from == to {
                        continue;
                    }
                    *edge_counts.entry((from, to)).or_insert(0) += 1;
                }
            }

            assert!(tri_count > 0, "{kind:?}: no non-degenerate triangles");

            for ((from, to), count) in &edge_counts {
                assert_eq!(
                    *count, 1,
                    "{kind:?}: directed edge {from:?}->{to:?} appears {count} times (expected 1)"
                );
                let opposite = edge_counts.get(&(*to, *from)).copied().unwrap_or(0);
                assert_eq!(
                    opposite, 1,
                    "{kind:?}: edge {from:?}->{to:?} has opposite count {opposite} (not closed/consistent)"
                );
            }
        }
    }

    #[test]
    fn nearest_surface_faces_the_viewer_for_every_shape_and_mirrored_scale() {
        fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
            [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
        }
        fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        }
        fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
            a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
        }
        fn normalize(a: [f32; 3]) -> [f32; 3] {
            let len = dot(a, a).sqrt().max(1e-6);
            [a[0] / len, a[1] / len, a[2] / len]
        }
        // Möller–Trumbore, both windings.
        fn ray_hit(
            origin: [f32; 3],
            dir: [f32; 3],
            a: [f32; 3],
            b: [f32; 3],
            c: [f32; 3],
        ) -> Option<(f32, f32, f32)> {
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let p = cross(dir, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-8 {
                return None;
            }
            let inv = 1.0 / det;
            let s = sub(origin, a);
            let u = dot(s, p) * inv;
            if !(-1e-5..=1.0 + 1e-5).contains(&u) {
                return None;
            }
            let q = cross(s, e1);
            let v = dot(dir, q) * inv;
            if v < -1e-5 || u + v > 1.0 + 1e-5 {
                return None;
            }
            let t = dot(e2, q) * inv;
            (t > 1e-5).then_some((t, u, v))
        }

        for kind in BoxShapeKind::all().iter().copied() {
            let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
            let (verts, idx, _) = build_shape_cpu(kind, [1.0, 1.0], steps);
            for mirrored in [false, true] {
                // Negative scale mirrors positions; the inverse-transpose normal
                // flips on the mirrored axis (what the vertex shaders compute).
                let (positions, normals): (Vec<_>, Vec<_>) = verts
                    .iter()
                    .map(|vert| {
                        if mirrored {
                            (
                                [-vert.position[0], vert.position[1], vert.position[2]],
                                normalize([-vert.normal[0], vert.normal[1], vert.normal[2]]),
                            )
                        } else {
                            (vert.position, normalize(vert.normal))
                        }
                    })
                    .unzip();
                let mut hits = 0usize;
                const SAMPLES: usize = 96;
                for sample in 0..SAMPLES {
                    let z = 1.0 - 2.0 * (sample as f32 + 0.5) / SAMPLES as f32;
                    let r = (1.0 - z * z).max(0.0).sqrt();
                    let phi = sample as f32 * 2.399_963_2;
                    let dir = [r * phi.cos(), z, r * phi.sin()];
                    let origin = [dir[0] * 3.0, dir[1] * 3.0, dir[2] * 3.0];
                    let ray_dir = [-dir[0], -dir[1], -dir[2]];
                    let mut nearest: Option<(f32, [usize; 3], f32, f32)> = None;
                    for tri in idx.as_chunks::<3>().0 {
                        let corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                        if let Some((t, u, v)) = ray_hit(
                            origin,
                            ray_dir,
                            positions[corners[0]],
                            positions[corners[1]],
                            positions[corners[2]],
                        ) && nearest.map_or(true, |(best, _, _, _)| t < best)
                        {
                            nearest = Some((t, corners, u, v));
                        }
                    }
                    let Some((t, [ia, ib, ic], u, v)) = nearest else {
                        continue;
                    };
                    let w = 1.0 - u - v;
                    let n = normalize([
                        normals[ia][0] * w + normals[ib][0] * u + normals[ic][0] * v,
                        normals[ia][1] * w + normals[ib][1] * u + normals[ic][1] * v,
                        normals[ia][2] * w + normals[ib][2] * u + normals[ic][2] * v,
                    ]);
                    let hit = [
                        origin[0] + ray_dir[0] * t,
                        origin[1] + ray_dir[1] * t,
                        origin[2] + ray_dir[2] * t,
                    ];
                    let to_eye = normalize(sub(origin, hit));
                    assert!(
                        dot(n, to_eye) > 0.0,
                        "{kind:?} mirrored={mirrored}: nearest face has dot(n,v)={} \
                         (back face would leave only back faces visible)",
                        dot(n, to_eye)
                    );
                    hits += 1;
                }
                assert!(
                    hits > 0,
                    "{kind:?} mirrored={mirrored}: no front-facing geometry seen"
                );
            }
        }
    }
}
