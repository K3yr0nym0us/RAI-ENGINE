use ash::vk;
use rai_engine_vulkan::VulkanError;
use rai_engine_vulkan::gpu::{
    GraphicsPipelineDesc, alpha_blend_attachment, create_graphics_pipeline, vertex_attribute,
};

use crate::engine2d::mesh::Mesh;

/// Offset y primo de FNV-1a de 64 bits: los mismos que usa `bundled_demo::content_stamp`.
const HASH_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const HASH_PRIME: u64 = 0x0100_0000_01b3;

/// Firma de contenido de una lista de mallas.
///
/// Antes solo miraba cantidades (nº de mallas y suma de vértices + índices), así que un cambio de
/// posiciones/UVs o de orden con los mismos totales no volvía a subir los buffers y la escena
/// dibujaba la geometría vieja. El hash de los bytes cubre ese caso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MeshSignature {
    mesh_count: usize,
    vertex_count: usize,
    index_count: usize,
    content_hash: u64,
}

/// Hash FNV-1a de 64 bits alimentado por palabras de 8 bytes.
///
/// Coste: un `xor` + un `imul` encadenados por palabra (≈4-5 ciclos cada 8 bytes, ≈0.6
/// ciclos/byte). El mismo lazo byte a byte encadena esas dos operaciones por byte (≈4
/// ciclos/byte), ocho veces más. Sin asignaciones y sobre datos que ya están en CPU.
fn hash_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    let (words, tail) = bytes.as_chunks::<8>();
    for word in words {
        hash ^= u64::from_le_bytes(*word);
        hash = hash.wrapping_mul(HASH_PRIME);
    }
    for &byte in tail {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(HASH_PRIME);
    }
    hash
}

/// Firma de una lista de mallas: conteos + hash de vértices, índices y `index_count`.
///
/// Se recalcula cada frame porque los `Vec` del motor se pueden mutar in situ (misma longitud,
/// otro contenido) sin que el renderer se entere, y cachear por `Mesh` obligaría a tocar el
/// motor. Coste estimado con los tamaños reales: la escena 2D canónica es un quad de 4 vértices
/// (4×32 B) + 6 índices (24 B) = 152 B ⇒ ~30 ns/frame; el peor caso realista (herramienta de
/// dibujo con 200 mallas de ~1 KB) son ~200 KB ⇒ ~40 µs/frame, ≈0.2 % de un frame de 16,6 ms.
pub(super) fn mesh_list_signature(meshes: &[Mesh]) -> MeshSignature {
    let mut vertex_count = 0;
    let mut index_count = 0;
    let mut content_hash = HASH_OFFSET;
    for mesh in meshes {
        vertex_count += mesh.vertices.len();
        index_count += mesh.indices.len();
        content_hash = hash_bytes(content_hash, bytemuck::cast_slice(&mesh.vertices));
        content_hash = hash_bytes(content_hash, bytemuck::cast_slice(&mesh.indices));
        // `index_count` es el nº de índices que se dibuja y no tiene por qué coincidir con
        // `indices.len()`; entra en la firma para no reutilizar buffers con otro draw.
        content_hash ^= u64::from(mesh.index_count);
        content_hash = content_hash.wrapping_mul(HASH_PRIME);
    }
    MeshSignature {
        mesh_count: meshes.len(),
        vertex_count,
        index_count,
        content_hash,
    }
}

pub(super) struct DepthConfig {
    pub(super) format: vk::Format,
    pub(super) test: bool,
    pub(super) write: bool,
    pub(super) compare: vk::CompareOp,
}

pub(super) fn area(extent: vk::Extent2D) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D::default(),
        extent,
    }
}

pub(super) fn set_viewport(device: &ash::Device, cmd: vk::CommandBuffer, extent: vk::Extent2D) {
    set_viewport_at(device, cmd, vk::Offset2D::default(), extent);
}

pub(super) fn set_viewport_at(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    offset: vk::Offset2D,
    extent: vk::Extent2D,
) {
    let viewport = vk::Viewport {
        x: offset.x as f32,
        y: (offset.y + extent.height as i32) as f32,
        width: extent.width as f32,
        height: -(extent.height as f32),
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let scissor = vk::Rect2D { offset, extent };
    unsafe {
        device.cmd_set_viewport(cmd, 0, &[viewport]);
        device.cmd_set_scissor(cmd, 0, &[scissor]);
    }
}

pub(super) fn scene_vertex_attributes() -> Vec<vk::VertexInputAttributeDescription> {
    vec![
        vertex_attribute(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
        vertex_attribute(1, 0, vk::Format::R32G32B32_SFLOAT, 12),
        vertex_attribute(2, 0, vk::Format::R32G32_SFLOAT, 24),
        vertex_attribute(3, 1, vk::Format::R32G32B32A32_SFLOAT, 0),
        vertex_attribute(4, 1, vk::Format::R32G32B32A32_SFLOAT, 16),
        vertex_attribute(5, 1, vk::Format::R32G32B32A32_SFLOAT, 32),
        vertex_attribute(6, 1, vk::Format::R32G32B32A32_SFLOAT, 48),
        vertex_attribute(7, 1, vk::Format::R32G32B32A32_SFLOAT, 64),
        vertex_attribute(8, 1, vk::Format::R32G32B32A32_SFLOAT, 80),
    ]
}

pub(super) fn line_vertex_attributes() -> Vec<vk::VertexInputAttributeDescription> {
    vec![
        vertex_attribute(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
        vertex_attribute(1, 0, vk::Format::R32G32B32A32_SFLOAT, 12),
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn make_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: vk::ShaderModule,
    bindings: &[vk::VertexInputBindingDescription],
    attributes: &[vk::VertexInputAttributeDescription],
    colors: &[vk::Format],
    depth: Option<DepthConfig>,
    blend: bool,
    cull: vk::CullModeFlags,
    topology: vk::PrimitiveTopology,
) -> Result<vk::Pipeline, VulkanError> {
    let attachments: Vec<vk::PipelineColorBlendAttachmentState> = colors
        .iter()
        .map(|_| alpha_blend_attachment(blend, vk::ColorComponentFlags::RGBA))
        .collect();
    let (depth_format, depth_test, depth_write, depth_compare) = match depth {
        Some(depth) => (Some(depth.format), depth.test, depth.write, depth.compare),
        None => (None, false, false, vk::CompareOp::ALWAYS),
    };
    let desc = GraphicsPipelineDesc {
        layout,
        vert,
        frag: Some(frag),
        vertex_bindings: bindings,
        vertex_attributes: attributes,
        color_formats: colors,
        depth_format,
        depth_test,
        depth_write,
        depth_compare,
        depth_bias: false,
        blend_attachments: &attachments,
        topology,
        cull_mode: cull,
        rasterization_samples: vk::SampleCountFlags::TYPE_1,
        view_mask: 0,
        vertex_specialization: None,
    };
    create_graphics_pipeline(device, cache, &desc)
}
pub(super) fn vk_msg(context: &str, error: vk::Result) -> VulkanError {
    if matches!(
        error,
        vk::Result::ERROR_DEVICE_LOST
            | vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
            | vk::Result::ERROR_OUT_OF_HOST_MEMORY
    ) {
        log::error!("Fallo crítico de GPU al {context}: {error:?}");
    }
    VulkanError::new(format!("{context}: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine2d::mesh::Vertex;

    /// Quad unitario desplazado en X: mismo tamaño, contenido distinto.
    fn quad_at(x: f32) -> Mesh {
        Mesh {
            index_count: 6,
            vertices: vec![
                Vertex {
                    position: [x - 0.5, -0.5, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                },
                Vertex {
                    position: [x + 0.5, -0.5, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [1.0, 0.0],
                },
                Vertex {
                    position: [x + 0.5, 0.5, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [1.0, 1.0],
                },
                Vertex {
                    position: [x - 0.5, 0.5, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [0.0, 1.0],
                },
            ],
            indices: vec![0, 1, 2, 2, 3, 0],
        }
    }

    #[test]
    fn same_counts_different_positions_change_signature() {
        let a = mesh_list_signature(std::slice::from_ref(&quad_at(0.0)));
        let b = mesh_list_signature(std::slice::from_ref(&quad_at(1.0)));
        // La firma vieja (solo conteos) habría dicho que son iguales.
        assert_eq!(a.mesh_count, b.mesh_count);
        assert_eq!(a.vertex_count, b.vertex_count);
        assert_eq!(a.index_count, b.index_count);
        assert_ne!(a, b);
        assert_ne!(a.content_hash, b.content_hash);
    }

    #[test]
    fn same_counts_reordered_indices_change_signature() {
        let mut reordered = quad_at(0.0);
        reordered.indices = vec![0, 2, 1, 1, 2, 3];
        let a = mesh_list_signature(std::slice::from_ref(&quad_at(0.0)));
        let b = mesh_list_signature(std::slice::from_ref(&reordered));
        assert_eq!(a.vertex_count, b.vertex_count);
        assert_eq!(a.index_count, b.index_count);
        assert_ne!(a, b);
    }

    #[test]
    fn draw_count_is_part_of_the_signature() {
        let mut other_draw = quad_at(0.0);
        other_draw.index_count = 3;
        let a = mesh_list_signature(std::slice::from_ref(&quad_at(0.0)));
        let b = mesh_list_signature(std::slice::from_ref(&other_draw));
        assert_ne!(a, b);
    }

    #[test]
    fn identical_content_repeats_signature() {
        // Un frame sin cambios no debe re-subir buffers.
        let a = mesh_list_signature(&[quad_at(0.0), quad_at(2.0)]);
        let b = mesh_list_signature(&[quad_at(0.0), quad_at(2.0)]);
        assert_eq!(a, b);
    }
}
