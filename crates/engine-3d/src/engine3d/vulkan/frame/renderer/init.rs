use std::collections::HashMap;

use ash::vk;

use crate::engine3d::engine::types::SCENE_UBO_BYTES;
use crate::engine3d::vulkan::gpu::{
    GpuImage, SharedGpu, compare_sampler, material_sampler, nearest_sampler, pipeline_layout,
    sampler, shader, write_combined, write_storage, write_uniform,
};

use crate::engine3d::vulkan::accel::TlasSlot;
use crate::engine3d::vulkan::error::VulkanError;

use super::super::commands::*;
use super::super::gbuffer::{GbufferMask, GbufferPipeSet};
use super::super::layouts::*;
use super::super::particles::ParticlePool;
use super::super::pipelines::*;
use super::super::support::*;
use super::super::targets::*;
use super::super::volumetric::VolumetricState;
use super::FrameRenderer;

pub(super) fn build_new(
    gpu: &SharedGpu,
    albedo: &GpuImage,
    extent: vk::Extent2D,
) -> Result<FrameRenderer, VulkanError> {
    let gbuffer_mask = GbufferMask::color_only();
    let targets = Targets::new(gpu, extent, gbuffer_mask)?;
    clear_probe_cube(gpu, targets.probe.image)?;
    let device = gpu.device();
    let (pool, set_layouts, sets) = create_sets(device)?;
    let mut shaders = Vec::new();
    let mut layouts = Vec::new();
    let mut pipelines = Vec::new();
    // Sampler de materiales (albedo/modelo/mapas/set 4 y probes enlazados
    // con él): anisotropía hasta el límite del adaptador, capada a 16.
    let linear = material_sampler(
        device,
        vk::SamplerAddressMode::REPEAT,
        gpu.max_sampler_anisotropy(),
    )?;
    let shadow_sampler = compare_sampler(device)?;
    let clamp = sampler(device, vk::SamplerAddressMode::CLAMP_TO_EDGE)?;
    // Índice 3, exclusivo de la depth de SSR: no mezcla siluetas ni desplaza 0..=2.
    let nearest = nearest_sampler(device)?;
    let samplers = vec![linear, shadow_sampler, clamp, nearest];
    // Las vistas de álbum y probes se escriben en TODOS los slots: cambian en momentos
    // arbitrarios (carga de modelos, recreate) y un slot con la vista vieja apuntando a una
    // imagen ya destruida es ilegal.
    for slot in 0..FRAMES {
        write_combined(
            device,
            sets.albedo[slot],
            0,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        // El array 4K aún no existe: el set arranca enlazado al álbum estándar
        // para no dejar descriptores nulos si nunca se crea.
        write_combined(
            device,
            sets.model_albedo[slot],
            0,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        write_combined(
            device,
            sets.mid_albedo[slot],
            0,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        // Set 4 (material maps): b0 = array estándar y b1 = array de modelos. Sin
        // array de modelos los dos apuntan al estándar: ningún mapa llega marcado
        // como hi-res hasta que exista, así que la imagen no cambia.
        write_combined(
            device,
            sets.maps[slot],
            0,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        write_combined(
            device,
            sets.maps[slot],
            1,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        // b2: array de normales (BC5). Aún no existe; se enlaza el estándar
        // hasta que `ensure_normal_texture_array` lo cree y se rebinde.
        write_combined(
            device,
            sets.maps[slot],
            2,
            albedo.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
        // Set 4 intermedio: arranca igual que el principal (todo el estándar).
        for binding in 0..3 {
            write_combined(
                device,
                sets.mid_maps[slot],
                binding,
                albedo.view,
                linear,
                vk::ImageLayout::GENERAL,
            )?;
        }
        write_combined(
            device,
            sets.probe[slot],
            0,
            targets.probe.view,
            linear,
            vk::ImageLayout::GENERAL,
        )?;
    }
    let scene_ubo = [
        host_buffer(gpu, SCENE_UBO_BYTES as u64, "scene-ubo-0")?,
        host_buffer(gpu, SCENE_UBO_BYTES as u64, "scene-ubo-1")?,
    ];
    let light_ubo = [
        host_buffer(gpu, LIGHT_UBO_BYTES as u64, "lights-ubo-0")?,
        host_buffer(gpu, LIGHT_UBO_BYTES as u64, "lights-ubo-1")?,
    ];
    let probe_faces_ubo = [
        host_buffer(gpu, 6 * 64, "probe-faces-0")?,
        host_buffer(gpu, 6 * 64, "probe-faces-1")?,
    ];
    let gizmo_ubo = [
        host_buffer(gpu, 256, "gizmo-ubo-0")?,
        host_buffer(gpu, 256, "gizmo-ubo-1")?,
    ];
    let rt_ubo = [
        host_buffer(gpu, 256, "rt-ubo-0")?,
        host_buffer(gpu, 256, "rt-ubo-1")?,
    ];
    let rt_ubo_bg = [
        host_buffer(gpu, 256, "rt-ubo-bg-0")?,
        host_buffer(gpu, 256, "rt-ubo-bg-1")?,
    ];
    let bvh_ubo = [
        host_buffer(gpu, 256, "bvh-ubo-0")?,
        host_buffer(gpu, 256, "bvh-ubo-1")?,
    ];
    let bvh_ubo_bg = [
        host_buffer(gpu, 256, "bvh-ubo-bg-0")?,
        host_buffer(gpu, 256, "bvh-ubo-bg-1")?,
    ];
    let instances = [
        host_buffer(gpu, 4096, "inst-0")?,
        host_buffer(gpu, 4096, "inst-1")?,
    ];
    let joints = [
        host_buffer(gpu, 4096, "joints-0")?,
        host_buffer(gpu, 4096, "joints-1")?,
    ];
    let materials = [
        host_buffer(gpu, 64 * 1024, "rt-materials-0")?,
        host_buffer(gpu, 64 * 1024, "rt-materials-1")?,
    ];
    let geos = [
        host_buffer(gpu, 64 * 1024, "rt-geos-0")?,
        host_buffer(gpu, 64 * 1024, "rt-geos-1")?,
    ];
    let nodes = [
        host_buffer(gpu, 1024 * 1024, "bvh-nodes-0")?,
        host_buffer(gpu, 1024 * 1024, "bvh-nodes-1")?,
    ];
    let tris = [
        host_buffer(gpu, 1024 * 1024, "bvh-tris-0")?,
        host_buffer(gpu, 1024 * 1024, "bvh-tris-1")?,
    ];
    for slot in 0..FRAMES {
        write_uniform(device, sets.scene[slot], 0, &scene_ubo[slot])?;
        write_uniform(device, sets.scene[slot], 4, &probe_faces_ubo[slot])?;
        write_uniform(device, sets.scene[slot], 5, &light_ubo[slot])?;
        write_combined(
            device,
            sets.scene[slot],
            6,
            targets.point_shadow.view,
            shadow_sampler,
            vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
        )?;
        // SSR binding 3: prefijo de cámara del mismo UBO que ya consume el forward.
        write_uniform(device, sets.ssr[slot], 3, &scene_ubo[slot])?;
        write_combined(
            device,
            sets.scene[slot],
            1,
            targets.shadow.view,
            shadow_sampler,
            vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
        )?;
        write_uniform(device, sets.gizmo[slot], 0, &gizmo_ubo[slot])?;
        write_uniform(device, sets.sky_bg[slot], 0, &rt_ubo_bg[slot])?;
        write_storage(device, sets.joints[slot], 0, &joints[slot])?;
        // Fondo para el quad del cielo del pase MSAA.
        write_combined(
            device,
            sets.sky[slot],
            0,
            targets.background.view,
            clamp,
            vk::ImageLayout::GENERAL,
        )?;
    }
    let forward_layout = pipeline_layout(
        device,
        &[
            set_layouts.scene,
            set_layouts.albedo,
            set_layouts.empty,
            set_layouts.probe,
            set_layouts.maps,
        ],
        8,
    )?;
    let skinned_layout = pipeline_layout(
        device,
        &[
            set_layouts.scene,
            set_layouts.albedo,
            set_layouts.joints,
            set_layouts.probe,
            set_layouts.maps,
        ],
        8,
    )?;
    let shadow_layout = shadow_pipeline_layout(device, &[set_layouts.scene])?;
    let shadow_skinned_layout = shadow_pipeline_layout(
        device,
        &[set_layouts.scene, set_layouts.empty, set_layouts.joints],
    )?;
    let gizmo_layout = pipeline_layout(device, &[set_layouts.gizmo], 0)?;
    let hud_layout = pipeline_layout(device, &[set_layouts.hud], 0)?;
    // composite/denoise/TAA comparten el contrato vec4 (16 B). `full` también lo usa present,
    // cuyo shader no consume push constants; un rango sin usar es inocuo.
    let full_layout = pipeline_layout(device, &[set_layouts.full], REFLECTION_PUSH_BYTES)?;
    let taa_layout = pipeline_layout(device, &[set_layouts.taa], REFLECTION_PUSH_BYTES)?;
    let denoise_layout = pipeline_layout(device, &[set_layouts.denoise], REFLECTION_PUSH_BYTES)?;
    let sky_bg_layout = pipeline_layout(device, &[set_layouts.sky_bg], 0)?;
    layouts.extend([
        forward_layout,
        skinned_layout,
        shadow_layout,
        shadow_skinned_layout,
        gizmo_layout,
        hud_layout,
        full_layout,
        taa_layout,
        denoise_layout,
        sky_bg_layout,
    ]);
    // SSR tiene set y push propios. El objeto se registra al FINAL del vec, después de RT/BVH,
    // para conservar incluso los índices que esos sistemas añaden al registro.
    let ssr_layout = pipeline_layout(device, &[set_layouts.ssr], SSR_PUSH_BYTES)?;
    let vert = shader(device, spv("forward.vert"), &mut shaders)?;
    let frag = shader(device, spv("forward.frag"), &mut shaders)?;
    let skinned_vert = shader(device, spv("skinned.vert"), &mut shaders)?;
    let shadow_vert = shader(device, spv("shadow.vert"), &mut shaders)?;
    let shadow_skinned_vert = shader(device, spv("shadow_skinned.vert"), &mut shaders)?;
    let forward = graphics(
        device,
        gpu.pipeline_cache(),
        forward_layout,
        vert,
        Some(frag),
        &static_vertex(),
        &MRT,
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let forward_blend = graphics_blend_color_only(
        device,
        gpu.pipeline_cache(),
        forward_layout,
        vert,
        Some(frag),
        &static_vertex(),
        &MRT,
        Some(DEPTH),
        false,
        &mut pipelines,
    )?;
    let skinned = graphics(
        device,
        gpu.pipeline_cache(),
        skinned_layout,
        skinned_vert,
        Some(frag),
        &skinned_vertex(),
        &MRT,
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let skinned_blend = graphics_blend_color_only(
        device,
        gpu.pipeline_cache(),
        skinned_layout,
        skinned_vert,
        Some(frag),
        &skinned_vertex(),
        &MRT,
        Some(DEPTH),
        false,
        &mut pipelines,
    )?;
    let shadow = graphics(
        device,
        gpu.pipeline_cache(),
        shadow_layout,
        shadow_vert,
        None,
        &shadow_static_vertex(),
        &[],
        Some(DEPTH),
        false,
        true,
        &mut pipelines,
    )?;
    let shadow_skinned = graphics(
        device,
        gpu.pipeline_cache(),
        shadow_skinned_layout,
        shadow_skinned_vert,
        None,
        &skinned_vertex(),
        &[],
        Some(DEPTH),
        false,
        true,
        &mut pipelines,
    )?;
    let gizmo_vert = shader(device, spv("gizmo.vert"), &mut shaders)?;
    let gizmo_frag = shader(device, spv("gizmo.frag"), &mut shaders)?;
    let gizmo = graphics(
        device,
        gpu.pipeline_cache(),
        gizmo_layout,
        gizmo_vert,
        Some(gizmo_frag),
        &gizmo_vertex(),
        &[gpu.swapchain_format()],
        None,
        true,
        false,
        &mut pipelines,
    )?;
    let hud_vert = shader(device, spv("hud.vert"), &mut shaders)?;
    let hud_frag = shader(device, spv("hud.frag"), &mut shaders)?;
    let hud = graphics(
        device,
        gpu.pipeline_cache(),
        hud_layout,
        hud_vert,
        Some(hud_frag),
        &hud_instance_vertex(),
        &[gpu.swapchain_format()],
        None,
        true,
        false,
        &mut pipelines,
    )?;
    let full_vert = shader(device, spv("full.vert"), &mut shaders)?;
    let taa_frag = shader(device, spv("taa.frag"), &mut shaders)?;
    let ssr_frag = shader(device, spv("ssr.frag"), &mut shaders)?;
    let temporal_frag = shader(device, spv("temporal.frag"), &mut shaders)?;
    let denoise_frag = shader(device, spv("denoise.frag"), &mut shaders)?;
    let composite_frag = shader(device, spv("composite.frag"), &mut shaders)?;
    let present_frag = shader(device, spv("present.frag"), &mut shaders)?;
    let sky_frag = shader(device, spv("sky.frag"), &mut shaders)?;
    let taa = graphics(
        device,
        gpu.pipeline_cache(),
        taa_layout,
        full_vert,
        Some(taa_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    let ssr = graphics(
        device,
        gpu.pipeline_cache(),
        ssr_layout,
        full_vert,
        Some(ssr_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    let temporal = graphics(
        device,
        gpu.pipeline_cache(),
        full_layout,
        full_vert,
        Some(temporal_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    let denoise = graphics(
        device,
        gpu.pipeline_cache(),
        denoise_layout,
        full_vert,
        Some(denoise_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    let composite = graphics(
        device,
        gpu.pipeline_cache(),
        full_layout,
        full_vert,
        Some(composite_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    // Layout propio del present: el rango de 64 B de los filtros no toca
    // el contrato vec4 (16 B) de composite/temporal en `full_layout`.
    let present_layout = pipeline_layout(device, &[set_layouts.full], PRESENT_PUSH_BYTES)?;
    let present = graphics(
        device,
        gpu.pipeline_cache(),
        present_layout,
        full_vert,
        Some(present_frag),
        &empty_vertex(),
        &[gpu.swapchain_format()],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    // Mismo shader que el gizmo, pero `LINE_LIST` para rejillas, bounds,
    // esqueletos y sockets.
    let gizmo_lines = graphics_topology(
        device,
        gpu.pipeline_cache(),
        gizmo_layout,
        gizmo_vert,
        Some(gizmo_frag),
        &gizmo_vertex(),
        &[gpu.swapchain_format()],
        None,
        true,
        false,
        vk::PrimitiveTopology::LINE_LIST,
        &mut pipelines,
    )?;
    let (rt_pipeline, sbt, sbt_stride, sbt_address) = if gpu.hw_rt() {
        let built = create_rt_pipeline(
            gpu,
            &set_layouts.rt,
            &mut shaders,
            &mut layouts,
            &mut pipelines,
        )?;
        (built.0, Some(built.1), built.2, built.3)
    } else {
        (vk::Pipeline::null(), None, 0, 0)
    };
    let rt_layout = if gpu.hw_rt() {
        *layouts.last().unwrap_or(&vk::PipelineLayout::null())
    } else {
        vk::PipelineLayout::null()
    };
    let bvh_pipe = create_compute(
        device,
        gpu.pipeline_cache(),
        spv("bvh"),
        set_layouts.bvh,
        &mut shaders,
        &mut layouts,
        &mut pipelines,
    )?;
    let bvh_layout = *layouts.last().unwrap_or(&vk::PipelineLayout::null());
    // Registro final de SSR: RT (si existe) y BVH tienen posiciones fijas.
    layouts.push(ssr_layout);
    layouts.push(present_layout);
    // Pipelines de solo-profundidad (sin adjuntos de color) para el segundo pase que rellena
    // la depth 1× cuando el G-buffer está multisampleado. Usan `depth_only.frag`, que solo
    // repite el `discard` del alfa cortado: así la profundidad coincide con la imagen resuelta.
    let depth_frag = shader(device, spv("depth_only.frag"), &mut shaders)?;
    let depth_only = graphics(
        device,
        gpu.pipeline_cache(),
        forward_layout,
        vert,
        Some(depth_frag),
        &static_vertex(),
        &[],
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let depth_only_skinned = graphics(
        device,
        gpu.pipeline_cache(),
        skinned_layout,
        skinned_vert,
        Some(depth_frag),
        &skinned_vertex(),
        &[],
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let depth_pipelines = [depth_only, depth_only_skinned];
    // Después del registro indexado (`pipe_handles` 0..=14) y de depth_only: el MSAA
    // hace pop de los últimos, y meter esto entre taa y present desplazaba los índices.
    let sky_bg_frag = shader(device, spv("sky_bg.frag"), &mut shaders)?;
    let sky_bg_pipeline = graphics(
        device,
        gpu.pipeline_cache(),
        sky_bg_layout,
        full_vert,
        Some(sky_bg_frag),
        &empty_vertex(),
        &[COLOR],
        None,
        false,
        false,
        &mut pipelines,
    )?;
    // Después de TODO el registro indexado (pipe_handles 0..=14): estos dos pipelines
    // no deben desplazar los índices fijos de shadow/present/gizmo_lines.
    let (probe_mv_forward, probe_mv_skinned) = if gpu.multiview() {
        let probe_formats = GbufferMask::color_only().formats();
        let forward_probe = graphics_probe(
            device,
            gpu.pipeline_cache(),
            forward_layout,
            vert,
            frag,
            &static_vertex(),
            &probe_formats,
            Some(DEPTH),
            1,
            &mut pipelines,
        )?;
        let skinned_probe = graphics_probe(
            device,
            gpu.pipeline_cache(),
            skinned_layout,
            skinned_vert,
            frag,
            &skinned_vertex(),
            &probe_formats,
            Some(DEPTH),
            1,
            &mut pipelines,
        )?;
        (Some(forward_probe), Some(skinned_probe))
    } else {
        log::warn!("[vulkan] multiview ausente: captura de sondas con seis pases");
        (None, None)
    };
    // Pool GPU de partículas: pipelines y descriptores dedicados, sin tocar el registro
    // indexado de `pipelines` del renderer (el MSAA hace pop de los últimos).
    // Point-light shadow pipelines: same depth-only shaders and layouts as the
    // sun pass, without back-face culling (cube faces use our own basis).
    let point_shadow = graphics(
        device,
        gpu.pipeline_cache(),
        shadow_layout,
        shadow_vert,
        None,
        &shadow_static_vertex(),
        &[],
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let point_shadow_skinned = graphics(
        device,
        gpu.pipeline_cache(),
        shadow_skinned_layout,
        shadow_skinned_vert,
        None,
        &skinned_vertex(),
        &[],
        Some(DEPTH),
        false,
        false,
        &mut pipelines,
    )?;
    let volume = VolumetricState::new(gpu, 32, 8, 0.0)?;
    let volume_ubos = [volume.ubo(0).buffer, volume.ubo(1).buffer];
    let atomic_views = [volume.atomic_view(0), volume.atomic_view(1)];
    let mut particle_pool = ParticlePool::new(gpu, targets.depth.view, volume_ubos, atomic_views)?;
    // Publicamos la textura 3D en el set de escena (bindings 2/3): es lo que el
    // forward consulta para proyectar la sombra del medio sobre las superficies.
    for (slot, set) in sets.scene.iter().enumerate() {
        write_combined(
            device,
            *set,
            2,
            volume.light_view(slot),
            volume.sampler(),
            vk::ImageLayout::GENERAL,
        )?;
        write_uniform(device, *set, 3, volume.ubo(slot))?;
    }
    // Enlace inicial de la depth (soft particles) y de los samplers del resolve WBOIT;
    // `rewrite_target_descriptors` lo repite cuando los targets se recrean.
    particle_pool.rewrite_targets(
        targets.scene.view,
        targets.particles_accum.view,
        targets.particles_reveal.view,
        targets.depth.view,
    )?;
    // El volumen existe desde el primer frame con resolución mínima; `record` ajusta
    // su resolución al tier activo y reenlaza los descriptores cuando cambia.
    let _kept = (
        forward,
        forward_blend,
        skinned,
        skinned_blend,
        shadow,
        shadow_skinned,
        gizmo,
        hud,
        taa,
        ssr,
        temporal,
        denoise,
        composite,
        present,
        gizmo_lines,
        depth_only,
        depth_only_skinned,
    );
    let dummy_extent = vk::Extent2D {
        width: 1,
        height: 1,
    };
    let dummy_usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
    let dummy_rgba8 = gpu.create_image(
        dummy_extent,
        COLOR,
        dummy_usage,
        vk::ImageAspectFlags::COLOR,
        "gbuffer-dummy-rgba8",
    )?;
    let dummy_rgba16f = gpu.create_image(
        dummy_extent,
        WORLD,
        dummy_usage,
        vk::ImageAspectFlags::COLOR,
        "gbuffer-dummy-rgba16f",
    )?;
    let dummy_rg16f = gpu.create_image(
        dummy_extent,
        VELOCITY,
        dummy_usage,
        vk::ImageAspectFlags::COLOR,
        "gbuffer-dummy-rg16f",
    )?;
    let mut gbuffer_pipe_cache = HashMap::new();
    gbuffer_pipe_cache.insert(
        (gbuffer_mask, 1),
        GbufferPipeSet::create(
            device,
            gpu.pipeline_cache(),
            layouts[0],
            layouts[1],
            vert,
            frag,
            skinned_vert,
            &gbuffer_mask.formats(),
            1,
            None,
        )?,
    );
    Ok(FrameRenderer {
        msaa_samples: 1,
        ssaa_scale: 1.0,
        gbuffer_pipe_cache,
        gbuffer_mask,
        dummy_rgba8,
        dummy_rgba16f,
        dummy_rg16f,
        forward_vert: vert,
        forward_frag: frag,
        skinned_vert,
        depth_pipelines,
        particle_pool,
        volumetric: volume,
        full_vert,
        sky_frag,
        layout_full: full_layout,
        ssr_layout,
        present_layout,
        gpu: gpu.clone(),
        targets,
        shaders,
        layouts,
        pipelines,
        pool,
        set_layouts,
        samplers,
        sets,
        scene_ubo,
        light_ubo,
        point_shadow_layout: DEPTH_READ_ONLY,
        point_shadow_cache: crate::engine3d::vulkan::frame::point_shadow::PointShadowCache::default(
        ),
        point_shadow_pipeline: point_shadow,
        point_shadow_skinned_pipeline: point_shadow_skinned,
        probe_faces_ubo,
        probe_mv_forward,
        probe_mv_skinned,
        gizmo_ubo,
        rt_ubo,
        rt_ubo_bg,
        bvh_ubo,
        bvh_ubo_bg,
        instances,
        joints,
        materials,
        geos,
        nodes,
        tris,
        sbt,
        albedo_image: albedo.image,
        model_albedo_image: albedo.image,
        normal_map_image: albedo.image,
        mid_albedo_image: albedo.image,
        mid_normal_image: albedo.image,
        hud_image: vk::Image::null(),
        rt_pipeline,
        bvh_pipeline: bvh_pipe,
        rt_layout,
        bvh_layout,
        sky_bg_pipeline,
        sky_bg_layout,
        sbt_stride,
        sbt_address,
        blas_cache: HashMap::new(),
        rt_cache_frame: 0,
        rt_active: false,
        tlas: [TlasSlot::new(), TlasSlot::new()],
        history_slot: 0,
        taa_frame: 0,
        taa_history_valid: false,
        last_reflection_mode: 0,
        offscreen: false,
        last_presented: None,
        rt_scale: 1.0,
        ssr_scale: 1.0,
        blas_fast_trace: false,
        static_offsets: Vec::new(),
        shadow_offsets: Vec::new(),
        static_transparent_offsets: Vec::new(),
        skinned_offsets: Vec::new(),
        shadow_skinned_offsets: Vec::new(),
        skinned_transparent_offsets: Vec::new(),
        hud_offset: 0,
        // `create_image` deja las imágenes de aspecto DEPTH en ATTACHMENT.
        shadow_layout: DEPTH_ATTACHMENT,
        depth_layout: DEPTH_ATTACHMENT,
        shadow_size: crate::engine3d::engine::SHADOW_MAP_SIZE,
        shadow_probe: None,
        shadow_probe_tick: 0,
        thumbnail: None,
    })
}
