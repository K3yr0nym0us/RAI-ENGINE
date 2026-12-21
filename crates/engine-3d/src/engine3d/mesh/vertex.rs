use bytemuck::{Pod, Zeroable};

// ---------------------------------------------------------------------------
// Vértice de CPU — 48 B, el layout que guarda el `.raiasset`
// ---------------------------------------------------------------------------
/// Vértice **de CPU**: importadores, worldgen, agua y MikkTSpace trabajan en `f32`
/// (y así lo guarda el chunk del `.raiasset`, que no cambia).
///
/// Lo que sube a la GPU es [`GpuVertex`] (24 B): `upload`, `upload_dynamic` y
/// `update_dynamic` convierten aquí. Los atributos siguen en `f32` mientras se editan y
/// se generan tangentes, y solo se cuantizan en la copia que se envía al device.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tangent: [f32; 4], // xyz tangent, w handedness
}

// ---------------------------------------------------------------------------
// Vértice skinned de CPU — 80 B, el layout que guarda el `.raiasset`
// ---------------------------------------------------------------------------
/// Igual que [`Vertex`] pero con joints y pesos, también en `f32`/`u32` completos:
/// el esqueleto y la pose se resuelven en CPU y solo la copia de GPU se cuantiza
/// ([`GpuSkinnedVertex`], 40 B).
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct SkinnedVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tangent: [f32; 4], // xyz tangent, w handedness
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

// ---------------------------------------------------------------------------
// Vértice de GPU — 24 B estático, 40 B skinned
// ---------------------------------------------------------------------------
// Además de ahorrar la mitad del ancho de banda, estos tipos son el contrato de bytes con
// `pipelines::static_vertex()` / `pipelines::skinned_vertex()` y con los `.vert`: cualquier
// campo nuevo aquí sin tocar los dos lados dibuja basura (el caso clásico: silencio de la
// capa de validación y malla colapsada al origen).

/// Vértice estático que sube a la GPU: 24 B (antes 48).
///
/// | offset | bytes | campo         | formato Vulkan                                 |
/// |--------|-------|---------------|------------------------------------------------|
/// | 0      | 12    | `position`    | `R32G32B32_SFLOAT`                             |
/// | 12     | 4     | `normal_oct`  | `R16G16_SINT`, octaédrico `snorm16`            |
/// | 16     | 4     | `tangent_oct` | `R16G16_SINT`, octaédrico + handedness en el bit 0 de `y` |
/// | 20     | 4     | `uv`          | `R16G16_SFLOAT` (`f16`)                        |
///
/// La posición se queda en `f32` porque es donde el error se nota (silueta, z-fighting,
/// ray tracing); el resto cabe en 12 B sin pérdida visible y se descomprime en el vertex
/// shader.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GpuVertex {
    pub position: [f32; 3],
    pub normal_oct: [i16; 2],
    pub tangent_oct: [i16; 2],
    pub uv: [u16; 2],
}

/// Vértice skinned que sube a la GPU: 40 B (antes 80).
///
/// | offset | bytes | campo         | formato Vulkan                                 |
/// |--------|-------|---------------|------------------------------------------------|
/// | 0      | 12    | `position`    | `R32G32B32_SFLOAT`                             |
/// | 12     | 4     | `normal_oct`  | `R16G16_SINT`, octaédrico `snorm16`            |
/// | 16     | 4     | `tangent_oct` | `R16G16_SINT`, octaédrico + handedness en el bit 0 de `y` |
/// | 20     | 4     | `uv`          | `R16G16_SFLOAT` (`f16`)                        |
/// | 24     | 8     | `joints`      | `R16G16B16A16_UINT`                            |
/// | 32     | 8     | `weights`     | `R16G16B16A16_SFLOAT` (`f16`)                  |
///
/// Los 4 B que costaría el padding de un layout con `joints` en `u8` se gastan aquí en
/// `joints` `u16` (sin techo de 256 huesos) y en `weights` `f16` (16 bits de precisión en
/// vez de 8). El shader renormaliza los pesos igualmente para que sumen 1.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GpuSkinnedVertex {
    pub position: [f32; 3],
    pub normal_oct: [i16; 2],
    pub tangent_oct: [i16; 2],
    pub uv: [u16; 2],
    pub joints: [u16; 4],
    pub weights: [u16; 4],
}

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

impl From<&Vertex> for GpuVertex {
    fn from(vertex: &Vertex) -> Self {
        Self {
            position: vertex.position,
            normal_oct: oct_encode(vertex.normal),
            tangent_oct: oct_encode_tangent(vertex.tangent),
            uv: [f16_bits(vertex.uv[0]), f16_bits(vertex.uv[1])],
        }
    }
}

impl From<&SkinnedVertex> for GpuSkinnedVertex {
    fn from(vertex: &SkinnedVertex) -> Self {
        // `u16` cubre cualquier paleta real (el importador topa muy por debajo), pero se
        // satura en vez de truncar para que un rig absurdo no salte a un hueso distinto.
        let joints = vertex
            .joints
            .map(|joint| joint.min(u32::from(u16::MAX)) as u16);
        Self {
            position: vertex.position,
            normal_oct: oct_encode(vertex.normal),
            tangent_oct: oct_encode_tangent(vertex.tangent),
            uv: [f16_bits(vertex.uv[0]), f16_bits(vertex.uv[1])],
            joints,
            weights: vertex.weights.map(f16_bits),
        }
    }
}

impl GpuVertex {
    /// Normal reconstruida (para tests y para código de CPU que lea el layout compacto).
    pub fn normal(&self) -> [f32; 3] {
        oct_decode(self.normal_oct)
    }

    /// Tangente reconstruida (`xyz` + handedness).
    pub fn tangent(&self) -> [f32; 4] {
        oct_decode_tangent(self.tangent_oct)
    }

    /// UV reconstruidas.
    pub fn uv(&self) -> [f32; 2] {
        [f16_value(self.uv[0]), f16_value(self.uv[1])]
    }
}

impl GpuSkinnedVertex {
    /// Pesos reconstruidos, renormalizados como en el shader.
    pub fn weights(&self) -> [f32; 4] {
        let mut weights = self.weights.map(f16_value);
        let sum: f32 = weights.iter().sum();
        if sum > 1e-6 {
            for weight in &mut weights {
                *weight /= sum;
            }
        }
        weights
    }
}
