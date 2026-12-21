use crate::engine3d::vulkan::SharedGpu;

use super::tangent::generate_tangents;
use super::upload::{Mesh, upload};
use super::vertex::Vertex;

// ---------------------------------------------------------------------------
// Cubo procedural — siempre disponible sin necesitar un archivo externo
// ---------------------------------------------------------------------------
pub fn create_cube(gpu: &SharedGpu) -> Mesh {
    #[rustfmt::skip]
    let mut vertices: Vec<Vertex> = vec![
        // Front  (z =+0.5)
        Vertex { position: [-0.5, -0.5,  0.5], normal: [ 0.0,  0.0,  1.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5,  0.5], normal: [ 0.0,  0.0,  1.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5,  0.5], normal: [ 0.0,  0.0,  1.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5,  0.5], normal: [ 0.0,  0.0,  1.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        // Back   (z =-0.5)
        Vertex { position: [ 0.5, -0.5, -0.5], normal: [ 0.0,  0.0, -1.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5, -0.5, -0.5], normal: [ 0.0,  0.0, -1.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5, -0.5], normal: [ 0.0,  0.0, -1.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5, -0.5], normal: [ 0.0,  0.0, -1.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        // Top    (y =+0.5)
        Vertex { position: [-0.5,  0.5,  0.5], normal: [ 0.0,  1.0,  0.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5,  0.5], normal: [ 0.0,  1.0,  0.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5, -0.5], normal: [ 0.0,  1.0,  0.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5, -0.5], normal: [ 0.0,  1.0,  0.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        // Bottom (y =-0.5)
        Vertex { position: [-0.5, -0.5, -0.5], normal: [ 0.0, -1.0,  0.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5, -0.5], normal: [ 0.0, -1.0,  0.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5,  0.5], normal: [ 0.0, -1.0,  0.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5, -0.5,  0.5], normal: [ 0.0, -1.0,  0.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        // Right  (x =+0.5)
        Vertex { position: [ 0.5, -0.5,  0.5], normal: [ 1.0,  0.0,  0.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5, -0.5], normal: [ 1.0,  0.0,  0.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5, -0.5], normal: [ 1.0,  0.0,  0.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5,  0.5], normal: [ 1.0,  0.0,  0.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        // Left   (x =-0.5)
        Vertex { position: [-0.5, -0.5, -0.5], normal: [-1.0,  0.0,  0.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5, -0.5,  0.5], normal: [-1.0,  0.0,  0.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5,  0.5], normal: [-1.0,  0.0,  0.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5, -0.5], normal: [-1.0,  0.0,  0.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
    ];

    #[rustfmt::skip]
    let indices: Vec<u32> = vec![
         0,  1,  2,  2,  3,  0,  // Front
         4,  5,  6,  6,  7,  4,  // Back
         8,  9, 10, 10, 11,  8,  // Top
        12, 13, 14, 14, 15, 12,  // Bottom
        16, 17, 18, 18, 19, 16,  // Right
        20, 21, 22, 22, 23, 20,  // Left
    ];
    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, "cube", None)
}

/// Cilindro unitario: radio 0.5, de y=-0.5 a y=+0.5.
/// Ocupa la misma caja que `create_cube` para conservar proporciones.
pub fn create_cylinder(gpu: &SharedGpu, segments: u32) -> Mesh {
    let sectors = segments.max(6);
    let tau = std::f32::consts::TAU;
    let r = 0.5_f32;
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    // Pared lateral: normal radial, UV envuelto en U.
    for i in 0..sectors {
        let t0 = i as f32 / sectors as f32 * tau;
        let t1 = (i + 1) as f32 / sectors as f32 * tau;
        let base = vertices.len() as u32;
        for (theta, u) in [
            (t0, i as f32 / sectors as f32),
            (t1, (i + 1) as f32 / sectors as f32),
        ] {
            let (sin, cos) = theta.sin_cos();
            vertices.push(Vertex {
                position: [r * cos, -0.5, r * sin],
                normal: [cos, 0.0, sin],
                uv: [u, 0.0],
                tangent: [0.0, 0.0, 0.0, 1.0],
            });
        }
        for (theta, u) in [
            (t0, i as f32 / sectors as f32),
            (t1, (i + 1) as f32 / sectors as f32),
        ] {
            let (sin, cos) = theta.sin_cos();
            vertices.push(Vertex {
                position: [r * cos, 0.5, r * sin],
                normal: [cos, 0.0, sin],
                uv: [u, 1.0],
                tangent: [0.0, 0.0, 0.0, 1.0],
            });
        }
        indices.extend_from_slice(&[base, base + 2, base + 3, base, base + 3, base + 1]);
    }

    // Tapas superior (+Y) e inferior (-Y).
    for (y, normal, flip) in [(0.5_f32, 1.0_f32, false), (-0.5_f32, -1.0_f32, true)] {
        let center = vertices.len() as u32;
        vertices.push(Vertex {
            position: [0.0, y, 0.0],
            normal: [0.0, normal, 0.0],
            uv: [0.5, 0.5],
            tangent: [0.0, 0.0, 0.0, 1.0],
        });
        for i in 0..=sectors {
            let theta = i as f32 / sectors as f32 * tau;
            let (sin, cos) = theta.sin_cos();
            vertices.push(Vertex {
                position: [r * cos, y, r * sin],
                normal: [0.0, normal, 0.0],
                uv: [0.5 + 0.5 * cos, 0.5 + 0.5 * sin],
                tangent: [0.0, 0.0, 0.0, 1.0],
            });
        }
        for i in 0..sectors {
            if flip {
                indices.extend_from_slice(&[center, center + i + 2, center + i + 1]);
            } else {
                indices.extend_from_slice(&[center, center + i + 1, center + i + 2]);
            }
        }
    }

    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, "cylinder", None)
}

/// Esfera UV unitaria (radio 0.5) para el icono del sol.
pub fn create_uv_sphere(gpu: &SharedGpu, segments: u32) -> Mesh {
    let rings = segments.max(4);
    let sectors = segments.max(6);
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();

        for sector in 0..=sectors {
            let u = sector as f32 / sectors as f32;
            let theta = u * std::f32::consts::TAU;
            let sin_theta = theta.sin();
            let cos_theta = theta.cos();

            let nx = sin_phi * cos_theta;
            let ny = cos_phi;
            let nz = sin_phi * sin_theta;

            vertices.push(Vertex {
                position: [nx * 0.5, ny * 0.5, nz * 0.5],
                normal: [nx, ny, nz],
                uv: [u, v],
                tangent: [0.0, 0.0, 0.0, 1.0],
            });
        }
    }

    let stride = sectors + 1;
    for ring in 0..rings {
        for sector in 0..sectors {
            let cur = ring * stride + sector;
            let next = cur + stride;
            indices.extend_from_slice(&[cur, next, cur + 1, cur + 1, next, next + 1]);
        }
    }

    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, "uv-sphere", None)
}

/// Quad en XY (normal +Z), doble cara; muros/triggers del editor (sin grosor visible).
pub fn create_unit_wall_quad_xy(gpu: &SharedGpu) -> Mesh {
    #[rustfmt::skip]
    let mut vertices: Vec<Vertex> = vec![
        Vertex { position: [-0.5, -0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
    ];
    #[rustfmt::skip]
    let indices: Vec<u32> = vec![
        0, 1, 2, 2, 3, 0,
        0, 2, 1, 2, 0, 3,
    ];
    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, "unit-wall-quad-xy", None)
}

/// Quad unitario en el plano XY (Z=0), normal +Z; para overlays HUD texturizados.
pub fn create_unit_quad_xy(gpu: &SharedGpu) -> Mesh {
    #[rustfmt::skip]
    let mut vertices: Vec<Vertex> = vec![
        Vertex { position: [-0.5, -0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5, -0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [1.0, 1.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [ 0.5,  0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [1.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
        Vertex { position: [-0.5,  0.5, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], tangent: [0.0, 0.0, 0.0, 1.0], },
    ];
    let indices: Vec<u32> = vec![0, 1, 2, 2, 3, 0];
    generate_tangents(&mut vertices, &indices);
    upload(gpu, &vertices, &indices, "unit-quad-xy", None)
}
