use super::vertex::{SkinnedVertex, Vertex};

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
