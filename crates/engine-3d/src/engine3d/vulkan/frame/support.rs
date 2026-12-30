use ash::vk;

use crate::engine3d::config_3d::shadow_cascades::MAX_SHADOW_CASCADES;
use crate::engine3d::particles::light::{
    MAX_SHADOWED_POINT_LIGHTS, POINT_SHADOW_FACES, POINT_SHADOW_MAP_SIZE,
};

pub(crate) const FRAMES: usize = 2;
/// A cached BLAS is kept alive for this many RT frames after its last TLAS use before
/// being evicted. 120 frames (~2 s at 60 Hz) avoids thrashing when off-screen meshes are
/// culled while still releasing storage of removed/reused meshes and swept scenes.
pub(crate) const BLAS_CACHE_MAX_AGE_FRAMES: u32 = 120;
/// Máximo de pasadas extra de denoise (tier Ultra = 4 pasadas en total → 3 extra).
pub(crate) const MAX_EXTRA_DENOISE_PASSES: usize = 3;
/// Push vec4 compartido por composite, denoise y TAA.
pub(crate) const REFLECTION_PUSH_BYTES: u32 = 16;
/// Push de SSR: cuatro vec4 con marcha, grosor, cámara y resolución.
pub(crate) const SSR_PUSH_BYTES: u32 = 64;
/// Push del pase final (present): cuatro vec4 de filtros de cámara.
pub(crate) const PRESENT_PUSH_BYTES: u32 = 64;
pub(crate) const COLOR: vk::Format = vk::Format::R8G8B8A8_UNORM;
pub(crate) const WORLD: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
pub(crate) const VELOCITY: vk::Format = vk::Format::R16G16_SFLOAT;
pub(crate) const DEPTH: vk::Format = vk::Format::D32_SFLOAT;

/// Atajos de layout para las imágenes de profundidad compartidas.
pub(crate) const DEPTH_ATTACHMENT: vk::ImageLayout =
    vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
pub(crate) const DEPTH_READ_ONLY: vk::ImageLayout =
    vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL;

/// Suelo del shadow map: un mapa de 1 px no es muestreable y `ShadowTier::Off` reporta 1.
pub(crate) const SHADOW_MAP_MIN: u32 = 512;
/// Capas del array de sombras: siempre se asignan todas, el tier solo decide cuántas se dibujan.
pub(crate) const SHADOW_LAYERS: u32 = MAX_SHADOW_CASCADES as u32;
/// Depth layers of the point-light shadow array: 6 faces per shadowed light.
pub(crate) const POINT_SHADOW_LAYERS: u32 = (MAX_SHADOWED_POINT_LIGHTS * POINT_SHADOW_FACES) as u32;
/// Physical layers allocated for the point-shadow image. One extra layer keeps
/// `create_image_layers` from choosing a `CUBE_ARRAY` view: the shader samples it
/// as a plain `sampler2DArray` using its own face basis.
pub(crate) const POINT_SHADOW_ARRAY_LAYERS: u32 = POINT_SHADOW_LAYERS + 1;
pub(crate) const POINT_SHADOW_SIZE: u32 = POINT_SHADOW_MAP_SIZE;
pub(crate) const MRT: [vk::Format; 5] = [COLOR, COLOR, COLOR, WORLD, VELOCITY];

/// Override de cascadas `RAI_SHADOW_CASCADES=1..4` (leído una vez, coste cero si no está).
pub(crate) fn shadow_cascade_override() -> Option<usize> {
    use std::sync::OnceLock;
    static OVERRIDE: OnceLock<Option<usize>> = OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        std::env::var("RAI_SHADOW_CASCADES")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
    })
}

/// Sonda de capas del shadow map: `RAI_SHADOW_DEBUG=1`. Sin la variable no se crea el buffer
/// ni se emite copia alguna. Leído una vez.
pub(crate) fn shadow_debug_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("RAI_SHADOW_DEBUG")
            .map(|value| value.trim() == "1" || value.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    })
}

/// Extent del G-buffer para SSAA: `viewport × escala`, recortado de forma uniforme para que
/// ninguna dimensión supere el límite de imagen del adaptador (así se conserva el aspecto).
pub(crate) fn supersampled_extent(
    extent: vk::Extent2D,
    scale: f32,
    max_dimension: u32,
) -> vk::Extent2D {
    let limit = max_dimension.max(1) as f32;
    let scale = (scale.max(1.0))
        .min(limit / extent.width.max(1) as f32)
        .min(limit / extent.height.max(1) as f32)
        .max(1.0);
    vk::Extent2D {
        width: (extent.width as f32 * scale).round().max(1.0) as u32,
        height: (extent.height as f32 * scale).round().max(1.0) as u32,
    }
}

/// A BLAS cache entry is stale once it has gone `max_age` full RT frames without being
/// referenced. Wrapping subtraction keeps the clock valid across u32 wrap-around.
pub(crate) fn blas_cache_entry_stale(last_seen: u32, current: u32, max_age: u32) -> bool {
    current.wrapping_sub(last_seen) > max_age
}

pub(crate) const LIGHT_UBO_BYTES: usize = std::mem::size_of::<super::types::PointLightsUniform>();

pub(crate) fn spv(name: &str) -> &'static [u8] {
    match name {
        "primary.rgen" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rgen.spv")),
        "reflect.rgen" => include_bytes!(concat!(env!("OUT_DIR"), "/reflect.rgen.spv")),
        "primary.rmiss" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rmiss.spv")),
        "primary.rchit" => include_bytes!(concat!(env!("OUT_DIR"), "/primary.rchit.spv")),
        "bvh" => include_bytes!(concat!(env!("OUT_DIR"), "/bvh.comp.spv")),
        "forward.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/forward.vert.spv")),
        "forward.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/forward.frag.spv")),
        "shadow.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/shadow.vert.spv")),
        "skinned.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/skinned.vert.spv")),
        "shadow_skinned.vert" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/shadow_skinned.vert.spv"))
        }
        "gizmo.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/gizmo.vert.spv")),
        "gizmo.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/gizmo.frag.spv")),
        "hud.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/hud_inst.vert.spv")),
        "hud.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/hud_inst.frag.spv")),
        "full.vert" => include_bytes!(concat!(env!("OUT_DIR"), "/fullscreen.vert.spv")),
        "taa.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/taa.frag.spv")),
        "ssr.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/ssr.frag.spv")),
        "temporal.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/temporal.frag.spv")),
        "denoise.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/denoise.frag.spv")),
        "composite.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/composite.frag.spv")),
        "present.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/present.frag.spv")),
        "depth_only.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/depth_only.frag.spv")),
        "sky.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/sky.frag.spv")),
        "sky_bg.frag" => include_bytes!(concat!(env!("OUT_DIR"), "/sky_bg.frag.spv")),
        // Partículas GPU-driven.
        "particle_spawn_sim" => include_bytes!(concat!(env!("OUT_DIR"), "/spawn_sim.comp.spv")),
        "particle_build_indirect" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/build_indirect.comp.spv"))
        }
        "particle_render.vert" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_render.vert.spv"))
        }
        "particle_render.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_render.frag.spv"))
        }
        // WBOIT (F3): acumulación + resolve.
        "particle_wboit.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_wboit.frag.spv"))
        }
        "particle_wboit_resolve.frag" => {
            include_bytes!(concat!(env!("OUT_DIR"), "/particle_wboit_resolve.frag.spv"))
        }
        // Sombras volumétricas.
        "volume_splat" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_splat.comp.spv")),
        "volume_density" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_density.comp.spv")),
        "volume_light" => include_bytes!(concat!(env!("OUT_DIR"), "/volume_light.comp.spv")),
        _ => &[],
    }
}
