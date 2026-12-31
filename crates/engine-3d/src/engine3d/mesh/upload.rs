use ash::vk;

use crate::engine3d::vulkan::{GpuBuffer, SharedGpu};

use super::vertex::{GpuSkinnedVertex, GpuVertex, SkinnedVertex, Vertex};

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
    /// BVH perezoso de picking sobre `rt_positions`/`rt_indices`.
    pub(crate) pick_bvh: crate::engine3d::mesh::PickBvhCache,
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
        self.pick_bvh.invalidate();
        true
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
    /// Distance LODs over the same vertices.
    pub lods: [Option<(GpuBuffer, u32)>; 2],
}

impl SkinnedMesh {
    /// Index buffer and count of a distance level.
    pub fn lod_indices(&self, level: u8) -> (&GpuBuffer, u32) {
        let wanted = usize::from(level.min(2));
        match self.lods[..wanted].iter().rev().flatten().next() {
            Some((buffer, count)) => (buffer, *count),
            None => (&self.index_buffer, self.index_count),
        }
    }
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
    // para que la edición en CPU siga en `f32`.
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
    let positions: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
    let lods = crate::engine3d::config_3d::mesh_lod::index_lods(&positions, indices).map(|lod| {
        let lod = lod?;
        let buffer = gpu
            .create_buffers_with_data_device_local(&[(
                bytemuck::cast_slice(&lod),
                INDEX_USAGE_RAW,
                ibo_name.as_str(),
            )])
            .ok()?
            .pop()?;
        Some((buffer, lod.len() as u32))
    });
    SkinnedMesh {
        vertex_buffer,
        index_buffer,
        index_count: indices.len() as u32,
        lods,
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
        pick_bvh: Default::default(),
    }
}

/// New host-visible buffers sized to the data: no submit and no wait, for
/// meshes rebuilt while a brush is held. The replaced mesh retires deferred.
pub fn upload_mapped(gpu: &SharedGpu, vertices: &[Vertex], indices: &[u32], label: &str) -> Mesh {
    let buffer = |size: usize, usage, name: String| {
        gpu.create_buffer(
            size as u64,
            usage,
            gpu_allocator::MemoryLocation::CpuToGpu,
            &name,
        )
        .expect("no se pudo crear el buffer de esculpido")
    };
    let mut mesh = Mesh {
        vertex_buffer: buffer(
            vertices.len() * std::mem::size_of::<GpuVertex>(),
            VERTEX_USAGE_RAW,
            format!("{label}-vbo"),
        ),
        index_buffer: buffer(
            std::mem::size_of_val(indices),
            INDEX_USAGE_RAW,
            format!("{label}-ibo"),
        ),
        index_count: 0,
        rt_positions: Vec::new(),
        rt_uvs: Vec::new(),
        rt_indices: Vec::new(),
        rt_index_buffer: None,
        gpu_vertices: Vec::new(),
        pick_bvh: Default::default(),
    };
    let written = mesh.update_dynamic(vertices, indices);
    debug_assert!(written);
    mesh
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
        pick_bvh: Default::default(),
    };
    let written = mesh.update_dynamic(vertices, indices);
    debug_assert!(written);
    mesh
}
