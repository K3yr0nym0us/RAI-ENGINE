//! Frame 3D del motor sobre Ash (Vulkan).
//!
//! `State::render` graba el frame entero a través de
//! `crate::engine3d::vulkan::FrameRenderer` y presenta con el swapchain de Ash.

pub(super) use std::collections::hash_map::DefaultHasher;
pub(super) use std::hash::{Hash, Hasher};
pub(super) use std::sync::Arc;

pub(super) use glam::{Mat4, Vec3 as GlamVec3};
pub(super) use winit::dpi::PhysicalSize;

pub(super) use rai_engine_core::surface::{SurfacePresentError, SurfacePresentError::*};

pub(super) use crate::engine3d::bvh::{RtMaterialGpu, RtSceneBlob, RtTriangle};
pub(super) use crate::engine3d::config_3d::directional_light::light_up_for_cardinal;
pub(super) use crate::engine3d::config_3d::reflection_graphics::{
    ReflectionDebugView, ReflectionMode,
};
pub(super) use crate::engine3d::config_3d::shadow_cascades::{
    CascadeCamera, MAX_SHADOW_CASCADES, cascade_set,
};
pub(super) use crate::engine3d::config_3d::shadow_graphics::ShadowTier;
pub(super) use crate::engine3d::ecs::{MeshComponent, SurfacePbr};
pub(super) use crate::engine3d::vulkan::{
    FrameAcquire, FrameTarget, MeshBatch, RtBatch, ShadowDraw, SkinnedBatch,
};

pub(super) use super::{SceneUniforms, State};

/// Peso del IBL de sondas. `light_params.y` queda exclusivamente para la
/// oscuridad de sombra.
/// 1.0 = término físico `env * F * gloss`: el cubemap es LDR (≤1) y F ya acota el
/// aporte; un factor extra apagaría los metales (cromo/acero sin difusa propia).
pub(super) const PROBE_IBL_WEIGHT: f32 = 1.0;

/// Cascadas del frame, listas para volcar en `SceneUniforms` y en `FrameInput`.
pub(super) struct CascadeFrame {
    /// Camera the cascades were cut from.
    pub(super) camera: CascadeCamera,
    /// Una matriz luz·proyección por capa del array de sombras.
    pub(super) matrices: [[[f32; 4]; 4]; MAX_SHADOW_CASCADES],
    /// Borde lejano de cada cascada desde el ojo (`f32::MAX` en las inactivas).
    pub(super) splits: [f32; 4],
    /// Mitad del lado de la caja ortográfica por cascada (mundo).
    pub(super) extents: [f32; 4],
    /// (radio suave, fade, 1/lado, número de cascadas).
    pub(super) params: [f32; 4],
    pub(super) count: usize,
}

/// Secuencia de Halton para el jitter subpíxel de TAA.
pub(super) fn halton(index: u32, base: u32) -> f32 {
    let mut index = index;
    let mut f = 1.0;
    let mut result = 0.0;
    while index > 0 {
        f /= base as f32;
        result += f * (index % base) as f32;
        index /= base;
    }
    result
}

pub mod batches;
mod frame;
mod frame_batches;
mod frame_gizmos;
pub mod frustum;
mod instances;
mod lifecycle;
pub mod rt;
pub(crate) mod shadow_cull;
pub mod skinned;
pub(crate) mod static_scene;

pub(super) use self::batches::*;
pub(super) use self::frustum::*;
pub(super) use self::instances::*;
pub(super) use self::rt::*;
pub(super) use self::skinned::*;

/// Primera línea de un error Vulkan (el resto son sugerencias multilínea).
pub(super) fn first_line(message: &str) -> &str {
    message.lines().next().unwrap_or(message)
}

/// Paso del VBO estático que se entrega al BLAS del trazado de rayos.
///
/// El BLAS lee las posiciones con este paso; el raster las lee con el binding de
/// `pipelines::static_vertex()`. Si el layout de [`crate::engine3d::mesh::GpuVertex`]
/// cambia, este paso sigue al tipo pero el binding del pipeline es un literal: un
/// desfase entre ambos dibuja bien y traza mal, sin error de compilación. El test
/// `rt_blas_vertex_stride_matches_the_gpu_layout` lo ancla a `cargo test`.
pub(super) fn rt_blas_vertex_stride() -> u64 {
    std::mem::size_of::<crate::engine3d::mesh::GpuVertex>() as u64
}

/// Una pieza skinned visible recolectada en `render_into`, antes de agrupar.
/// La clave de agrupación (activo + pieza + geometría) identifica la MISMA
/// malla subida por personajes distintos: sus VBO/IBO tienen bytes idénticos
/// (misma fuente `model_assets[asset].parts[part]`), así que el draw puede
/// reutilizar los buffers del representante y variar solo la instancia
/// (matriz, material, paleta) por personaje.
pub(super) struct SkinnedPiece {
    pub(super) gpu_idx: usize,
    pub(super) inst: crate::engine3d::mesh::SkinnedInstanceData,
    pub(super) albedo: crate::engine3d::texture::AlbedoArray,
    pub(super) transparent: bool,
    pub(super) needs_forward: bool,
    pub(super) needs_shadow: bool,
    pub(super) asset: String,
    pub(super) part: usize,
    pub(super) verts: u64,
    pub(super) indices: u32,
    pub(super) level: u8,
}

pub(super) struct BatchMeta {
    pub(super) rep: usize,
    pub(super) offset: usize,
    pub(super) len: usize,
    pub(super) count: u32,
    pub(super) albedo: crate::engine3d::texture::AlbedoArray,
    pub(super) pal_slot: usize,
    pub(super) level: u8,
}

/// Índices de entrada agrupados por clave, en orden de primera aparición y
/// conservando el orden de entrada dentro de cada grupo. Devuelve posiciones
/// dentro de `keys`; el llamador las mapea a sus piezas.
pub(super) fn group_by_key<K: Eq + Clone + std::hash::Hash>(keys: &[K]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slots: std::collections::HashMap<K, usize> = std::collections::HashMap::new();
    for (index, key) in keys.iter().enumerate() {
        match slots.get(key) {
            Some(&slot) => groups[slot].push(index),
            None => {
                slots.insert(key.clone(), groups.len());
                groups.push(vec![index]);
            }
        }
    }
    groups
}

fn probe_gizmo_key(list: &[(crate::engine3d::ecs::EntityId, GlamVec3, usize)]) -> u64 {
    let mut hash = crate::engine3d::gizmo::overlay_hash();
    crate::engine3d::gizmo::mix_u64(&mut hash, list.len() as u64);
    for (id, position, slot) in list {
        crate::engine3d::gizmo::mix_u64(&mut hash, u64::from(*id));
        crate::engine3d::gizmo::mix_vec3(&mut hash, position.to_array());
        crate::engine3d::gizmo::mix_u64(&mut hash, *slot as u64);
    }
    hash
}

fn fps_frustum_key(
    eye: GlamVec3,
    yaw: f32,
    pitch: f32,
    fov_y: f32,
    aspect: f32,
    distance: f32,
) -> u64 {
    let mut hash = crate::engine3d::gizmo::overlay_hash();
    crate::engine3d::gizmo::mix_vec3(&mut hash, eye.to_array());
    crate::engine3d::gizmo::mix_f32(&mut hash, yaw);
    crate::engine3d::gizmo::mix_f32(&mut hash, pitch);
    crate::engine3d::gizmo::mix_f32(&mut hash, fov_y);
    crate::engine3d::gizmo::mix_f32(&mut hash, aspect);
    crate::engine3d::gizmo::mix_f32(&mut hash, distance);
    hash
}

/// Draws aproximados del frame: un draw por lote de geometría visible, más
/// HUD y pase de sombras. El conteo exacto de `vkCmdDraw*` está repartido entre
/// los pases del `FrameRenderer`; para el overlay basta con reflejar la carga.
fn count_frame_draws(input: &crate::engine3d::vulkan::FrameInput<'_>) -> u32 {
    let mut calls = 0u32;
    calls += input.static_batches.len() as u32;
    calls += input.static_transparent_batches.len() as u32;
    calls += input.skinned_batches.len() as u32;
    calls += input.skinned_transparent_batches.len() as u32;
    calls += input.gizmos.len() as u32;
    calls += input.rt.len() as u32;
    calls += input.particles.len() as u32;
    if input.hud_index_count > 0 {
        calls += 1;
    }
    if input.shadows && input.sun_above_horizon {
        calls += input
            .shadow_draws
            .iter()
            .map(|draws| (draws.len() + input.shadow_skinned_batches.len()) as u32)
            .sum::<u32>();
    }
    calls
}

/// Triángulos de los lotes de mallas estáticas (terreno y modelos colocados).
fn count_triangles(batches: &[crate::engine3d::vulkan::MeshBatch<'_>]) -> u64 {
    batches
        .iter()
        .map(|batch| u64::from(batch.index_count / 3) * u64::from(batch.instance_count))
        .sum()
}

/// Triangles submitted to the shadow pass, over all cascades.
fn count_shadow_triangles(input: &crate::engine3d::vulkan::FrameInput<'_>) -> u64 {
    if !(input.shadows && input.sun_above_horizon) {
        return 0;
    }
    let skinned: u64 = input
        .shadow_skinned_batches
        .iter()
        .map(|batch| u64::from(batch.index_count / 3) * u64::from(batch.instance_count))
        .sum();
    input
        .shadow_draws
        .iter()
        .map(|draws| {
            let fixed: u64 = draws
                .iter()
                .map(|draw| u64::from(draw.index_count / 3) * u64::from(draw.count))
                .sum();
            fixed + skinned
        })
        .sum()
}

#[cfg(test)]
mod tests;
