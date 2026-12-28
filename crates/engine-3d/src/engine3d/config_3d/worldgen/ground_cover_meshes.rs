//! Mallas de la cobertura del suelo, de tamaño unidad y pocos triángulos.
//!
//! El pipeline estático no descarta caras, así que las hojas son de una sola
//! cara; las normales miran arriba para que se iluminen como el suelo.

use glam::Vec3;

use crate::engine3d::mesh::Vertex;

use super::ground_cover::{KINDS, PEBBLE, ROOT, TUFT, TWIG};

type Geometry = (Vec<Vertex>, Vec<u32>);

fn triangle(geometry: &mut Geometry, corners: [Vec3; 3], normals: [Vec3; 3]) {
    let first = geometry.0.len() as u32;
    for (position, normal) in corners.into_iter().zip(normals) {
        geometry.0.push(Vertex {
            position: position.to_array(),
            normal: normal.normalize_or(Vec3::Y).to_array(),
            uv: [0.5, 0.5],
            tangent: [1.0, 0.0, 0.0, 1.0],
        });
    }
    geometry.1.extend([first, first + 1, first + 2]);
}

/// Seis briznas abiertas desde el mismo pie, de alto 1.
fn tuft() -> Geometry {
    let mut geometry = Geometry::default();
    for blade in 0..6 {
        let angle = blade as f32 * 2.4;
        let out = Vec3::new(angle.cos(), 0.0, angle.sin());
        let side = Vec3::new(-out.z, 0.0, out.x) * 0.09;
        let foot = out * 0.15 * (blade % 3) as f32;
        let height = 0.65 + 0.07 * blade as f32;
        let tip = foot + out * 0.45 + Vec3::Y * height;
        triangle(
            &mut geometry,
            [foot - side, foot + side, tip],
            [Vec3::Y + out * 0.3; 3],
        );
    }
    geometry
}

/// Cúpula irregular de radio 1 y medio aplastada.
fn pebble() -> Geometry {
    let mut geometry = Geometry::default();
    let ring = |i: usize| {
        let angle = i as f32 / 6.0 * std::f32::consts::TAU;
        let radius = [1.0, 0.8, 1.1, 0.9, 1.15, 0.85][i % 6];
        Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius)
    };
    let shoulder = |i: usize| ring(i) * 0.65 + Vec3::Y * 0.5;
    let top = Vec3::new(0.1, 0.68, -0.05);
    let normal = |p: Vec3| Vec3::new(p.x, p.y * 1.6 + 0.2, p.z);
    for i in 0..6 {
        for corners in [
            [ring(i), shoulder(i), ring(i + 1)],
            [ring(i + 1), shoulder(i), shoulder(i + 1)],
            [shoulder(i), top, shoulder(i + 1)],
        ] {
            triangle(&mut geometry, corners, corners.map(normal));
        }
    }
    geometry
}

/// Vara de tres caras a lo largo de `points`, de grosor `radius` en el pie.
fn stick(geometry: &mut Geometry, points: &[Vec3], radius: f32) {
    let count = points.len();
    let ring = |i: usize| {
        let thick = radius * (1.0 - 0.7 * i as f32 / (count - 1) as f32);
        let along =
            (points[(i + 1).min(count - 1)] - points[i.saturating_sub(1)]).normalize_or_zero();
        let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
        [
            points[i] + side * thick,
            points[i] + Vec3::Y * thick * 1.6,
            points[i] - side * thick,
        ]
    };
    for i in 0..count - 1 {
        let (a, b) = (ring(i), ring(i + 1));
        for face in 0..2 {
            let normals = |p: Vec3, center: Vec3| p - center + Vec3::Y * radius;
            triangle(
                geometry,
                [a[face], a[face + 1], b[face]],
                [
                    normals(a[face], points[i]),
                    normals(a[face + 1], points[i]),
                    normals(b[face], points[i + 1]),
                ],
            );
            triangle(
                geometry,
                [b[face], a[face + 1], b[face + 1]],
                [
                    normals(b[face], points[i + 1]),
                    normals(a[face + 1], points[i]),
                    normals(b[face + 1], points[i + 1]),
                ],
            );
        }
    }
}

/// Rama caída de largo 1 con un brote.
fn twig() -> Geometry {
    let mut geometry = Geometry::default();
    let fork = Vec3::new(0.05, 0.005, 0.04);
    stick(
        &mut geometry,
        &[Vec3::new(-0.5, 0.0, 0.0), fork, Vec3::new(0.5, 0.0, -0.03)],
        0.028,
    );
    stick(&mut geometry, &[fork, Vec3::new(0.27, 0.03, 0.22)], 0.018);
    geometry
}

/// Raíz que asoma serpenteando y se vuelve a hundir.
fn root() -> Geometry {
    let mut geometry = Geometry::default();
    stick(
        &mut geometry,
        &[
            Vec3::new(-0.55, -0.02, 0.0),
            Vec3::new(-0.25, 0.04, 0.09),
            Vec3::new(0.02, 0.015, -0.02),
            Vec3::new(0.28, 0.035, -0.1),
            Vec3::new(0.55, -0.03, 0.02),
        ],
        0.05,
    );
    geometry
}

/// En el orden de los tipos de `ground_cover`.
pub(super) fn cover_meshes() -> [Geometry; KINDS] {
    std::array::from_fn(|kind| match kind {
        TUFT => tuft(),
        PEBBLE => pebble(),
        TWIG => twig(),
        ROOT => root(),
        _ => Geometry::default(),
    })
}
