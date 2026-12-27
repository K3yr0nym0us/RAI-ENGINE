use bytemuck::{Pod, Zeroable};

// ---------------------------------------------------------------------------
// Vértice de CPU — 48 B
// ---------------------------------------------------------------------------
/// CPU vertex: importers, worldgen, water, sculpting and MikkTSpace work in full
/// `f32`. What reaches the GPU is [`GpuVertex`] (24 B); `.raiasset` chunks use the
/// same compact encoding (`rai_engine_core::assets::vertex_codec`) and are expanded
/// to this type on load.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tangent: [f32; 4], // xyz tangent, w handedness
}

// ---------------------------------------------------------------------------
// Vértice skinned de CPU — 80 B
// ---------------------------------------------------------------------------
/// Like [`Vertex`] plus full `u32` joints and `f32` weights: skeleton and pose are
/// resolved on the CPU; only the GPU and `.raiasset` copies are quantized (40 B).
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

// Codec shared with the compact `.raiasset` chunks, so disk and VBO bytes agree.
pub use rai_engine_core::assets::vertex_codec::{
    OCT_SCALE, f16_bits, f16_value, oct_decode, oct_decode_tangent, oct_encode, oct_encode_tangent,
};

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
