use super::*;

pub struct VertexSpec {
    bindings: Vec<vk::VertexInputBindingDescription>,
    attributes: Vec<vk::VertexInputAttributeDescription>,
    /// Muestras del framebuffer al que se dibuja (1 = sin MSAA). Se mete aquí en vez de añadir un
    /// argumento más a `graphics()` porque Vulkan exige que `rasterizationSamples` coincida con el
    /// `sampleCount` de TODOS los adjuntos del render pass.
    samples: u32,
}

/// Copia una spec de vértices con otro número de muestras (para los pipelines MSAA del forward).
pub fn with_samples(mut spec: VertexSpec, samples: u32) -> VertexSpec {
    spec.samples = samples.max(1);
    spec
}

/// `sample_count` (1/2/4/8/16) a banderas de Vulkan. Cualquier otro valor se interpreta como 1×.
pub fn sample_flags(samples: u32) -> vk::SampleCountFlags {
    match samples {
        2 => vk::SampleCountFlags::TYPE_2,
        4 => vk::SampleCountFlags::TYPE_4,
        8 => vk::SampleCountFlags::TYPE_8,
        16 => vk::SampleCountFlags::TYPE_16,
        _ => vk::SampleCountFlags::TYPE_1,
    }
}

/// Layout del vértice estático que sube a la GPU: `mesh::GpuVertex`, 24 B.
///
/// | loc | offset | formato                       | campo                        |
/// |-----|--------|-------------------------------|------------------------------|
/// | 0   | 0      | `R32G32B32_SFLOAT`            | posición                     |
/// | 1   | 12     | `R16G16_SINT`                 | normal octaédrica            |
/// | 3   | 16     | `R16G16_SINT`                 | tangente octaédrica + signo  |
/// | 2   | 20     | `R16G16_SFLOAT`               | uv en `f16`                  |
pub fn static_vertex() -> VertexSpec {
    VertexSpec {
        bindings: vec![
            vk::VertexInputBindingDescription {
                binding: 0,
                stride: 24,
                input_rate: vk::VertexInputRate::VERTEX,
            },
            vk::VertexInputBindingDescription {
                binding: 1,
                stride: 160,
                input_rate: vk::VertexInputRate::INSTANCE,
            },
        ],
        attributes: vec![
            attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            attr(1, 0, vk::Format::R16G16_SINT, 12),
            attr(2, 0, vk::Format::R16G16_SFLOAT, 20),
            attr(3, 0, vk::Format::R16G16_SINT, 16),
            attr(4, 1, vk::Format::R32G32B32A32_SFLOAT, 0),
            attr(5, 1, vk::Format::R32G32B32A32_SFLOAT, 16),
            attr(6, 1, vk::Format::R32G32B32A32_SFLOAT, 32),
            attr(7, 1, vk::Format::R32G32B32A32_SFLOAT, 48),
            attr(8, 1, vk::Format::R32G32B32A32_SFLOAT, 64),
            attr(9, 1, vk::Format::R32G32B32A32_SFLOAT, 80),
            attr(10, 1, vk::Format::R32G32B32A32_SFLOAT, 96),
            attr(11, 1, vk::Format::R32G32B32A32_SFLOAT, 112),
            attr(12, 1, vk::Format::R32G32B32A32_SFLOAT, 128),
            attr(13, 1, vk::Format::R32G32B32A32_SFLOAT, 144),
        ],
        samples: 1,
    }
}

/// `shadow.vert` solo lee posición (0) y la matriz de instancia (3–6).
/// Conserva el stride del mesh estático para reutilizar los mismos buffers.
pub fn shadow_static_vertex() -> VertexSpec {
    let mut spec = static_vertex();
    spec.attributes
        .retain(|attribute| matches!(attribute.location, 0 | 4 | 5 | 6 | 7));
    spec
}

/// `hud_inst.vert` no consume el normal (location 1) ni el tangent (location 3).
pub fn hud_instance_vertex() -> VertexSpec {
    let mut spec = static_vertex();
    spec.attributes.retain(|attribute| {
        attribute.location != 1 && attribute.location != 3 && attribute.location != 13
    });
    spec
}

/// Layout del vértice skinned que sube a la GPU: `mesh::GpuSkinnedVertex`, 40 B.
///
/// | loc | offset | formato                  | campo                        |
/// |-----|--------|--------------------------|------------------------------|
/// | 0   | 0      | `R32G32B32_SFLOAT`       | posición                     |
/// | 1   | 12     | `R16G16_SINT`            | normal octaédrica            |
/// | 2   | 20     | `R16G16_SFLOAT`          | uv en `f16`                  |
/// | 3   | 24     | `R16G16B16A16_UINT`      | joints (`u16`)               |
/// | 4   | 32     | `R16G16B16A16_SFLOAT`    | pesos en `f16`               |
/// | 5   | 16     | `R16G16_SINT`            | tangente octaédrica + signo  |
/// | 16  | 160    | `R32G32B32A32_UINT`      | base de paleta por instancia |
pub fn skinned_vertex() -> VertexSpec {
    VertexSpec {
        bindings: vec![
            vk::VertexInputBindingDescription {
                binding: 0,
                stride: 40,
                input_rate: vk::VertexInputRate::VERTEX,
            },
            vk::VertexInputBindingDescription {
                binding: 1,
                stride: 176,
                input_rate: vk::VertexInputRate::INSTANCE,
            },
        ],
        attributes: vec![
            attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            attr(1, 0, vk::Format::R16G16_SINT, 12),
            attr(2, 0, vk::Format::R16G16_SFLOAT, 20),
            // `GpuSkinnedVertex` deja uv en 20..24, joints en 24..32, pesos en 32..40 y la
            // tangente en 16..20. Se listan explícitamente porque un offset desplazado
            // aquí no falla la validación: la malla se dibuja deformada o desaparece.
            attr(3, 0, vk::Format::R16G16B16A16_UINT, 24),
            attr(4, 0, vk::Format::R16G16B16A16_SFLOAT, 32),
            attr(5, 0, vk::Format::R16G16_SINT, 16),
            attr(6, 1, vk::Format::R32G32B32A32_SFLOAT, 0),
            attr(7, 1, vk::Format::R32G32B32A32_SFLOAT, 16),
            attr(8, 1, vk::Format::R32G32B32A32_SFLOAT, 32),
            attr(9, 1, vk::Format::R32G32B32A32_SFLOAT, 48),
            attr(10, 1, vk::Format::R32G32B32A32_SFLOAT, 64),
            attr(11, 1, vk::Format::R32G32B32A32_SFLOAT, 80),
            attr(12, 1, vk::Format::R32G32B32A32_SFLOAT, 96),
            attr(13, 1, vk::Format::R32G32B32A32_SFLOAT, 112),
            attr(14, 1, vk::Format::R32G32B32A32_SFLOAT, 128),
            attr(15, 1, vk::Format::R32G32B32A32_SFLOAT, 144),
            attr(16, 1, vk::Format::R32G32B32A32_UINT, 160),
        ],
        samples: 1,
    }
}

pub fn gizmo_vertex() -> VertexSpec {
    VertexSpec {
        bindings: vec![vk::VertexInputBindingDescription {
            binding: 0,
            stride: 28,
            input_rate: vk::VertexInputRate::VERTEX,
        }],
        attributes: vec![
            attr(0, 0, vk::Format::R32G32B32_SFLOAT, 0),
            attr(1, 0, vk::Format::R32G32B32A32_SFLOAT, 12),
        ],
        samples: 1,
    }
}

pub fn empty_vertex() -> VertexSpec {
    VertexSpec {
        bindings: Vec::new(),
        attributes: Vec::new(),
        samples: 1,
    }
}

pub fn attr(
    location: u32,
    binding: u32,
    format: vk::Format,
    offset: u32,
) -> vk::VertexInputAttributeDescription {
    vk::VertexInputAttributeDescription {
        location,
        binding,
        format,
        offset,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn graphics(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    blend: bool,
    depth_bias: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_depth_test(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        blend,
        depth_bias,
        vk::PrimitiveTopology::TRIANGLE_LIST,
        true,
        keep,
    )
}

/// Igual que `graphics` pero sin prueba ni escritura de profundidad.
///
/// Lo usa el quad del cielo dentro del pase MSAA: el adjunto de profundidad existe (el resto de
/// adjuntos sí la usan), pero el fondo no debe tapar la geometría que se dibuja después.
#[allow(clippy::too_many_arguments)]
pub fn graphics_no_depth_test(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_depth_test(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        false,
        false,
        vk::PrimitiveTopology::TRIANGLE_LIST,
        false,
        keep,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn graphics_topology(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    blend: bool,
    depth_bias: bool,
    topology: vk::PrimitiveTopology,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_depth_test(
        device, cache, layout, vert, frag, vertex, colors, depth, blend, depth_bias, topology,
        true, keep,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn graphics_with_depth_test(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    blend: bool,
    depth_bias: bool,
    topology: vk::PrimitiveTopology,
    depth_test: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_gbuffer_blend(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        blend,
        GbufferBlend::All,
        !blend,
        depth_bias,
        topology,
        depth_test,
        keep,
    )
}

/// Como `graphics` pero solo mezcla alfa en el attachment 0 (la escena). Los attachments del
/// G-buffer (normal/roughness, albedo, world) se escriben tal cual: si se mezclaran con SRC_ALPHA,
/// la roughness de agua/cristal (0.0) se convertiría en la del fondo y el gate por tier la
/// descartaría en Low/Medium.
#[allow(clippy::too_many_arguments)]
pub fn graphics_blend_color_only(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    depth_bias: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_gbuffer_blend(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        true,
        GbufferBlend::WriteOnly,
        true,
        depth_bias,
        vk::PrimitiveTopology::TRIANGLE_LIST,
        true,
        keep,
    )
}

/// Transparencia exclusiva de SSR: mezcla solo la escena, prueba profundidad contra los opacos
/// y no modifica ni la profundidad ni los attachments de G-buffer. RT y sondas siguen usando
/// `graphics_blend_color_only`, que conserva sus escrituras tradicionales.
#[allow(clippy::too_many_arguments)]
pub fn graphics_ssr_transparent(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    depth_bias: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_gbuffer_blend(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        true,
        GbufferBlend::None,
        false,
        depth_bias,
        vk::PrimitiveTopology::TRIANGLE_LIST,
        true,
        keep,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GbufferBlend {
    /// Todos los attachments reciben el mismo estado de blend (opacos/probes).
    All,
    /// Solo attachment 0 mezcla; el G-buffer se escribe sin blend (RT heredado).
    WriteOnly,
    /// Solo attachment 0 mezcla; el G-buffer no se escribe (SSR).
    None,
}

fn graphics_with_gbuffer_blend(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    blend: bool,
    blend_gbuffer: GbufferBlend,
    depth_write: bool,
    depth_bias: bool,
    topology: vk::PrimitiveTopology,
    depth_test: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    graphics_with_gbuffer_blend_ex(
        device,
        cache,
        layout,
        vert,
        frag,
        vertex,
        colors,
        depth,
        blend,
        blend_gbuffer,
        depth_write,
        depth_bias,
        topology,
        depth_test,
        0,
        false,
        keep,
    )
}

/// Variante multiview (sondas): `view_mask` y `PROBE_MULTIVIEW = true` en el vertex shader.
#[allow(clippy::too_many_arguments)]
pub fn graphics_probe(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: vk::ShaderModule,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    samples: u32,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let spec = VertexSpec {
        bindings: vertex.bindings.clone(),
        attributes: vertex.attributes.clone(),
        samples: samples.max(1),
    };
    graphics_with_gbuffer_blend_ex(
        device,
        cache,
        layout,
        vert,
        Some(frag),
        &spec,
        colors,
        depth,
        false,
        GbufferBlend::All,
        true,
        false,
        vk::PrimitiveTopology::TRIANGLE_LIST,
        true,
        PROBE_VIEW_MASK,
        true,
        keep,
    )
}

pub const PROBE_VIEW_MASK: u32 = 0b11_1111;

fn depth_stencil_state(
    depth: Option<vk::Format>,
    depth_test: bool,
    depth_write: bool,
) -> vk::PipelineDepthStencilStateCreateInfo<'static> {
    vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(depth.is_some() && depth_test)
        .depth_write_enable(depth.is_some() && depth_test && depth_write)
        .depth_compare_op(vk::CompareOp::LESS)
}

fn blend_attachment(
    blend: bool,
    write_mask: vk::ColorComponentFlags,
) -> vk::PipelineColorBlendAttachmentState {
    vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(write_mask)
        .blend_enable(blend)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)
}

fn color_blend_attachments(
    blend: bool,
    gbuffer: GbufferBlend,
    attachment_count: usize,
) -> Vec<vk::PipelineColorBlendAttachmentState> {
    let scene = blend_attachment(blend, vk::ColorComponentFlags::RGBA);
    if gbuffer == GbufferBlend::All {
        return vec![scene; attachment_count];
    }
    let write_mask = if gbuffer == GbufferBlend::WriteOnly {
        vk::ColorComponentFlags::RGBA
    } else {
        vk::ColorComponentFlags::empty()
    };
    let gbuffer_state = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(write_mask)
        .blend_enable(false);
    let mut attachments = Vec::with_capacity(attachment_count);
    attachments.push(scene);
    attachments.extend(std::iter::repeat_n(
        gbuffer_state,
        attachment_count.saturating_sub(1),
    ));
    attachments
}

#[allow(clippy::too_many_arguments)]
fn graphics_with_gbuffer_blend_ex(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: Option<vk::ShaderModule>,
    vertex: &VertexSpec,
    colors: &[vk::Format],
    depth: Option<vk::Format>,
    blend: bool,
    blend_gbuffer: GbufferBlend,
    depth_write: bool,
    depth_bias: bool,
    topology: vk::PrimitiveTopology,
    depth_test: bool,
    view_mask: u32,
    probe_spec: bool,
    keep: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let probe_data = [1u32];
    let probe_entries = [vk::SpecializationMapEntry::default()
        .constant_id(0)
        .offset(0)
        .size(4)];
    let probe_spec_info = vk::SpecializationInfo::default()
        .map_entries(&probe_entries)
        .data(bytemuck::bytes_of(&probe_data));
    let name = c"main";
    let mut stages = vec![
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(name),
    ];
    if probe_spec {
        stages[0] = stages[0].specialization_info(&probe_spec_info);
    }
    if let Some(frag) = frag {
        stages.push(
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag)
                .name(name),
        );
    }
    let vertex_info = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&vertex.bindings)
        .vertex_attribute_descriptions(&vertex.attributes);
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(topology);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(if depth_bias {
            vk::CullModeFlags::BACK
        } else {
            vk::CullModeFlags::NONE
        })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0)
        .depth_bias_enable(depth_bias)
        .depth_bias_constant_factor(if depth_bias { 1.5 } else { 0.0 })
        .depth_bias_slope_factor(if depth_bias { 2.0 } else { 0.0 });
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(sample_flags(vertex.samples));
    let depth_state = depth_stencil_state(depth, depth_test, depth_write);
    let attachments = color_blend_attachments(blend, blend_gbuffer, colors.len());
    let blend_state = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let dynamics = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamics);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(colors)
        .view_mask(view_mask);
    if let Some(depth) = depth {
        rendering = rendering.depth_attachment_format(depth);
    }
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_info)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth_state)
        .color_blend_state(&blend_state)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);
    let pipeline = match unsafe { device.create_graphics_pipelines(cache, &[info], None) } {
        Ok(mut created) => created.remove(0),
        Err((created, error)) => {
            for pipeline in created {
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
            return Err(vk_error("crear un pipeline gráfico", error));
        }
    };
    keep.push(pipeline);
    Ok(pipeline)
}

pub fn create_compute(
    device: &ash::Device,
    cache: vk::PipelineCache,
    bytes: &[u8],
    layout_set: vk::DescriptorSetLayout,
    shaders: &mut Vec<vk::ShaderModule>,
    layouts: &mut Vec<vk::PipelineLayout>,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let module = shader(device, bytes, shaders)?;
    let layout = pipeline_layout(device, &[layout_set], 0)?;
    layouts.push(layout);
    let name = c"main";
    let stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::COMPUTE)
        .module(module)
        .name(name);
    let info = vk::ComputePipelineCreateInfo::default()
        .stage(stage)
        .layout(layout);
    let pipeline = match unsafe { device.create_compute_pipelines(cache, &[info], None) } {
        Ok(mut created) => created.remove(0),
        Err((created, error)) => {
            for pipeline in created {
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
            return Err(vk_error("crear el pipeline de BVH", error));
        }
    };
    pipelines.push(pipeline);
    Ok(pipeline)
}

pub fn create_rt_pipeline(
    gpu: &SharedGpu,
    set: &vk::DescriptorSetLayout,
    shaders: &mut Vec<vk::ShaderModule>,
    layouts: &mut Vec<vk::PipelineLayout>,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<(vk::Pipeline, GpuBuffer, u32, u64), VulkanError> {
    let device = gpu.device();
    let rt = gpu.rt_pipeline().ok_or_else(|| {
        VulkanError::new("El device no cargó VK_KHR_ray_tracing_pipeline.".to_string())
    })?;
    let rgen = shader(device, spv("primary.rgen"), shaders)?;
    let reflect = shader(device, spv("reflect.rgen"), shaders)?;
    let miss = shader(device, spv("primary.rmiss"), shaders)?;
    let hit = shader(device, spv("primary.rchit"), shaders)?;
    let name = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::RAYGEN_KHR)
            .module(rgen)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::RAYGEN_KHR)
            .module(reflect)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::MISS_KHR)
            .module(miss)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::CLOSEST_HIT_KHR)
            .module(hit)
            .name(name),
    ];
    let unused = vk::SHADER_UNUSED_KHR;
    let groups = [
        vk::RayTracingShaderGroupCreateInfoKHR::default()
            .ty(vk::RayTracingShaderGroupTypeKHR::GENERAL)
            .general_shader(0)
            .closest_hit_shader(unused)
            .any_hit_shader(unused)
            .intersection_shader(unused),
        vk::RayTracingShaderGroupCreateInfoKHR::default()
            .ty(vk::RayTracingShaderGroupTypeKHR::GENERAL)
            .general_shader(1)
            .closest_hit_shader(unused)
            .any_hit_shader(unused)
            .intersection_shader(unused),
        vk::RayTracingShaderGroupCreateInfoKHR::default()
            .ty(vk::RayTracingShaderGroupTypeKHR::GENERAL)
            .general_shader(2)
            .closest_hit_shader(unused)
            .any_hit_shader(unused)
            .intersection_shader(unused),
        vk::RayTracingShaderGroupCreateInfoKHR::default()
            .ty(vk::RayTracingShaderGroupTypeKHR::TRIANGLES_HIT_GROUP)
            .general_shader(unused)
            .closest_hit_shader(3)
            .any_hit_shader(unused)
            .intersection_shader(unused),
    ];
    let layout = pipeline_layout(device, &[*set], 0)?;
    layouts.push(layout);
    let info = vk::RayTracingPipelineCreateInfoKHR::default()
        .stages(&stages)
        .groups(&groups)
        .max_pipeline_ray_recursion_depth(1)
        .layout(layout);
    let pipeline = match unsafe {
        rt.create_ray_tracing_pipelines(
            vk::DeferredOperationKHR::null(),
            gpu.pipeline_cache(),
            &[info],
            None,
        )
    } {
        Ok(mut created) => created.remove(0),
        Err((created, error)) => {
            for pipeline in created {
                if pipeline != vk::Pipeline::null() {
                    unsafe { device.destroy_pipeline(pipeline, None) };
                }
            }
            return Err(vk_error("crear el pipeline de ray tracing", error));
        }
    };
    pipelines.push(pipeline);
    let props = gpu.rt_properties().ok_or_else(|| {
        VulkanError::new("Faltan las propiedades de ray tracing del device.".to_string())
    })?;
    let handle_size = props.shader_group_handle_size;
    let stride = align_up(handle_size, props.shader_group_handle_alignment.max(1))
        .max(props.shader_group_base_alignment.max(1));
    let handles = unsafe {
        rt.get_ray_tracing_shader_group_handles(pipeline, 0, 4, 4 * handle_size as usize)
    }
    .map_err(|error| vk_error("leer los handles del SBT", error))?;
    let mut table = vec![0u8; stride as usize * 4];
    for group in 0..4 {
        let src = group * handle_size as usize;
        let dst = group * stride as usize;
        table[dst..dst + handle_size as usize]
            .copy_from_slice(&handles[src..src + handle_size as usize]);
    }
    let buffer = gpu.create_buffer_with_data(
        &table,
        vk::BufferUsageFlags::SHADER_BINDING_TABLE_KHR
            | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS,
        MemoryLocation::CpuToGpu,
        "sbt",
    )?;
    let address = buffer.address;
    Ok((pipeline, buffer, stride, address))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locations(spec: &VertexSpec) -> Vec<u32> {
        spec.attributes
            .iter()
            .map(|attribute| attribute.location)
            .collect()
    }

    #[test]
    fn shadow_static_vertex_matches_shadow_vert() {
        assert_eq!(locations(&shadow_static_vertex()), vec![0, 4, 5, 6, 7]);
        assert_eq!(
            shadow_static_vertex().bindings[0].stride,
            static_vertex().bindings[0].stride
        );
    }

    #[test]
    fn hud_instance_vertex_skips_unused_normal() {
        assert_eq!(
            locations(&hud_instance_vertex()),
            vec![0, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12]
        );
    }

    /// Offsets del vértice estático contra la struct de GPU. El BLAS/BLAS del RT lee las
    /// posiciones de este mismo buffer con `vertex_stride = size_of::<GpuVertex>()`.
    #[test]
    fn static_vertex_offsets_match_the_vertex_buffer() {
        use crate::engine3d::mesh::GpuVertex;
        use std::mem::{offset_of, size_of};
        let spec = static_vertex();
        assert_eq!(spec.bindings[0].stride as usize, size_of::<GpuVertex>());
        let expected = [
            (0u32, offset_of!(GpuVertex, position)),
            (1, offset_of!(GpuVertex, normal_oct)),
            (2, offset_of!(GpuVertex, uv)),
            (3, offset_of!(GpuVertex, tangent_oct)),
        ];
        for (location, offset) in expected {
            let attribute = spec
                .attributes
                .iter()
                .find(|attribute| attribute.location == location)
                .expect("atributo por localización");
            assert_eq!(attribute.offset as usize, offset, "location {location}");
        }
    }

    /// El VBO skinned compacto deja la tangente en 16..20 y los joints/pesos al final;
    /// si el layout conserva los offsets del formato anterior (o el de CPU), el shader lee
    /// los joints de la tangente y la malla colapsa al origen sin fallar la validación.
    #[test]
    fn skinned_vertex_offsets_match_the_vertex_buffer() {
        use crate::engine3d::mesh::GpuSkinnedVertex;
        use std::mem::{offset_of, size_of};
        let spec = skinned_vertex();
        assert_eq!(
            spec.bindings[0].stride as usize,
            size_of::<GpuSkinnedVertex>()
        );
        let expected = [
            (0u32, offset_of!(GpuSkinnedVertex, position)),
            (1, offset_of!(GpuSkinnedVertex, normal_oct)),
            (2, offset_of!(GpuSkinnedVertex, uv)),
            (3, offset_of!(GpuSkinnedVertex, joints)),
            (4, offset_of!(GpuSkinnedVertex, weights)),
            (5, offset_of!(GpuSkinnedVertex, tangent_oct)),
        ];
        for (location, offset) in expected {
            let attribute = spec
                .attributes
                .iter()
                .find(|attribute| attribute.location == location)
                .expect("atributo por localización");
            assert_eq!(attribute.offset as usize, offset, "location {location}");
        }
    }

    /// El stride de instancia tiene que ser el del struct que sube `prepare_uploads`:
    /// con un desfase, la matriz del modelo y la capa se leen de la instancia anterior y
    /// la pieza sale desplazada (y su sombra, deformada) sin fallar la validación.
    #[test]
    fn instance_strides_match_the_instance_buffer_layouts() {
        use crate::engine3d::mesh::{InstanceData, SkinnedInstanceData};
        use std::mem::size_of;

        assert_eq!(
            static_vertex().bindings[1].stride as usize,
            size_of::<InstanceData>()
        );
        assert_eq!(
            skinned_vertex().bindings[1].stride as usize,
            size_of::<SkinnedInstanceData>()
        );
        assert_eq!(size_of::<InstanceData>(), 160);
        assert_eq!(size_of::<SkinnedInstanceData>(), 176);
        // La última location de instancia estática (alpha_params, 144..160) acaba
        // justo al final; la skinned añade joint_base en 160..176 como location 16,
        // la base de paleta por instancia que lee el shader skinned.
        let spec = skinned_vertex();
        let attr16 = spec
            .attributes
            .iter()
            .find(|attribute| attribute.location == 16)
            .expect("atributo joint_base por localización");
        assert_eq!(
            attr16.offset as usize,
            std::mem::offset_of!(SkinnedInstanceData, joint_base)
        );
    }

    #[test]
    fn ssr_transparent_only_blends_scene_and_tests_opaque_depth() {
        let attachments = color_blend_attachments(true, GbufferBlend::None, 5);
        assert_eq!(attachments.len(), 5);
        assert_ne!(attachments[0].blend_enable, 0);
        assert_eq!(
            attachments[0].color_write_mask,
            vk::ColorComponentFlags::RGBA
        );
        assert_eq!(
            attachments[0].src_color_blend_factor,
            vk::BlendFactor::SRC_ALPHA
        );
        assert_eq!(
            attachments[0].dst_color_blend_factor,
            vk::BlendFactor::ONE_MINUS_SRC_ALPHA
        );
        for attachment in &attachments[1..] {
            assert_eq!(attachment.blend_enable, 0);
            assert_eq!(
                attachment.color_write_mask,
                vk::ColorComponentFlags::empty()
            );
        }

        let depth = depth_stencil_state(Some(DEPTH), true, false);
        assert_ne!(depth.depth_test_enable, 0);
        assert_eq!(depth.depth_write_enable, 0);
        assert_eq!(depth.depth_compare_op, vk::CompareOp::LESS);
    }

    #[test]
    fn legacy_transparent_still_writes_gbuffer_and_depth() {
        let attachments = color_blend_attachments(true, GbufferBlend::WriteOnly, 5);
        assert_ne!(attachments[0].blend_enable, 0);
        for attachment in &attachments[1..] {
            assert_eq!(attachment.blend_enable, 0);
            assert_eq!(attachment.color_write_mask, vk::ColorComponentFlags::RGBA);
        }
        let depth = depth_stencil_state(Some(DEPTH), true, true);
        assert_ne!(depth.depth_test_enable, 0);
        assert_ne!(depth.depth_write_enable, 0);
    }

    #[test]
    fn opaque_and_probe_pipelines_keep_identical_attachment_states() {
        let attachments = color_blend_attachments(false, GbufferBlend::All, 5);
        assert_eq!(attachments.len(), 5);
        for attachment in attachments {
            assert_eq!(attachment.blend_enable, 0);
            assert_eq!(attachment.color_write_mask, vk::ColorComponentFlags::RGBA);
        }
    }
}
