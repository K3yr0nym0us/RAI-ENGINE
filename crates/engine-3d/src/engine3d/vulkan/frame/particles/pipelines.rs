use super::*;

/// Layout con push constant para un solo rango (el helper de `layouts.rs` fija
/// VERTEX|FRAGMENT y no sirve para compute).
pub(super) fn push_layout(
    device: &ash::Device,
    set: vk::DescriptorSetLayout,
    size: u32,
    stages: vk::ShaderStageFlags,
) -> Result<vk::PipelineLayout, VulkanError> {
    let range = vk::PushConstantRange::default()
        .stage_flags(stages)
        .offset(0)
        .size(size);
    unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(std::slice::from_ref(&set))
                .push_constant_ranges(std::slice::from_ref(&range)),
            None,
        )
    }
    .map_err(|error| vk_error("crear el layout del pipeline de partículas", error))
}

pub(super) fn compute_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    bytes: &[u8],
    layout: vk::PipelineLayout,
    shaders: &mut Vec<vk::ShaderModule>,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let module = shader(device, bytes, shaders)?;
    let stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::COMPUTE)
        .module(module)
        .name(c"main");
    let info = vk::ComputePipelineCreateInfo::default()
        .stage(stage)
        .layout(layout);
    let pipeline = match unsafe { device.create_compute_pipelines(cache, &[info], None) } {
        Ok(mut created) => created.remove(0),
        Err((created, error)) => {
            for partial in created {
                unsafe { device.destroy_pipeline(partial, None) };
            }
            return Err(vk_error("crear el pipeline de partículas", error));
        }
    };
    pipelines.push(pipeline);
    Ok(pipeline)
}

/// Modo de mezcla del billboard: cada material lo trae en `ParticleBatch.blend_alpha`.
#[derive(Clone, Copy)]
pub(super) enum BlendMode {
    Additive,
    Alpha,
}

/// Billboard (fuego aditivo o alpha): sin vertex input (6 vértices/instancia generados
/// en el shader), depth test sin escritura. El fuego usa `ONE/ONE` sobre premultiplicados;
/// lluvia/nieve `SRC_ALPHA/ONE_MINUS_SRC_ALPHA` (convención de `graphics()` del repo).
pub(super) fn particle_graphics_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: vk::ShaderModule,
    blend: BlendMode,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let name = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag)
            .name(name),
    ];
    let vertex_info = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    // Test activo (recorte contra la escena) y escritura OFF: la depth queda intacta
    // para SSR/TAA/soft particles.
    let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(false)
        .depth_compare_op(vk::CompareOp::LESS);
    let blend_attachment = match blend {
        BlendMode::Additive => vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)
            .alpha_blend_op(vk::BlendOp::ADD),
        BlendMode::Alpha => vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD),
    };
    let attachments = [blend_attachment];
    let blend_state = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let dynamics = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamics);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(&[COLOR])
        .depth_attachment_format(DEPTH);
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
            for partial in created {
                unsafe { device.destroy_pipeline(partial, None) };
            }
            return Err(vk_error(
                "crear el pipeline de billboards de partículas",
                error,
            ));
        }
    };
    pipelines.push(pipeline);
    Ok(pipeline)
}

/// WBOIT (F3): 2 adjuntos con blending distinto por adjunto —
/// accum (RGBA16F) aditivo ONE/ONE y reveal (R16F) multiplicativo (dst *= 1 - src.r).
/// Depth test sin escritura, mismo `render.vert` que los pases directos. Requiere la
/// feature `independentBlend` (habilitada en `context.rs`).
pub(super) fn particle_wboit_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert: vk::ShaderModule,
    frag: vk::ShaderModule,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let name = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag)
            .name(name),
    ];
    let vertex_info = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(false)
        .depth_compare_op(vk::CompareOp::LESS);
    let accum_blend = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ONE)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE)
        .alpha_blend_op(vk::BlendOp::ADD);
    let reveal_blend = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::R)
        .blend_enable(true)
        // Transparencia: result.r = dst.r * (1 - src.r) → Π(1 - alpha) en el canal R.
        .src_color_blend_factor(vk::BlendFactor::ZERO)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_COLOR)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ZERO)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD);
    let attachments = [accum_blend, reveal_blend];
    let blend_state = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let dynamics = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamics);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(&[vk::Format::R16G16B16A16_SFLOAT, vk::Format::R16_SFLOAT])
        .depth_attachment_format(DEPTH);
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
            for partial in created {
                unsafe { device.destroy_pipeline(partial, None) };
            }
            return Err(vk_error("crear el pipeline WBOIT de partículas", error));
        }
    };
    pipelines.push(pipeline);
    Ok(pipeline)
}

/// Fullscreen sin blending (resolve WBOIT): triángulo de `full.vert` + frag propio,
/// escribe una sola imagen de color sin depth.
pub(super) fn full_screen_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    layout: vk::PipelineLayout,
    vert_bytes: &[u8],
    frag: vk::ShaderModule,
    shaders: &mut Vec<vk::ShaderModule>,
    pipelines: &mut Vec<vk::Pipeline>,
) -> Result<vk::Pipeline, VulkanError> {
    let vert = shader(device, vert_bytes, shaders)?;
    let name = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(name),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag)
            .name(name),
    ];
    let vertex_info = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let no_blend = vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA);
    let attachments = [no_blend];
    let blend_state = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
    let dynamics = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamics);
    let mut rendering =
        vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&[COLOR]);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_info)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .color_blend_state(&blend_state)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);
    let pipeline = match unsafe { device.create_graphics_pipelines(cache, &[info], None) } {
        Ok(mut created) => created.remove(0),
        Err((created, error)) => {
            for partial in created {
                unsafe { device.destroy_pipeline(partial, None) };
            }
            return Err(vk_error("crear el pipeline de resolve WBOIT", error));
        }
    };
    pipelines.push(pipeline);
    Ok(pipeline)
}

/// Barreras de buffer de memoria mediante Synchronization2 (`DependencyInfo`).
pub(super) fn buffer_barriers(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    buffers: &[vk::Buffer],
    src_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_stage: vk::PipelineStageFlags,
    dst_access: vk::AccessFlags,
) {
    let barriers: Vec<vk::BufferMemoryBarrier2<'_>> = buffers
        .iter()
        .map(|buffer| {
            crate::engine3d::vulkan::gpu::buffer_memory_barrier2(
                *buffer, src_stage, dst_stage, src_access, dst_access,
            )
        })
        .collect();
    let dependency = vk::DependencyInfo::default().buffer_memory_barriers(&barriers);
    unsafe { device.cmd_pipeline_barrier2(cmd, &dependency) };
}
