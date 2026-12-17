use ash::vk;
use bytemuck::{Pod, Zeroable};

use crate::engine3d::texture::untag_layer;
use crate::engine3d::vulkan::{GpuBuffer, SharedGpu};

const VERTEX_USAGE_RAW: vk::BufferUsageFlags = vk::BufferUsageFlags::from_raw(
    vk::BufferUsageFlags::VERTEX_BUFFER.as_raw()
        | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS.as_raw()
        | vk::BufferUsageFlags::STORAGE_BUFFER.as_raw()
        | vk::BufferUsageFlags::TRANSFER_DST.as_raw()
        | vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR.as_raw(),
);
const INDEX_USAGE_RAW: vk::BufferUsageFlags = vk::BufferUsageFlags::from_raw(
    vk::BufferUsageFlags::INDEX_BUFFER.as_raw()
        | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS.as_raw()
        | vk::BufferUsageFlags::STORAGE_BUFFER.as_raw()
        | vk::BufferUsageFlags::TRANSFER_DST.as_raw()
        | vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR.as_raw(),
);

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

/// `tangent` con el que un importador marca "sin tangente autoral".
/// `generate_tangents` solo rellena los vértices que lo llevan.
pub const MISSING_TANGENT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn has_tangent(tangent: [f32; 4]) -> bool {
    tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2] > 1e-12
}

fn tangent_or_default(t: glam::Vec3, n: glam::Vec3, sign: f32) -> [f32; 4] {
    let n = if n.length_squared() > 1e-20 {
        n.normalize()
    } else {
        glam::Vec3::Y
    };
    let mut t = t - n * n.dot(t);
    if t.length_squared() < 1e-20 {
        let basis = if n.y.abs() < 0.999 {
            glam::Vec3::Y
        } else {
            glam::Vec3::X
        };
        t = n.cross(basis);
    }
    let t = t.normalize();
    let w = if sign < 0.0 { -1.0 } else { 1.0 };
    [t.x, t.y, t.z, w]
}

/// Tangente autoral + handedness derivada del bitangente: `w = sign(dot(cross(n, t), b))`,
/// la misma convención que MikkTSpace y glTF. Devuelve [`MISSING_TANGENT`] si la
/// tangente de origen es nula.
pub fn tangent_from_bitangent(t: [f32; 3], b: [f32; 3], n: [f32; 3]) -> [f32; 4] {
    let t = glam::Vec3::from_array(t);
    if t.length_squared() < 1e-12 {
        return MISSING_TANGENT;
    }
    let t = t.normalize();
    let n = glam::Vec3::from_array(n);
    let sign = if n.cross(t).dot(glam::Vec3::from_array(b)) < 0.0 {
        -1.0
    } else {
        1.0
    };
    [t.x, t.y, t.z, sign]
}

/// Atributos que necesita MikkTSpace, compartidos por los vértices estáticos y
/// los skinned para tener un único generador.
trait TangentVertex {
    fn position(&self) -> [f32; 3];
    fn normal(&self) -> [f32; 3];
    fn uv(&self) -> [f32; 2];
    fn tangent(&self) -> [f32; 4];
    fn set_tangent(&mut self, tangent: [f32; 4]);
}

impl TangentVertex for Vertex {
    fn position(&self) -> [f32; 3] {
        self.position
    }
    fn normal(&self) -> [f32; 3] {
        self.normal
    }
    fn uv(&self) -> [f32; 2] {
        self.uv
    }
    fn tangent(&self) -> [f32; 4] {
        self.tangent
    }
    fn set_tangent(&mut self, tangent: [f32; 4]) {
        self.tangent = tangent;
    }
}

impl TangentVertex for SkinnedVertex {
    fn position(&self) -> [f32; 3] {
        self.position
    }
    fn normal(&self) -> [f32; 3] {
        self.normal
    }
    fn uv(&self) -> [f32; 2] {
        self.uv
    }
    fn tangent(&self) -> [f32; 4] {
        self.tangent
    }
    fn set_tangent(&mut self, tangent: [f32; 4]) {
        self.tangent = tangent;
    }
}

/// Adaptador entre la malla indexada y `bevy_mikktspace::Geometry`. Las
/// tangentes se acumulan por índice de vértice: dos esquinas del mismo índice
/// pertenecen al mismo grupo de soldadura, así que escriben el mismo valor.
struct TangentGeometry<'a, V: TangentVertex> {
    vertices: &'a [V],
    indices: &'a [u32],
    tangents: Vec<Option<[f32; 4]>>,
}

impl<V: TangentVertex> TangentGeometry<'_, V> {
    fn vertex_index(&self, face: usize, vert: usize) -> usize {
        self.indices[face * 3 + vert] as usize
    }
}

impl<V: TangentVertex> bevy_mikktspace::Geometry for TangentGeometry<'_, V> {
    fn num_faces(&self) -> usize {
        self.indices.len() / 3
    }

    fn num_vertices_of_face(&self, _face: usize) -> usize {
        3
    }

    fn position(&self, face: usize, vert: usize) -> [f32; 3] {
        self.vertices[self.vertex_index(face, vert)].position()
    }

    fn normal(&self, face: usize, vert: usize) -> [f32; 3] {
        self.vertices[self.vertex_index(face, vert)].normal()
    }

    fn tex_coord(&self, face: usize, vert: usize) -> [f32; 2] {
        self.vertices[self.vertex_index(face, vert)].uv()
    }

    fn set_tangent(
        &mut self,
        tangent_space: Option<bevy_mikktspace::TangentSpace>,
        face: usize,
        vert: usize,
    ) {
        if let Some(ts) = tangent_space {
            let index = self.vertex_index(face, vert);
            self.tangents[index] = Some(ts.tangent_encoded());
        }
    }
}

/// Rellena con MikkTSpace los vértices que llegan con [`MISSING_TANGENT`].
///
/// Es el mismo espacio de tangentes que usan Blender, Substance y glTF, así que
/// los normal maps coinciden con lo que se ve en esas herramientas. Las
/// tangentes autorales ya presentes se respetan. Los vértices que el algoritmo
/// no puede resolver (primitivas degeneradas sin vecinos) reciben un basis
/// perpendicular derivado de la normal.
fn generate_missing_tangents<V: TangentVertex>(vertices: &mut [V], indices: &[u32]) {
    if vertices.is_empty() || indices.len() < 3 {
        return;
    }
    // Nada que hacer si todas las tangentes llegan autorales.
    if !vertices.iter().any(|v| !has_tangent(v.tangent())) {
        return;
    }

    // MikkTSpace no tolera índices fuera de rango: se descartan esos triángulos.
    let in_range = indices.iter().all(|&i| (i as usize) < vertices.len());
    let filtered: Vec<u32>;
    let indices: &[u32] = if in_range {
        indices
    } else {
        filtered = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| tri.iter().all(|&i| (i as usize) < vertices.len()))
            .flatten()
            .copied()
            .collect();
        &filtered
    };
    let face_count = indices.len() / 3;

    let computed = (face_count > 0).then(|| {
        let mut geometry = TangentGeometry {
            vertices: &*vertices,
            indices: &indices[..face_count * 3],
            tangents: vec![None; vertices.len()],
        };
        // El error de `bevy_mikktspace` es un enum vacío: no puede ocurrir.
        let _ = bevy_mikktspace::generate_tangents(&mut geometry);
        geometry.tangents
    });

    for (index, vertex) in vertices.iter_mut().enumerate() {
        if has_tangent(vertex.tangent()) {
            continue;
        }
        let tangent = computed
            .as_ref()
            .and_then(|computed| computed[index])
            .unwrap_or_else(|| {
                tangent_or_default(
                    glam::Vec3::ZERO,
                    glam::Vec3::from_array(vertex.normal()),
                    1.0,
                )
            });
        vertex.set_tangent(tangent);
    }
}

/// Genera tangentes MikkTSpace en los vértices que no traen una autoral.
pub fn generate_tangents(vertices: &mut [Vertex], indices: &[u32]) {
    generate_missing_tangents(vertices, indices);
}

/// Igual que [`generate_tangents`], para vértices skinned.
pub fn generate_tangents_skinned(vertices: &mut [SkinnedVertex], indices: &[u32]) {
    generate_missing_tangents(vertices, indices);
}

// ---------------------------------------------------------------------------
// Mesh en GPU
// ---------------------------------------------------------------------------
pub struct Mesh {
    pub vertex_buffer: GpuBuffer,
    pub index_buffer: GpuBuffer,
    pub index_count: u32,
    /// Posiciones locales + índices para BLAS/BVH (RT v2).
    pub rt_positions: Vec<[f32; 3]>,
    pub rt_uvs: Vec<[f32; 2]>,
    pub rt_indices: Vec<u32>,
    /// Índices RT en GPU cuando difieren del draw (p. ej. suelo single-sided).
    pub rt_index_buffer: Option<GpuBuffer>,
    /// Copia cuantizada que se reescribe en cada `update_dynamic`. Vive en la malla
    /// para no asignar un `Vec` nuevo por frame en el agua (`clear` + `extend`).
    gpu_vertices: Vec<GpuVertex>,
}

impl Mesh {
    pub fn rt_index_count(&self) -> u32 {
        self.rt_indices.len() as u32
    }

    pub fn rt_index_buffer(&self) -> &GpuBuffer {
        self.rt_index_buffer.as_ref().unwrap_or(&self.index_buffer)
    }

    /// Reescribe una malla creada con `upload_dynamic`. Devuelve `false` si los
    /// datos ya no caben en la capacidad reservada (el llamador debe recrearla).
    ///
    /// Los buffers son memoria `CpuToGpu` mapeada y se reescriben en el sitio:
    /// el llamador debe asegurarse de que la GPU está ociosa (`device_wait_idle`)
    /// antes de llamar si un frame anterior puede seguir dibujándolos. En el
    /// agua lo hace `water_sync_mesh`; `upload_dynamic` solo escribe buffers
    /// nuevos que ningún submit ha visto todavía.
    pub fn update_dynamic(&mut self, vertices: &[Vertex], indices: &[u32]) -> bool {
        self.gpu_vertices.clear();
        self.gpu_vertices
            .extend(vertices.iter().map(GpuVertex::from));
        let vertex_bytes = bytemuck::cast_slice(&self.gpu_vertices);
        let index_bytes = bytemuck::cast_slice(indices);
        if vertex_bytes.len() as u64 > self.vertex_buffer.size
            || index_bytes.len() as u64 > self.index_buffer.size
        {
            return false;
        }
        if self.vertex_buffer.write(0, vertex_bytes).is_err()
            || self.index_buffer.write(0, index_bytes).is_err()
        {
            return false;
        }
        self.index_count = indices.len() as u32;
        // `clear` + `extend` reutiliza la capacidad: sin esto cada frame de
        // animación asignaría tres `Vec` nuevos para los datos de raytracing.
        self.rt_positions.clear();
        self.rt_positions
            .extend(vertices.iter().map(|vertex| vertex.position));
        self.rt_uvs.clear();
        self.rt_uvs.extend(vertices.iter().map(|vertex| vertex.uv));
        self.rt_indices.clear();
        self.rt_indices.extend_from_slice(indices);
        true
    }
}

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

// ---------------------------------------------------------------------------
// Per-instance data for the instanced rendering pipeline
// ---------------------------------------------------------------------------

/// Rama legacy de la ruta `texture_2d_array` del pipeline forward. PNG de UI en pantalla: solo
/// `screen_hud_image`.
#[allow(dead_code)]
pub const RENDER_KIND_HUD_OVERLAY: f32 = 3.0;

/// Terreno generado. El fragmento mezcla hierba, tierra, arcilla, arena, piedra
/// y nieve a partir de la capa base guardada en `tex_layer_pad.w`.
pub const RENDER_KIND_TERRAIN: f32 = 4.0;

/// Fantasma de colocación. Alpha uniforme (`flag_pad.y`), sin Fresnel de cristal
/// ni descartes por el alpha de la textura.
pub const RENDER_KIND_GHOST: f32 = 5.0;

/// Sentinel encoding "no material map" in `InstanceData::material_maps`.
/// It must stay strictly between the shader branches: `>= -0.5` means a
/// standard-array layer and `<= -1.5` a model-array layer (see
/// `has_material_map` in `shaders/raster/forward.frag`), so `-1.0` is neither.
pub const NO_MATERIAL_MAP: f32 = -1.0;

// ---------------------------------------------------------------------------
/// Data uploaded per draw instance to the GPU.
///
/// Layout (160 bytes):
///   offset   0..64  → model matrix, column-major (4 × vec4<f32>)
///   offset  64..80  → flag_pad  (x = selection flag, y = alpha, z = render_kind, w = roughness o -1)
///   offset  80..96  → tex_layer_pad  (x = capa albedo; y = metallic; z = probe index; w = ior/terrain base)
///   offset  96..112 → base_color_factor
///   offset 112..128 → emissive_factor (xyz emissive, w = normal_scale;
///                     0 en instancias legadas se lee como 1.0 en el shader)
///   offset 128..144 → material_maps (x = MR layer, y = AO layer, z = emissive layer, w = normal layer)
///   offset 144..160 → alpha_params (x = alphaCutoff glTF, y = alphaMode 0/1/2, z,w = 0)
///
/// Los material maps codifican array + capa en el MISMO float (ver
/// [`material_map_layer_f32`]): `-1` = sin mapa, `>= 0` = capa del array
/// estándar y `<= -2` = capa del array de modelos.
///
/// Coincide con las locations 3..11 de `InstanceInput` en `shaders/raster/forward.vert`.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InstanceData {
    pub model: [[f32; 4]; 4],
    pub flag_pad: [f32; 4], // x: selección/hover, y: alpha, z: render_kind, w: roughness (-1 = default)
    pub tex_layer_pad: [f32; 4], // x: capa albedo; y: metallic; z probe; w ior/terrain base
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 4], // xyz emissive, w = glTF normalTexture.scale
    pub material_maps: [f32; 4], // x: MR, y: AO, z: emissive, w: normal (ver `material_map_layer_f32`)
    /// x = glTF `alphaCutoff` (MASK), y = `alphaMode` (0 OPAQUE, 1 MASK, 2 BLEND).
    /// Sin este dato el shader descartaba todo texel con alfa < 0.98 en el pase
    /// opaco y las tarjetas de pelo MASK/BLEND desaparecían al colocar la
    /// entidad (el ghost, con descarte desactivado, las mostraba completas).
    pub alpha_params: [f32; 4],
}

/// Codifica una capa de material map para `InstanceData::material_maps`.
///
/// Los dos arrays (estándar y de modelos) numeran sus capas desde 0, así que la
/// capa sola no dice de dónde leer. `HI_RES_LAYER_TAG` no viaja en el float tal
/// cual: `2^31 + capa` no es representable en `f32` (a exponente 31 la mantisa
/// avanza de 256 en 256, y cualquier capa < 256 se redondearía a `2^31`). Por eso
/// el array se marca con el signo, que sí es exacto:
/// `capa` (>= 0) para el array estándar y `-(capa + 2)` para el de modelos, con
/// `-1` reservado a "sin mapa". `layer` debe ser una capa real, no el centinela
/// `u32::MAX`.
#[must_use]
pub fn material_map_layer_f32(layer: u32) -> f32 {
    if crate::engine3d::texture::layer_block_array_slot(layer).is_some() {
        -(crate::engine3d::texture::untag_layer(layer) as f32 + 2.0)
    } else {
        layer as f32
    }
}

impl InstanceData {
    pub fn new(model: glam::Mat4, flag: f32, tex_layer: u32) -> Self {
        Self {
            model: model.to_cols_array_2d(),
            flag_pad: [flag, 1.0, 0.0, -1.0],
            // z = índice de reflection probe (-1 = sin probe → entorno procedural).
            // La capa puede venir marcada del array 4K: el shader recibe solo el
            // índice Vulkan real, dentro de la imagen enlazada en el set correcto.
            tex_layer_pad: [untag_layer(tex_layer) as f32, 0.0, -1.0, 0.0],
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            // w = normal_scale por defecto (las piezas de modelo lo sobrescriben).
            emissive_factor: [0.0, 0.0, 0.0, 1.0],
            material_maps: [NO_MATERIAL_MAP; 4],
            // OPAQUE con cutoff por defecto: el shader conserva el descarte
            // histórico (<0.98 opaco / >=0.98 blend) hasta que la pieza fija modo.
            alpha_params: [0.5, 0.0, 0.0, 0.0],
        }
    }
}

/// Modos `alphaMode` glTF que viajan en `InstanceData::alpha_params[1]`.
pub const ALPHA_MODE_OPAQUE: u8 = 0;
pub const ALPHA_MODE_MASK: u8 = 1;
pub const ALPHA_MODE_BLEND: u8 = 2;

/// Pone el alphaMode/alphaCutoff glTF de una pieza en la instancia.
pub fn apply_alpha_params(inst: &mut InstanceData, alpha_mode: u8, alpha_cutoff: f32) {
    inst.alpha_params = [alpha_cutoff, alpha_mode as f32, 0.0, 0.0];
}

/// Misma disposición que `InstanceData` más la base de paleta por instancia
/// (offset 160, location 16): permite instanciar la misma pieza en varios
/// personajes con un solo draw, porque cada instancia lee SU paleta del SSBO
/// (`palette[joint_base[x] + joint]`). `prepare_uploads` parchea este campo
/// en los bytes ya empaquetados; en CPU queda a cero siempre.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinnedInstanceData {
    pub model: [[f32; 4]; 4],
    pub flag_pad: [f32; 4],
    pub tex_layer_pad: [f32; 4],
    pub base_color_factor: [f32; 4],
    pub emissive_factor: [f32; 4],
    pub material_maps: [f32; 4],
    pub alpha_params: [f32; 4],
    /// Base (en matrices de 64 B) de la paleta de esta instancia en el SSBO
    /// de joints del frame. Solo `x` se usa; el resto viaja a cero.
    pub joint_base: [u32; 4],
}

impl SkinnedInstanceData {
    pub fn from_instance(inst: &InstanceData) -> Self {
        Self {
            model: inst.model,
            flag_pad: inst.flag_pad,
            tex_layer_pad: inst.tex_layer_pad,
            base_color_factor: inst.base_color_factor,
            emissive_factor: inst.emissive_factor,
            material_maps: inst.material_maps,
            alpha_params: inst.alpha_params,
            joint_base: [0; 4],
        }
    }
}

// ---------------------------------------------------------------------------
// Loader de archivos .glb / .gltf
// ---------------------------------------------------------------------------
// Helper: sube vértices e índices a la GPU
// ---------------------------------------------------------------------------
pub struct SkinnedMesh {
    pub vertex_buffer: GpuBuffer,
    pub index_buffer: GpuBuffer,
    pub index_count: u32,
}

pub fn upload_skinned(
    gpu: &SharedGpu,
    vertices: &[SkinnedVertex],
    indices: &[u32],
    label: &str,
) -> SkinnedMesh {
    log::debug!(
        "[skinned] {label}: verts={} tris={}",
        vertices.len(),
        indices.len() / 3
    );
    let vbo_name = format!("{label}-skinned-vbo");
    let ibo_name = format!("{label}-skinned-ibo");
    // El VBO se sube en el layout compacto de GPU (40 B); la conversión se hace aquí
    // para que el `.raiasset` siga guardando el vértice en `f32`.
    let gpu_vertices: Vec<GpuSkinnedVertex> = vertices.iter().map(GpuSkinnedVertex::from).collect();
    // VBO e IBO en una sola tanda: un staging, un submit y una espera.
    let mut buffers = gpu
        .create_buffers_with_data_device_local(&[
            (
                bytemuck::cast_slice(&gpu_vertices),
                VERTEX_USAGE_RAW,
                vbo_name.as_str(),
            ),
            (
                bytemuck::cast_slice(indices),
                INDEX_USAGE_RAW,
                ibo_name.as_str(),
            ),
        ])
        .expect("no se pudieron crear los buffers skinned")
        .into_iter();
    let vertex_buffer = buffers.next().expect("falta el buffer de vértices skinned");
    let index_buffer = buffers.next().expect("falta el buffer de índices skinned");
    SkinnedMesh {
        vertex_buffer,
        index_buffer,
        index_count: indices.len() as u32,
    }
}

pub fn upload(
    gpu: &SharedGpu,
    vertices: &[Vertex],
    indices: &[u32],
    label: &str,
    rt_indices: Option<&[u32]>,
) -> Mesh {
    let rt_indices_vec: Vec<u32> = rt_indices
        .map(|s| s.to_vec())
        .unwrap_or_else(|| indices.to_vec());
    let rt_positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
    let rt_uvs: Vec<[f32; 2]> = vertices.iter().map(|v| v.uv).collect();
    // Mismo layout compacto de 24 B que `pipelines::static_vertex()`. El BVH/BLAS lee las
    // posiciones de este buffer con `vertex_stride = size_of::<GpuVertex>()`.
    let gpu_vertices: Vec<GpuVertex> = vertices.iter().map(GpuVertex::from).collect();
    // VBO, IBO y el IBO alternativo de RT comparten staging y submit: una malla
    // cuesta un `one_shot` en vez de 2-3.
    let has_rt_ibo = rt_indices.is_some() && rt_indices_vec.len() != indices.len();
    let vbo_name = format!("{label}-vbo");
    let ibo_name = format!("{label}-ibo");
    let rt_ibo_name = format!("{label}-rt-ibo");
    let mut uploads: Vec<(&[u8], vk::BufferUsageFlags, &str)> = vec![
        (
            bytemuck::cast_slice(&gpu_vertices),
            VERTEX_USAGE_RAW,
            vbo_name.as_str(),
        ),
        (
            bytemuck::cast_slice(indices),
            INDEX_USAGE_RAW,
            ibo_name.as_str(),
        ),
    ];
    if has_rt_ibo {
        uploads.push((
            bytemuck::cast_slice(&rt_indices_vec),
            INDEX_USAGE_RAW,
            rt_ibo_name.as_str(),
        ));
    }
    let mut buffers = gpu
        .create_buffers_with_data_device_local(&uploads)
        .expect("no se pudieron crear los buffers de la malla")
        .into_iter();
    let vertex_buffer = buffers.next().expect("falta el buffer de vértices");
    let index_buffer = buffers.next().expect("falta el buffer de índices");
    let rt_index_buffer = if has_rt_ibo {
        Some(buffers.next().expect("falta el buffer de índices RT"))
    } else {
        None
    };
    Mesh {
        vertex_buffer,
        index_buffer,
        index_count: indices.len() as u32,
        rt_positions,
        rt_uvs,
        rt_indices: rt_indices_vec,
        rt_index_buffer,
        gpu_vertices: Vec::new(),
    }
}

/// Como `upload`, pero con capacidad de sobra para reescribir los buffers cada
/// frame sin crear/destruir memoria Vulkan (lo usa el agua al interpolar ticks).
pub fn upload_dynamic(gpu: &SharedGpu, vertices: &[Vertex], indices: &[u32], label: &str) -> Mesh {
    let vertex_capacity = (vertices.len() * 3).max(256);
    let index_capacity = (indices.len() * 3).max(512);
    let vertex_buffer = gpu
        .create_buffer(
            vertex_capacity as u64 * std::mem::size_of::<GpuVertex>() as u64,
            VERTEX_USAGE_RAW,
            gpu_allocator::MemoryLocation::CpuToGpu,
            &format!("{label}-vbo"),
        )
        .expect("no se pudo crear el buffer dinámico de vértices");
    let index_buffer = gpu
        .create_buffer(
            index_capacity as u64 * std::mem::size_of::<u32>() as u64,
            INDEX_USAGE_RAW,
            gpu_allocator::MemoryLocation::CpuToGpu,
            &format!("{label}-ibo"),
        )
        .expect("no se pudo crear el buffer dinámico de índices");
    let mut mesh = Mesh {
        vertex_buffer,
        index_buffer,
        index_count: 0,
        rt_positions: Vec::new(),
        rt_uvs: Vec::new(),
        rt_indices: Vec::new(),
        rt_index_buffer: None,
        gpu_vertices: Vec::new(),
    };
    debug_assert!(mesh.update_dynamic(vertices, indices));
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_map_layer_encoding_is_exact_and_distinguishes_arrays() {
        // Array estándar: la capa va directa y se recupera con el mismo float.
        for layer in [0u32, 7, 255] {
            let encoded = material_map_layer_f32(layer);
            assert_eq!(encoded, layer as f32);
            assert!(
                encoded >= -0.5,
                "un map del array estándar nunca es 'sin map'"
            );
        }
        // Array de modelos: el signo marca el array y la capa sale exacta.
        for layer in [0u32, 7, 255] {
            let encoded = material_map_layer_f32(crate::engine3d::texture::tag_hi_res_layer(layer));
            assert_eq!(encoded, -(layer as f32) - 2.0);
            assert!(encoded <= -1.5, "el shader lo trata como capa de modelos");
            assert_eq!(-encoded - 2.0, layer as f32);
        }
        // La etiqueta cruda (2^31 + capa) se redondearía a 2^31 en f32: se perdería
        // la capa y el shader leería siempre la capa 0.
        let tag = crate::engine3d::texture::HI_RES_LAYER_TAG;
        assert_eq!((tag + 7) as f32, tag as f32, "2^31 + capa no cabe en f32");
    }

    #[test]
    fn instance_data_new_defaults_all_material_maps_to_no_map() {
        // Rust mirror of `has_material_map` in shaders/raster/forward.frag.
        fn has_material_map(encoded: f32) -> bool {
            encoded >= -0.5 || encoded <= -1.5
        }

        let inst = InstanceData::new(glam::Mat4::IDENTITY, 0.0, 0);
        for (idx, encoded) in inst.material_maps.iter().enumerate() {
            assert_eq!(*encoded, NO_MATERIAL_MAP, "component {idx}");
            assert!(
                *encoded < -0.5,
                "component {idx} must be below the standard-array branch"
            );
            assert!(
                !has_material_map(*encoded),
                "component {idx} must read as 'no map' in the shader"
            );
        }
    }

    #[test]
    fn generate_tangents_produces_orthonormal_basis() {
        let mut vertices = vec![
            Vertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                tangent: [0.0; 4],
            },
            Vertex {
                position: [1.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
                tangent: [0.0; 4],
            },
            Vertex {
                position: [1.0, 1.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
                tangent: [0.0; 4],
            },
            Vertex {
                position: [0.0, 1.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 1.0],
                tangent: [0.0; 4],
            },
        ];
        let indices = vec![0, 1, 2, 2, 3, 0];
        generate_tangents(&mut vertices, &indices);
        for v in &vertices {
            let n = glam::Vec3::from_array(v.normal);
            let t = glam::Vec3::from_array([v.tangent[0], v.tangent[1], v.tangent[2]]);
            assert!((t.length() - 1.0).abs() < 1e-3, "tangent not normalized");
            assert!(n.dot(t).abs() < 1e-3, "tangent not orthogonal to normal");
            assert!(v.tangent[3].abs() == 1.0);
            // For this quad, tangent should point along +X (U direction)
            assert!(t.x > 0.9, "expected +X tangent, got {t:?}");
        }
    }

    #[test]
    fn generate_tangents_keeps_authored_tangents() {
        let authored = [0.0, 0.0, 1.0, -1.0];
        let mut vertices = vec![
            Vertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                tangent: authored,
            },
            Vertex {
                position: [1.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
                tangent: MISSING_TANGENT,
            },
            Vertex {
                position: [1.0, 1.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
                tangent: MISSING_TANGENT,
            },
            Vertex {
                position: [0.0, 1.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 1.0],
                tangent: MISSING_TANGENT,
            },
        ];
        let indices = vec![0, 1, 2, 2, 3, 0];

        generate_tangents(&mut vertices, &indices);

        assert_eq!(
            vertices[0].tangent, authored,
            "la tangente autoral no se pisa"
        );
        for vertex in &vertices[1..] {
            let t =
                glam::Vec3::from_array([vertex.tangent[0], vertex.tangent[1], vertex.tangent[2]]);
            assert!((t.length() - 1.0).abs() < 1e-3, "tangente sin rellenar");
        }
    }

    #[test]
    fn tangent_from_bitangent_derives_handedness() {
        let right = tangent_from_bitangent([2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 1.0]);
        assert!(
            (right[0] - 1.0).abs() < 1e-6,
            "la tangente debe normalizarse"
        );
        assert_eq!(right[3], 1.0);

        let mirrored = tangent_from_bitangent([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(mirrored[3], -1.0);

        assert_eq!(
            tangent_from_bitangent([0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            MISSING_TANGENT
        );
    }

    #[test]
    fn gpu_vertex_layouts_are_half_the_cpu_ones() {
        // CPU (autoría y `.raiasset`): 48 / 80 B, intactos.
        assert_eq!(std::mem::size_of::<Vertex>(), 48);
        assert_eq!(std::mem::size_of::<SkinnedVertex>(), 80);
        // GPU: la mitad, que es el objetivo del cambio.
        assert_eq!(std::mem::size_of::<GpuVertex>(), 24);
        assert_eq!(std::mem::size_of::<GpuSkinnedVertex>(), 40);
    }

    /// Offsets de cada atributo dentro del bloque compacto. Un campo que se mueva sin tocar
    /// `pipelines::static_vertex()` / `skinned_vertex()` dibuja basura sin que falle la capa
    /// de validación (ya pasó con la tangente skinned: raptor invisible).
    #[test]
    fn gpu_vertex_offsets_are_packed() {
        use std::mem::offset_of;

        assert_eq!(offset_of!(GpuVertex, position), 0);
        assert_eq!(offset_of!(GpuVertex, normal_oct), 12);
        assert_eq!(offset_of!(GpuVertex, tangent_oct), 16);
        assert_eq!(offset_of!(GpuVertex, uv), 20);

        assert_eq!(offset_of!(GpuSkinnedVertex, position), 0);
        assert_eq!(offset_of!(GpuSkinnedVertex, normal_oct), 12);
        assert_eq!(offset_of!(GpuSkinnedVertex, tangent_oct), 16);
        assert_eq!(offset_of!(GpuSkinnedVertex, uv), 20);
        assert_eq!(offset_of!(GpuSkinnedVertex, joints), 24);
        assert_eq!(offset_of!(GpuSkinnedVertex, weights), 32);
    }

    /// `assets::load` reutiliza la asignación del `.raiasset` con `bytemuck::cast_vec`,
    /// que reinterpreta los bytes: los dos tipos de CPU tienen que compartir tamaño y offset
    /// de cada campo, no solo "parecerse". Si alguien añade un campo a uno solo, la malla
    /// se dibuja con posiciones y atributos desplazados.
    ///
    /// El chunk del asset NO cambia con la cuantización: la conversión a [`GpuVertex`] /
    /// [`GpuSkinnedVertex`] ocurre después, en `upload` / `upload_skinned`.
    #[test]
    fn serialized_vertex_layouts_match_the_cpu_ones() {
        use rai_engine_core::assets::{SkinnedMeshVertex, StaticMeshVertex};
        use std::mem::{offset_of, size_of};

        assert_eq!(size_of::<StaticMeshVertex>(), size_of::<Vertex>());
        assert_eq!(
            offset_of!(StaticMeshVertex, position),
            offset_of!(Vertex, position)
        );
        assert_eq!(
            offset_of!(StaticMeshVertex, normal),
            offset_of!(Vertex, normal)
        );
        assert_eq!(offset_of!(StaticMeshVertex, uv), offset_of!(Vertex, uv));
        assert_eq!(
            offset_of!(StaticMeshVertex, tangent),
            offset_of!(Vertex, tangent)
        );

        assert_eq!(size_of::<SkinnedMeshVertex>(), size_of::<SkinnedVertex>());
        assert_eq!(
            offset_of!(SkinnedMeshVertex, position),
            offset_of!(SkinnedVertex, position)
        );
        assert_eq!(
            offset_of!(SkinnedMeshVertex, normal),
            offset_of!(SkinnedVertex, normal)
        );
        assert_eq!(
            offset_of!(SkinnedMeshVertex, uv),
            offset_of!(SkinnedVertex, uv)
        );
        assert_eq!(
            offset_of!(SkinnedMeshVertex, tangent),
            offset_of!(SkinnedVertex, tangent)
        );
        assert_eq!(
            offset_of!(SkinnedMeshVertex, joints),
            offset_of!(SkinnedVertex, joints)
        );
        assert_eq!(
            offset_of!(SkinnedMeshVertex, weights),
            offset_of!(SkinnedVertex, weights)
        );
    }

    /// Direcciones de prueba deterministas (fibonacci esfera) + las direcciones "difíciles"
    /// del octaédrico: polos, aristas y las cuatro esquinas del rombo.
    fn sample_directions() -> Vec<[f32; 3]> {
        let mut directions = vec![
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.577_350_26, 0.577_350_26, 0.577_350_26],
            [-0.577_350_26, 0.577_350_26, -0.577_350_26],
            [0.707_106_77, 0.0, -0.707_106_77],
        ];
        let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
        for index in 0..4096 {
            let y = 1.0 - (index as f32 / 4095.0) * 2.0;
            let radius = (1.0 - y * y).max(0.0).sqrt();
            let theta = golden * index as f32;
            directions.push([radius * theta.cos(), y, radius * theta.sin()]);
        }
        directions
    }

    fn max_angular_error_degrees(a: [f32; 3], b: [f32; 3]) -> f32 {
        let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
        dot.acos().to_degrees()
    }

    /// Error angular medido de la normal octaédrica. Con 16 bits el error máximo cae en el
    /// entorno de 0.03° (la zona doblada del hemisferio inferior es la que más pierde), unas
    /// 20 veces por debajo de los ~0.7° que ya impone un normal map de 8 bits.
    #[test]
    fn octahedral_normal_error_is_bounded() {
        let mut max_error: f32 = 0.0;
        let mut mean_error: f64 = 0.0;
        let directions = sample_directions();
        for direction in &directions {
            let decoded = oct_decode(oct_encode(*direction));
            let error = max_angular_error_degrees(*direction, decoded);
            mean_error += f64::from(error);
            max_error = max_error.max(error);
        }
        println!(
            "[vertex-layout] normal oct snorm16: error angular máx {max_error:.6}°, medio {:.6}°",
            mean_error / directions.len() as f64
        );
        assert!(
            max_error < 0.05,
            "el error angular de la normal se disparó: {max_error}°"
        );
    }

    /// Transcripción **literal** de `oct_to_direction` de `forward.vert` / `skinned.vert` /
    /// `shadow_skinned.vert` (misma secuencia y mismos literales), para detectar que una de
    /// las dos implementaciones se separó de la otra — igual que la `z` de BC5.
    fn glsl_oct_to_direction(raw: [i16; 2]) -> [f32; 3] {
        let e = [f32::from(raw[0]) / 32767.0, f32::from(raw[1]) / 32767.0];
        let mut n = [e[0], e[1], 1.0 - e[0].abs() - e[1].abs()];
        let fold = (-n[2]).max(0.0);
        if n[0] >= 0.0 {
            n[0] += -fold;
        } else {
            n[0] += fold;
        }
        if n[1] >= 0.0 {
            n[1] += -fold;
        } else {
            n[1] += fold;
        }
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        [n[0] / length, n[1] / length, n[2] / length]
    }

    #[test]
    fn oct_decode_matches_the_glsl_formula() {
        for direction in sample_directions() {
            let raw = oct_encode(direction);
            let cpu = oct_decode(raw);
            let glsl = glsl_oct_to_direction(raw);
            for axis in 0..3 {
                assert_eq!(
                    cpu[axis].to_bits(),
                    glsl[axis].to_bits(),
                    "eje {axis} de {raw:?}: {cpu:?} != {glsl:?}"
                );
            }
        }
        // Los valores extremos del `snorm16` también tienen que coincidir bit a bit.
        for raw in [[-32768i16, 0], [32767, 0], [0, -32768], [0, 32767]] {
            let cpu = oct_decode(raw);
            let glsl = glsl_oct_to_direction(raw);
            for axis in 0..3 {
                assert_eq!(cpu[axis].to_bits(), glsl[axis].to_bits());
            }
        }
    }

    /// La handedness viaja en el bit 0 de la segunda componente: se pierde 1 bit de los 16
    /// (15 efectivos) y el signo tiene que sobrevivir a la ida y vuelta.
    #[test]
    fn tangent_handedness_and_direction_survive_the_packed_bit() {
        let mut max_error: f32 = 0.0;
        for direction in sample_directions() {
            for handedness in [1.0_f32, -1.0_f32] {
                let tangent = [direction[0], direction[1], direction[2], handedness];
                let decoded = oct_decode_tangent(oct_encode_tangent(tangent));
                assert_eq!(decoded[3], handedness, "handedness perdida: {tangent:?}");
                max_error = max_error.max(max_angular_error_degrees(
                    [tangent[0], tangent[1], tangent[2]],
                    [decoded[0], decoded[1], decoded[2]],
                ));
            }
        }
        println!(
            "[vertex-layout] tangente oct snorm16 (15 bits): error angular máximo {max_error:.6}°"
        );
        assert!(
            max_error < 0.05,
            "error angular de la tangente: {max_error}°"
        );
    }

    /// Las UV se guardan en `f16`: el error es relativo (2^-11) y hay que dejarlo medido,
    /// porque el terreno y el suelo escalan las UV más allá de 1.0.
    #[test]
    fn half_float_uv_error_is_bounded() {
        let mut worst_abs: f32 = 0.0;
        let mut worst_relative: f32 = 0.0;
        let mut values = vec![0.0_f32, 1.0, -1.0, 0.5, 1.0 / 3.0, 2.3, 62.5];
        for step in 0..4096 {
            values.push(step as f32 * 0.015_259);
        }
        for value in values {
            let decoded = f16_value(f16_bits(value));
            let abs = (decoded - value).abs();
            worst_abs = worst_abs.max(abs);
            if abs > 0.0 {
                worst_relative = worst_relative.max(abs / value.abs());
            }
        }
        println!(
            "[vertex-layout] uv f16: error absoluto máx {worst_abs:.6}, relativo máx {worst_relative:.6}"
        );
        // 2^-11 = 4.883e-4; se deja el doble de margen por el redondeo al par más cercano.
        assert!(
            worst_relative <= 2.0 * 4.882_813e-4,
            "uv relativo: {worst_relative}"
        );
    }

    /// Pesos en `f16` y renormalización en el shader: el error que se cuela en la deformación
    /// es, como mucho, un par de ulps de `f16` sobre pesos que ya suman 1.
    #[test]
    fn half_float_weights_renormalized_stay_within_budget() {
        let mut worst: f32 = 0.0;
        let cases: [[f32; 4]; 6] = [
            [1.0, 0.0, 0.0, 0.0],
            [0.25, 0.25, 0.25, 0.25],
            [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0],
            [0.7, 0.2, 0.07, 0.03],
            [0.5, 0.5, 0.0, 0.0],
            [0.999_9, 0.000_1, 0.0, 0.0],
        ];
        for weights in cases {
            let gpu = GpuSkinnedVertex {
                position: [0.0; 3],
                normal_oct: oct_encode([0.0, 1.0, 0.0]),
                tangent_oct: oct_encode_tangent([1.0, 0.0, 0.0, 1.0]),
                uv: [0, 0],
                joints: [0, 1, 2, 3],
                weights: weights.map(f16_bits),
            };
            let decoded = gpu.weights();
            let sum: f32 = decoded.iter().sum();
            assert!((sum - 1.0).abs() < 1e-6, "los pesos no suman 1: {sum}");
            for (got, want) in decoded.iter().zip(weights) {
                worst = worst.max((got - want).abs());
            }
        }
        println!("[vertex-layout] pesos f16 renormalizados: error máx por componente {worst:.8}");
        assert!(worst < 2.0 / 1024.0, "error de pesos: {worst}");
    }

    /// La posición va en `f32` sin tocar (es lo que usa el BVH/BLAS y la silueta) y los
    /// joints salen exactos para cualquier paleta que quepa en `u16`.
    #[test]
    fn positions_are_lossless_and_joints_are_exact() {
        let vertex = SkinnedVertex {
            position: [12.345_679, -0.000_123_456_79, 987.654_3],
            normal: [0.0, 1.0, 0.0],
            uv: [0.3, 0.7],
            tangent: [1.0, 0.0, 0.0, 1.0],
            joints: [0, 1, 254, 4095],
            weights: [1.0, 0.0, 0.0, 0.0],
        };
        let gpu = GpuSkinnedVertex::from(&vertex);
        assert_eq!(gpu.position, vertex.position);
        assert_eq!(gpu.joints, [0, 1, 254, 4095]);
    }
}
