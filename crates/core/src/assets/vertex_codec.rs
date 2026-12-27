//! Compact vertex encoding: octahedral `snorm16` directions, `f16` UVs and weights.
//!
//! Shared by the `.raiasset` vertex chunks ([`PackedStaticVertex`], 24 B;
//! [`PackedSkinnedVertex`], 40 B) and the GPU layout of `engine-3d`. Positions stay
//! `f32`. CPU editing keeps working on the full [`StaticMeshVertex`].

use bytemuck::{Pod, Zeroable};

use super::mesh::{SkinnedMeshVertex, StaticMeshVertex};

/// Escala del `snorm16` octaédrico (32767, no 32768: el rango es `[-1, 1]`).
pub const OCT_SCALE: f32 = 32767.0;

fn sign_not_zero(value: f32) -> f32 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

fn snorm16(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * OCT_SCALE).round() as i16
}

/// Codifica una dirección unitaria en las dos componentes octaédricas (`snorm16`).
///
/// Es la inversa de [`oct_decode`] (misma fórmula que `oct_to_direction` del GLSL) y
/// sustituye a las tres componentes `f32` de la normal: 4 B en vez de 12 B.
/// Una dirección nula cae a `+Y`, que es el "basis" que ya usaba `tangent_or_default`.
pub fn oct_encode(direction: [f32; 3]) -> [i16; 2] {
    let mut d = direction;
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length > 1e-20 {
        for component in &mut d {
            *component /= length;
        }
    } else {
        d = [0.0, 1.0, 0.0];
    }
    let l1 = d[0].abs() + d[1].abs() + d[2].abs();
    let mut x = d[0] / l1;
    let mut y = d[1] / l1;
    if d[2] < 0.0 {
        // Hemisferio inferior: se pliega el cuadrado [-1,1]² al rombo exterior.
        (x, y) = (
            (1.0 - y.abs()) * sign_not_zero(x),
            (1.0 - x.abs()) * sign_not_zero(y),
        );
    }
    [snorm16(x), snorm16(y)]
}

/// Decodifica las dos componentes octaédricas a una dirección unitaria.
///
/// Misma fórmula, operación por operación, que `oct_to_direction` de
/// `shaders/raster/forward.vert` / `skinned.vert` / `shadow_skinned.vert`; el test
/// `oct_decode_matches_the_glsl_formula` las compara.
pub fn oct_decode(oct: [i16; 2]) -> [f32; 3] {
    let e = [f32::from(oct[0]) / OCT_SCALE, f32::from(oct[1]) / OCT_SCALE];
    let mut n = [e[0], e[1], 1.0 - e[0].abs() - e[1].abs()];
    let fold = (-n[2]).max(0.0);
    n[0] += if n[0] >= 0.0 { -fold } else { fold };
    n[1] += if n[1] >= 0.0 { -fold } else { fold };
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    [n[0] / length, n[1] / length, n[2] / length]
}

/// Codifica la tangente (`xyz` + handedness `w`) en 4 B octaédricos.
///
/// En 24 B no queda un byte libre para el signo, así que la handedness viaja en el bit 0
/// de la segunda componente: se pierde 1 de los 16 bits (15 efectivos, 0.028° de error
/// angular máximo medido), muy por debajo de lo que puede expresar un normal map de 8 bits.
pub fn oct_encode_tangent(tangent: [f32; 4]) -> [i16; 2] {
    let mut oct = oct_encode([tangent[0], tangent[1], tangent[2]]);
    // Se enmascara el bit bajo de `y` antes de OR-ear el signo para que la decodificación
    // sea determinista aunque la tangente llegue ya cuantizada.
    oct[1] = (oct[1] & !1) | i16::from(tangent[3] >= 0.0);
    oct
}

/// Inversa de [`oct_encode_tangent`]: dirección octaédrica + handedness `±1`.
pub fn oct_decode_tangent(packed: [i16; 2]) -> [f32; 4] {
    let handedness = if packed[1] & 1 != 0 { 1.0 } else { -1.0 };
    let direction = oct_decode([packed[0], packed[1] & !1]);
    [direction[0], direction[1], direction[2], handedness]
}

/// Bits `f16` de un `f32` (el formato `R16G16_SFLOAT` del VBO lo vuelve a expandir solo).
pub fn f16_bits(value: f32) -> u16 {
    half::f16::from_f32(value).to_bits()
}

/// Valor `f32` de unos bits `f16`.
pub fn f16_value(bits: u16) -> f32 {
    half::f16::from_bits(bits).to_f32()
}

/// On-disk static vertex (24 B).
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct PackedStaticVertex {
    pub position: [f32; 3],
    pub normal_oct: [i16; 2],
    pub tangent_oct: [i16; 2],
    pub uv: [u16; 2],
}

/// On-disk skinned vertex (40 B). Joints above `u16::MAX` saturate, as on the GPU.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct PackedSkinnedVertex {
    pub position: [f32; 3],
    pub normal_oct: [i16; 2],
    pub tangent_oct: [i16; 2],
    pub uv: [u16; 2],
    pub joints: [u16; 4],
    pub weights: [u16; 4],
}

impl From<&StaticMeshVertex> for PackedStaticVertex {
    fn from(v: &StaticMeshVertex) -> Self {
        Self {
            position: v.position,
            normal_oct: oct_encode(v.normal),
            tangent_oct: oct_encode_tangent(v.tangent),
            uv: v.uv.map(f16_bits),
        }
    }
}

impl From<&PackedStaticVertex> for StaticMeshVertex {
    fn from(v: &PackedStaticVertex) -> Self {
        Self {
            position: v.position,
            normal: oct_decode(v.normal_oct),
            uv: v.uv.map(f16_value),
            tangent: oct_decode_tangent(v.tangent_oct),
        }
    }
}

impl From<&SkinnedMeshVertex> for PackedSkinnedVertex {
    fn from(v: &SkinnedMeshVertex) -> Self {
        Self {
            position: v.position,
            normal_oct: oct_encode(v.normal),
            tangent_oct: oct_encode_tangent(v.tangent),
            uv: v.uv.map(f16_bits),
            joints: v.joints.map(|j| u16::try_from(j).unwrap_or(u16::MAX)),
            weights: v.weights.map(f16_bits),
        }
    }
}

impl From<&PackedSkinnedVertex> for SkinnedMeshVertex {
    fn from(v: &PackedSkinnedVertex) -> Self {
        Self {
            position: v.position,
            normal: oct_decode(v.normal_oct),
            uv: v.uv.map(f16_value),
            tangent: oct_decode_tangent(v.tangent_oct),
            joints: v.joints.map(u32::from),
            weights: v.weights.map(f16_value),
        }
    }
}
