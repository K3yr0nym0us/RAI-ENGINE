use ash::vk;

use crate::engine3d::vulkan::error::{VulkanError, vk_error};
use crate::engine3d::vulkan::frame::gbuffer::GbufferMask;
use crate::engine3d::vulkan::gpu::{FrameTarget, write_combined};

use super::super::support::*;
use super::super::types::*;
use super::FrameRenderer;

macro_rules! phase {
    ($guard:ident, $name:literal) => {
        #[cfg(feature = "profiling")]
        {
            drop($guard.take());
            $guard = puffin::profile_scope_custom!($name);
        }
    };
}

pub(super) fn record_frame(
    renderer: &mut FrameRenderer,
    frame: &FrameTarget,
    input: &FrameInput<'_>,
) -> Result<(), VulkanError> {
    #[cfg(feature = "profiling")]
    puffin::profile_scope!("engine3d/vulkan_record");
    #[cfg(feature = "profiling")]
    let mut phase: Option<puffin::ProfilerScope> = None;
    phase!(phase, "record/resize_targets");
    // SSAA: el G-buffer se rasteriza a `viewport × escala`. El tier puede cambiar en caliente
    // igual que MSAA, así que se recalcula el extent antes de decidir si hay que recrear los
    // targets; el pase `present` reduce de vuelta al extent nativo de `frame`.
    if (renderer.ssaa_scale - input.ssaa_scale).abs() > 1e-4 {
        renderer.ssaa_scale = input.ssaa_scale.max(1.0);
    }
    let render_extent = supersampled_extent(
        frame.extent,
        renderer.ssaa_scale,
        renderer.gpu.max_image_dimension(),
    );
    if renderer.targets.extent != render_extent {
        renderer
            .targets
            .recreate(&renderer.gpu, render_extent, renderer.gbuffer_mask)?;
        // Las imágenes nuevas nacen en su layout inicial (DEPTH → ATTACHMENT); el registro
        // anterior ya no describe la realidad y hay que reiniciarlo.
        renderer.depth_layout = DEPTH_ATTACHMENT;
        renderer.shadow_layout = DEPTH_ATTACHMENT;
        renderer.point_shadow_layout = DEPTH_READ_ONLY;
        renderer.point_shadow_cache.invalidate();
        // `recreate` también destruye el G-buffer multisampleado y el shadow map en su tamaño
        // base: hay que volver a crearlos, si no MSAA (ni el tamaño SSAA) se apaga solo tras
        // un resize porque `ensure_msaa` ve el mismo nivel de muestras y sale por su early-return.
        renderer
            .targets
            .ensure_ms(&renderer.gpu, renderer.msaa_samples, renderer.gbuffer_mask)?;
        renderer.shadow_size = crate::engine3d::engine::SHADOW_MAP_SIZE;
        renderer.rewrite_target_descriptors()?;
        renderer.last_presented = None;
    }
    // Resolución RTX: se reasigna solo el target de reflejos, sin tocar el G-buffer.
    if (renderer.rt_scale - input.rtx.resolution_scale).abs() > 1e-4 {
        renderer.rt_scale = input.rtx.resolution_scale.clamp(0.1, 1.0);
        let extent = renderer.rt_extent();
        renderer.targets.resize_rt(&renderer.gpu, extent)?;
        renderer.last_presented = None;
    } else if renderer.targets.reflection.extent != renderer.rt_extent() {
        // Tras un recreate de targets el reflection vuelve al extent base.
        let extent = renderer.rt_extent();
        renderer.targets.resize_rt(&renderer.gpu, extent)?;
        renderer.last_presented = None;
    }
    // Resolución SSR: se reasigna solo su target, sin tocar el G-buffer ni el de RT.
    if (renderer.ssr_scale - input.ssr_preset.resolution_scale).abs() > 1e-4 {
        renderer.ssr_scale = input.ssr_preset.resolution_scale.clamp(0.1, 1.0);
        let extent = renderer.ssr_extent();
        renderer.targets.resize_ssr(&renderer.gpu, extent)?;
        renderer.last_presented = None;
    } else if renderer.targets.ssr.extent != renderer.ssr_extent() {
        let extent = renderer.ssr_extent();
        renderer.targets.resize_ssr(&renderer.gpu, extent)?;
        renderer.last_presented = None;
    }
    // El tier de sombras exige otra resolución: se reasigna SOLO el shadow map.
    // `begin_frame` espera el fence de ESTE slot; con el solapamiento normal
    // (serialise_frames desactivado por defecto) el otro frame en vuelo puede seguir
    // muestreando la vista vieja. Hay que esperar a la GPU, reescribir los sets y soltar el
    // `GpuImage` antiguo después: si el Drop corre antes, el validador invalida el
    // command buffer que ya está en recording.
    phase!(phase, "record/shadow_map_size");
    let wanted_shadow = input
        .shadow_map_size
        .clamp(SHADOW_MAP_MIN, renderer.gpu.max_image_dimension());
    if wanted_shadow != renderer.shadow_size {
        renderer.gpu.wait_idle().map_err(|error| {
            vk_error("esperar a la GPU antes de reasignar el shadow map", error)
        })?;
        let mut size = wanted_shadow;
        // Un tier Ultra pide 8192² de D32 (256 MB). Si el adaptador no lo aguanta, se baja a
        // la mitad en vez de abortar el frame en cada fotograma.
        let retired_shadow = loop {
            match renderer.targets.recreate_shadow(&renderer.gpu, size) {
                Ok(old) => break old,
                Err(error) if size > SHADOW_MAP_MIN => {
                    log::warn!(
                        "[sombras] no se pudo crear el shadow map de {size} px ({error}); se intenta con la mitad."
                    );
                    size /= 2;
                }
                Err(error) => return Err(error),
            }
        };
        renderer.shadow_size = size;
        renderer.shadow_layout = DEPTH_ATTACHMENT;
        renderer.rewrite_target_descriptors()?;
        drop(retired_shadow);
        log::info!("[sombras] array de {SHADOW_LAYERS} capas reasignado a {size}x{size} px");
    }
    // Los dos arrays se reenlazan juntos: el estándar se recrea al crecer
    // (`TextureArray::ensure_capacity`/`resize_side`) y el de modelos puede aparecer o
    // desaparecer. Se compara la imagen efectiva de b1 (`None` ⇒ el estándar) y se
    // decide con `input.model_albedo`, no con el centinela del campo.
    phase!(phase, "record/texture_rebind");
    let model_albedo = input.model_albedo;
    let model_image = model_albedo
        .map(|image| image.image)
        .unwrap_or(input.albedo.image);
    let normal_image = input
        .normal_maps
        .map(|image| image.image)
        .unwrap_or(input.albedo.image);
    let mid_albedo = input.mid_model_albedo;
    let mid_albedo_image = mid_albedo.map(|image| image.image).unwrap_or(model_image);
    let mid_normal_image = input
        .mid_normal_maps
        .map(|image| image.image)
        .unwrap_or(normal_image);
    if renderer.albedo_image != input.albedo.image
        || renderer.model_albedo_image != model_image
        || renderer.normal_map_image != normal_image
        || renderer.mid_albedo_image != mid_albedo_image
        || renderer.mid_normal_image != mid_normal_image
    {
        // Antes de grabar ningún CB de este frame, para no reescribir un set ya
        // enlazado en un command buffer en vuelo.
        renderer.rebind_texture_arrays(
            input.albedo,
            model_albedo,
            input.normal_maps,
            mid_albedo,
            input.mid_normal_maps,
        )?;
        renderer.albedo_image = input.albedo.image;
        renderer.model_albedo_image = model_image;
        renderer.normal_map_image = normal_image;
        renderer.mid_albedo_image = mid_albedo_image;
        renderer.mid_normal_image = mid_normal_image;
    }
    if let Some(atlas) = input.hud_atlas
        && renderer.hud_image != atlas.image
    {
        // Same as the texture album: the new atlas is bound in all slots. No pending frame
        // from the other slot may still be using the previous set.
        renderer
            .gpu
            .wait_idle()
            .map_err(|error| vk_error("esperar a la GPU antes de reenlazar el atlas HUD", error))?;
        for index in 0..FRAMES {
            write_combined(
                renderer.gpu.device(),
                renderer.sets.hud[index],
                0,
                atlas.view,
                renderer.samplers[0],
                vk::ImageLayout::GENERAL,
            )?;
        }
        renderer.hud_image = atlas.image;
    }
    phase!(phase, "record/uploads");
    let slot = frame.slot.min(FRAMES - 1);
    renderer.scene_ubo[slot].write(0, input.scene)?;
    renderer.light_ubo[slot].write(0, bytemuck::bytes_of(input.point_lights))?;
    {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/prepare_uploads");
        renderer.prepare_uploads(slot, input)?;
    }
    phase!(phase, "record/pipelines_msaa");
    let pipes = renderer.pipe_handles();
    let device = renderer.gpu.device().clone();
    let cmd = frame.command;
    // Máscara del G-buffer (TAA/SSR/RT) y MSAA: se ajustan adjuntos y la caché de pipelines
    // antes de cualquier pase. `pipes` se queda con los de 1× indexados; `forward_pass` y
    // `capture_probe` overlayan la caché `(máscara, samples)`.
    let gbuffer_mask = GbufferMask::from_settings(input.taa_enabled, input.ssr, input.raytracing);
    renderer.ensure_gbuffer_mask(gbuffer_mask, &device)?;
    renderer.ensure_msaa(input.msaa_samples, &device)?;
    // Sombras volumétricas: la calidad la fija el tier de sombras. Hay que reasignar
    // (y reenlazar) ANTES del sim de partículas: si `ensure` destruye las vistas 3D
    // después de `cmd_bind_descriptor_sets`, el CB queda inválido el resto del frame.
    phase!(phase, "record/volumetric_and_particles");
    let volume_wanted = input.volumetric_resolution > 0 && input.shadows && input.sun_above_horizon;
    // Snapshots disable the volumetric pass; leaving the shared volume at its
    // current resolution avoids a device wait on the first snapshot.
    if input.volumetric_resolution > 0
        && let Some(retired_volume) = renderer.volumetric.ensure(
            &renderer.gpu,
            input.volumetric_resolution.max(8),
            input.volumetric_steps,
            input.volumetric_blend,
        )?
    {
        renderer
            .particle_pool
            .rewrite_volumetric_views(&renderer.volumetric)?;
        let sampler = renderer.volumetric.sampler();
        let light_views = [
            renderer.volumetric.light_view(0),
            renderer.volumetric.light_view(1),
        ];
        let ubos = [
            renderer.volumetric.ubo(0).buffer,
            renderer.volumetric.ubo(1).buffer,
        ];
        renderer.rewrite_scene_volume_descriptors(sampler, light_views, ubos)?;
        drop(retired_volume);
    }
    // Partículas: compute de simulación ANTES de cualquier pase gráfico (fill del
    // contador de salida + sim + build_indirect + barreras Compute -> Graphics).
    if !input.particles.is_empty() {
        renderer
            .particle_pool
            .sim(slot, input.particles, &device, cmd)?;
    }
    let volume = &mut renderer.volumetric;
    let casters: Vec<(u32, vk::DescriptorSet, u32)> = if volume_wanted {
        renderer
            .particle_pool
            .volumetric_casters(input.particles, slot)
    } else {
        Vec::new()
    };
    // Sin emisores de humo/niebla el compute 32³ no aporta sombra y se omite.
    let volume_active = volume_wanted && !casters.is_empty();
    volume.update(
        slot,
        input,
        &device,
        cmd,
        &casters,
        renderer.particle_pool.volumetric_splat_pipeline(),
        renderer.particle_pool.volumetric_splat_layout(),
        volume_active,
    )?;
    phase!(phase, "record/background");
    renderer.trace_background(slot, input, &pipes, &device, cmd)?;
    phase!(phase, "record/shadows_and_probes");
    if input.shadows && input.sun_above_horizon {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/shadow_pass");
        renderer.shadow_pass(slot, input, &pipes, &device, cmd)?;
    } else {
        // Sin pase de sombras el mapa nunca pasó a READ_ONLY; el descriptor lo espera
        // en ese layout aunque el shader no lo muestree. Las 4 capas a la vez: el array
        // entero es lo que apunta el descriptor del `sampler2DArrayShadow`.
        renderer.shadow_read_only(&device, cmd);
    }
    // Point-light shadows are independent of the sun tier: skipped entirely when
    // no active light requests shadows.
    renderer.point_shadow_pass(slot, input, &device, cmd)?;
    for capture in input.probe_captures {
        renderer.capture_probe(slot, input, *capture, &pipes, &device, cmd)?;
    }
    phase!(phase, "record/forward");
    {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("engine3d/forward_pass");
        renderer.forward_pass(slot, input, &pipes, &device, cmd)?;
    }
    // Partículas: billboards aditivos sobre el HDR del forward (con su depth ya en
    // READ_ONLY) y antes de reflejos/SSR/composite, así el humo/llama entra en el
    // color que consumen los reflejos. Orden documentado respecto a translúcidos:
    // `forward_blend` dibuja los objetos translúcidos del forward ANTES (mismo
    // render pass, depth-write off) y las partículas se mezclan ENCIMA; F3 (WBOIT)
    // añadirá su propio pase entre ambos para humo/niebla/agua sin ordenar en CPU.
    phase!(phase, "record/reflections");
    if !input.particles.is_empty() {
        renderer.particles_draw(slot, input, &device, cmd)?;
    }
    if input.reflections && input.raytracing {
        renderer.reflection_pass(slot, input, &pipes, &device, cmd)?;
    }
    phase!(phase, "record/resolve_present");
    renderer.resolve_present(slot, frame, input, &pipes, &device, cmd)?;
    renderer.history_slot ^= 1;
    renderer.taa_frame = renderer.taa_frame.wrapping_add(1);
    #[cfg(feature = "profiling")]
    drop(phase);
    Ok(())
}
