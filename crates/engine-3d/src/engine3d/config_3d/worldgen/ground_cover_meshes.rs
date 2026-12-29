//! Mallas de la cobertura del suelo, de tamaño unidad y pocos triángulos.
//!
//! El pipeline estático no descarta caras, así que las hojas son de una sola
//! cara; las normales miran arriba para que se iluminen como el suelo.

use std::collections::HashMap;

use glam::{IVec3, Vec2, Vec3};

use crate::engine3d::mesh::Vertex;

use super::ground_cover::{
    BRANCH_EXTRA, KINDS, MESHES, PEBBLE, PEBBLE_SHAPES, ROOT, TUFT, TUFT_EXTRA, TUFT_SHAPES, TWIG,
    hash01,
};
use super::ground_cover_lod::{
    BRANCH_FAR, LOD_MESHES, PEBBLE_FAR_ROUND, PEBBLE_FAR_SHARP, TUFT_FAR, TUFT_MID_SHORT,
    TUFT_MID_TALL,
};
use super::ground_cover_textures::{DETAIL_SIDE, encode_srgb};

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

/// Lado de la textura de las briznas, en texels.
pub(super) const TUFT_TEXTURE_SIDE: u32 = DETAIL_SIDE;
/// Columnas de la textura: un tono de brizna cada una.
pub(super) const TONES: usize = 8;

/// Color de las briznas, generado aquí: una columna por tono, con la base (fila
/// 0) oscura, la punta clara, un nervio central y, en algunas, la punta seca.
pub(super) fn tuft_texture() -> Vec<u8> {
    // Verdes medio, oscuro, claro, amarillento y oliva, dos de punta seca y paja.
    const BASE: [[f32; 3]; TONES] = [
        [0.13, 0.28, 0.045],
        [0.07, 0.18, 0.035],
        [0.19, 0.35, 0.06],
        [0.23, 0.31, 0.045],
        [0.15, 0.21, 0.065],
        [0.13, 0.27, 0.045],
        [0.17, 0.26, 0.045],
        [0.31, 0.24, 0.08],
    ];
    /// Brillo que gana la punta.
    const TIP: Vec3 = Vec3::new(0.09, 0.12, 0.015);
    /// Altura desde la que se seca la punta (más de 1: nunca).
    const DRY_FROM: [f32; TONES] = [2.0, 2.0, 2.0, 2.0, 2.0, 0.65, 0.4, 2.0];
    const DRY: Vec3 = Vec3::new(0.55, 0.42, 0.14);
    let side = TUFT_TEXTURE_SIDE as usize;
    let column = side / TONES;
    let mut rgba = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        let t = y as f32 / (side - 1) as f32;
        for x in 0..side {
            let tone = x / column;
            let across = ((x % column) as f32 + 0.5) / column as f32;
            let rib = 1.32 - 1.15 * (across - 0.5).abs();
            // Grano, venas, fibras a lo largo y alguna mancha.
            let grain = 0.92 + 0.16 * hash01((x as i32, 0), y / 4, 21);
            let veins = 1.0 + 0.26 * (across * std::f32::consts::TAU * 4.0).cos();
            let fibre = 0.88 + 0.24 * hash01((x as i32, 0), y / 24, 37);
            let spot = hash01(((x / 3) as i32, (y / 5) as i32), 0, 38);
            let spot = if spot > 0.97 { 0.7 } else { 1.0 };
            let dry = ((t - DRY_FROM[tone]) * 4.0).clamp(0.0, 1.0);
            let color = Vec3::from_array(BASE[tone]).lerp(DRY, dry);
            // Pie muy oscuro y punta clara.
            let tip = TIP * ((t - 0.65) / 0.35).max(0.0);
            let color = color * (0.2 + 1.15 * t.powf(1.3)) + tip;
            let color = color * rib * grain * veins * fibre * spot;
            let [r, g, b] = color.to_array().map(encode_srgb);
            rgba.extend([r, g, b, 255]);
        }
    }
    rgba
}

/// Forma de una mata.
struct Tuft {
    blades: usize,
    /// Tramos por brizna: `2 * segments - 1` triángulos.
    segments: usize,
    height: f32,
    /// Cuánto se abre la punta y cuánto se dobla hacia abajo.
    reach: f32,
    droop: f32,
    half_width: f32,
    /// Radio del pie.
    spread: f32,
    tones: &'static [usize],
}

/// Común, tupida de muchas puntas, corta y densa, alta y rala, y seca doblada.
const TUFTS: [Tuft; TUFT_SHAPES] = [
    Tuft {
        blades: 6,
        segments: 2,
        height: 0.85,
        reach: 0.35,
        droop: 0.2,
        half_width: 0.075,
        spread: 0.22,
        tones: &[0, 1, 2, 0, 3, 5],
    },
    Tuft {
        blades: 11,
        segments: 2,
        height: 0.8,
        reach: 0.42,
        droop: 0.25,
        half_width: 0.055,
        spread: 0.3,
        tones: &[0, 2, 3, 1, 2, 0, 5],
    },
    Tuft {
        blades: 8,
        segments: 2,
        height: 0.52,
        reach: 0.3,
        droop: 0.2,
        half_width: 0.085,
        spread: 0.32,
        tones: &[1, 0, 4, 1, 3],
    },
    Tuft {
        blades: 4,
        segments: 3,
        height: 1.1,
        reach: 0.3,
        droop: 0.15,
        half_width: 0.065,
        spread: 0.12,
        tones: &[0, 2, 3, 5],
    },
    Tuft {
        blades: 5,
        segments: 3,
        height: 0.9,
        reach: 0.55,
        droop: 0.55,
        half_width: 0.065,
        spread: 0.2,
        tones: &[6, 7, 4],
    },
];

/// Matas de lejos: baja y alta para LOD 1, y una para LOD 2.
const FAR_TUFTS: [Tuft; 3] = [
    Tuft {
        blades: 5,
        segments: 2,
        height: 0.72,
        reach: 0.37,
        droop: 0.22,
        half_width: 0.1,
        spread: 0.26,
        tones: &[0, 2, 1, 0, 3],
    },
    Tuft {
        blades: 4,
        segments: 2,
        height: 1.0,
        reach: 0.45,
        droop: 0.35,
        half_width: 0.09,
        spread: 0.16,
        tones: &[0, 6, 2, 7],
    },
    Tuft {
        blades: 4,
        segments: 1,
        height: 0.75,
        reach: 0.35,
        droop: 0.2,
        half_width: 0.16,
        spread: 0.22,
        tones: &[0, 2, 0, 3],
    },
];

/// Briznas curvas que se afinan hasta la punta. Las normales miran arriba y se
/// abren hacia fuera y hacia los bordes, para que la mata tenga volumen.
fn tuft(form: &Tuft, shape: usize) -> Geometry {
    let mut geometry = Geometry::default();
    for blade in 0..form.blades {
        let random = |salt: u32| hash01((shape as i32, 1), blade, salt);
        let angle = blade as f32 * 2.4 + random(22) * 0.8;
        let out = Vec3::new(angle.cos(), 0.0, angle.sin());
        let side = Vec3::new(-out.z, 0.0, out.x);
        let foot = out * form.spread * ((blade as f32 + 0.5) / form.blades as f32).sqrt();
        let height = form.height * (0.7 + 0.3 * random(23));
        let reach = form.reach * (0.5 + random(24));
        let tone = form.tones[blade % form.tones.len()];
        let first = geometry.0.len() as u32;
        let mut vertex = |t: f32, across: f32| {
            let middle =
                foot + out * reach * t * t + Vec3::Y * height * (t - form.droop * t * t * t);
            let position = middle + side * across * form.half_width * (1.0 - 0.6 * t);
            let normal = Vec3::Y + out * (0.15 + 0.6 * t) + side * across * 0.45;
            geometry.0.push(Vertex {
                position: position.to_array(),
                normal: normal.normalize().to_array(),
                uv: [
                    (tone as f32 + 0.5 + 0.35 * across) / TONES as f32,
                    0.03 + 0.94 * t,
                ],
                tangent: [1.0, 0.0, 0.0, 1.0],
            });
        };
        for segment in 0..form.segments {
            let t = segment as f32 / form.segments as f32;
            vertex(t, -1.0);
            vertex(t, 1.0);
        }
        vertex(1.0, 0.0);
        for segment in 0..form.segments as u32 - 1 {
            let a = first + segment * 2;
            geometry.1.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
        let last = first + (form.segments as u32 - 1) * 2;
        geometry.1.extend([last, last + 1, last + 2]);
    }
    geometry
}

/// Ruido de valor suave en `[-1, 1]`, fijo para cada `salt`.
fn noise(p: Vec3, salt: u32) -> f32 {
    let base = p.floor();
    let f = p - base;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let corner = base.as_ivec3();
    let at = |x: i32, y: i32, z: i32| {
        let c = corner + IVec3::new(x, y, z);
        hash01((c.x, c.y), c.z as usize, salt)
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let side = |z: i32| {
        mix(
            mix(at(0, 0, z), at(1, 0, z), f.x),
            mix(at(0, 1, z), at(1, 1, z), f.x),
            f.y,
        )
    };
    mix(side(0), side(1), f.z) * 2.0 - 1.0
}

/// Icosaedro de 20 caras orientadas hacia fuera o, subdividido una vez, 42
/// puntos de la esfera unidad y 80 caras.
fn icosphere(subdivide: bool) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    const PHI: f32 = 1.618_034;
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut points: Vec<Vec3> = [
        [-1.0, PHI, 0.0],
        [1.0, PHI, 0.0],
        [-1.0, -PHI, 0.0],
        [1.0, -PHI, 0.0],
        [0.0, -1.0, PHI],
        [0.0, 1.0, PHI],
        [0.0, -1.0, -PHI],
        [0.0, 1.0, -PHI],
        [PHI, 0.0, -1.0],
        [PHI, 0.0, 1.0],
        [-PHI, 0.0, -1.0],
        [-PHI, 0.0, 1.0],
    ]
    .map(|p| Vec3::from_array(p).normalize())
    .to_vec();
    if !subdivide {
        return (points, FACES.to_vec());
    }
    let mut middles = HashMap::new();
    let mut faces = Vec::with_capacity(80);
    for [a, b, c] in FACES {
        let mut middle = |i: usize, j: usize| {
            *middles.entry((i.min(j), i.max(j))).or_insert_with(|| {
                points.push((points[i] + points[j]).normalize());
                points.len() - 1
            })
        };
        let (ab, bc, ca) = (middle(a, b), middle(b, c), middle(c, a));
        faces.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
    }
    (points, faces)
}

/// Repeticiones de la textura de piedra por unidad de malla.
const STONE_UV_SCALE: f32 = 0.35;

/// Alcance horizontal de una piedra unidad.
pub(super) const PEBBLE_REACH: f32 = 1.35;

/// Piedra de 80 triángulos (20 sin detalle) apoyada en `y = 0` sobre una base plana: esfera
/// deformada con tres capas de ruido, cortes de fractura y estirada, con
/// normales facetadas. Cada
/// `shape` da siempre la misma forma.
fn pebble(shape: usize, detailed: bool) -> Geometry {
    // Estirado, sesgo, rugosidad, cortes y suavizado de normales. Ninguna es
    // lisa: hasta las desgastadas llevan caras de fractura.
    let (stretch, shear, rough, cuts, smooth) = [
        (Vec3::new(1.15, 0.65, 0.85), 0.15, 0.38, 3, 0.25),
        (Vec3::new(1.3, 0.45, 0.8), -0.2, 0.34, 4, 0.2),
        (Vec3::new(1.45, 0.6, 0.7), 0.3, 0.4, 3, 0.2),
        (Vec3::new(1.0, 0.8, 0.85), 0.2, 0.42, 4, 0.15),
        (Vec3::new(1.2, 0.4, 1.0), -0.25, 0.36, 4, 0.1),
        (Vec3::new(0.95, 0.8, 0.7), 0.3, 0.42, 5, 0.05),
        (Vec3::new(1.25, 0.6, 0.6), -0.35, 0.38, 5, 0.05),
        (Vec3::new(1.45, 0.5, 0.55), 0.25, 0.45, 4, 0.0),
    ][shape % PEBBLE_SHAPES];
    let seed = (shape as i32, 0);
    let offset = Vec3::splat(shape as f32 * 7.3);
    let (mut points, faces) = icosphere(detailed);
    for p in &mut points {
        let bumps = noise(*p * 1.4 + offset, 13) + 0.5 * noise(*p * 2.9 + offset, 16);
        // Octava fina: rugosidad que se ve en la silueta.
        let fine = 0.25 * noise(*p * 5.5 + offset, 24);
        *p *= 1.0 + rough * (bumps + fine);
        for cut in 0..cuts {
            let part = |salt: u32| hash01(seed, cut, salt) * 2.0 - 1.0;
            let normal = Vec3::new(part(17), part(18).abs(), part(19)).normalize_or(Vec3::X);
            let depth = 0.5 + 0.25 * hash01(seed, cut, 20);
            *p -= normal * (p.dot(normal) - depth).max(0.0);
        }
        *p *= stretch;
        p.x += p.y * shear;
    }
    let floor = 0.65 * points.iter().map(|p| p.y).fold(0.0, f32::min);
    for p in &mut points {
        p.y = p.y.max(floor) - floor;
    }
    let reach = points
        .iter()
        .map(|p| Vec2::new(p.x, p.z).length())
        .fold(f32::EPSILON, f32::max);
    for p in &mut points {
        *p *= PEBBLE_REACH / reach;
    }
    let area_normal = |face: [usize; 3]| {
        let [a, b, c] = face.map(|i| points[i]);
        (b - a).cross(c - a)
    };
    let mut around = vec![Vec3::ZERO; points.len()];
    for &face in &faces {
        for i in face {
            around[i] += area_normal(face);
        }
    }
    let mut geometry = Geometry::default();
    for &face in &faces {
        let flat = area_normal(face).normalize_or_zero();
        let normals = face.map(|i| flat.lerp(around[i].normalize_or_zero(), smooth));
        let first = geometry.0.len();
        triangle(&mut geometry, face.map(|i| points[i]), normals);
        // Proyección por el eje dominante de la cara, para la textura.
        let axis = flat.abs();
        for vertex in &mut geometry.0[first..] {
            let [x, y, z] = vertex.position;
            let plane = if axis.y >= axis.x && axis.y >= axis.z {
                Vec2::new(x, z)
            } else if axis.x >= axis.z {
                Vec2::new(z, -y)
            } else {
                Vec2::new(x, -y)
            };
            vertex.uv = (plane * STONE_UV_SCALE + Vec2::splat(shape as f32 * 0.37)).to_array();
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

fn no_geometry() -> Geometry {
    let mut geometry = Geometry::default();
    triangle(&mut geometry, [Vec3::ZERO; 3], [Vec3::Y; 3]);
    geometry
}

/// En el orden de los tipos de `ground_cover`, seguidos de las demás formas de
/// piedrecita y de mata.
pub(super) fn cover_meshes() -> [Geometry; LOD_MESHES] {
    std::array::from_fn(|mesh| match mesh {
        TUFT => tuft(&TUFTS[0], 0),
        PEBBLE => pebble(0, true),
        TWIG => twig(),
        // Las ramas secas salen del modelo del plugin; hasta entonces (o sin
        // él), un triángulo sin área.
        ROOT => no_geometry(),
        _ if (BRANCH_EXTRA..MESHES).contains(&mesh) || mesh >= BRANCH_FAR => no_geometry(),
        PEBBLE_FAR_ROUND => pebble(0, false),
        PEBBLE_FAR_SHARP => pebble(5, false),
        TUFT_MID_SHORT => tuft(&FAR_TUFTS[0], 0),
        TUFT_MID_TALL => tuft(&FAR_TUFTS[1], 3),
        TUFT_FAR => tuft(&FAR_TUFTS[2], 0),
        _ if mesh < TUFT_EXTRA => pebble(mesh - KINDS + 1, true),
        _ => {
            let shape = mesh - TUFT_EXTRA + 1;
            tuft(&TUFTS[shape], shape)
        }
    })
}
