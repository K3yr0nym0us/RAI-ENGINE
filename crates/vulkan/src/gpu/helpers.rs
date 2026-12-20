use ash::vk;

use super::super::error::{VulkanError, vk_error};
use super::GpuBuffer;

/// Descriptor set layout binding (una sola entrada, un descriptor).
pub fn binding(
    slot: u32,
    ty: vk::DescriptorType,
    stages: vk::ShaderStageFlags,
) -> vk::DescriptorSetLayoutBinding<'static> {
    vk::DescriptorSetLayoutBinding::default()
        .binding(slot)
        .descriptor_type(ty)
        .descriptor_count(1)
        .stage_flags(stages)
}

pub fn set_layout(
    device: &ash::Device,
    bindings: &[vk::DescriptorSetLayoutBinding<'_>],
) -> Result<vk::DescriptorSetLayout, VulkanError> {
    unsafe {
        device.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
            None,
        )
    }
    .map_err(|error| vk_error("crear un descriptor set layout", error))
}

pub fn alloc_set(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
) -> Result<vk::DescriptorSet, VulkanError> {
    let layouts = [layout];
    unsafe {
        device.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts),
        )
    }
    .map_err(|error| vk_error("reservar un descriptor set", error))
    .map(|sets| sets[0])
}

pub fn pipeline_layout(
    device: &ash::Device,
    sets: &[vk::DescriptorSetLayout],
    push: u32,
) -> Result<vk::PipelineLayout, VulkanError> {
    pipeline_layout_stages(
        device,
        sets,
        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        push,
    )
}

pub fn pipeline_layout_stages(
    device: &ash::Device,
    sets: &[vk::DescriptorSetLayout],
    stages: vk::ShaderStageFlags,
    push: u32,
) -> Result<vk::PipelineLayout, VulkanError> {
    let range = vk::PushConstantRange::default()
        .stage_flags(stages)
        .offset(0)
        .size(push);
    let ranges = if push == 0 {
        &[][..]
    } else {
        std::slice::from_ref(&range)
    };
    unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(sets)
                .push_constant_ranges(ranges),
            None,
        )
    }
    .map_err(|error| vk_error("crear un pipeline layout", error))
}

#[track_caller]
pub fn shader(
    device: &ash::Device,
    bytes: &[u8],
    keep: &mut Vec<vk::ShaderModule>,
) -> Result<vk::ShaderModule, VulkanError> {
    let words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();
    let module = unsafe {
        device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
    }
    .map_err(|error| {
        // El SPIR-V va embebido: la ubicación Rust identifica el shader exacto.
        let at = std::panic::Location::caller();
        vk_error(
            &format!(
                "crear un shader module ({}:{}, {} bytes)",
                at.file(),
                at.line(),
                bytes.len()
            ),
            error,
        )
    })?;
    keep.push(module);
    Ok(module)
}

pub fn write_uniform(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    buffer: &GpuBuffer,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorBufferInfo {
        buffer: buffer.buffer,
        offset: 0,
        range: buffer.size,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
        .buffer_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_storage(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    buffer: &GpuBuffer,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorBufferInfo {
        buffer: buffer.buffer,
        offset: 0,
        range: buffer.size,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
        .buffer_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_combined(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    view: vk::ImageView,
    sampler: vk::Sampler,
    layout: vk::ImageLayout,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorImageInfo {
        sampler,
        image_view: view,
        image_layout: layout,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .image_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_storage_image(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    view: vk::ImageView,
) -> Result<(), VulkanError> {
    let info = vk::DescriptorImageInfo {
        sampler: vk::Sampler::null(),
        image_view: view,
        image_layout: vk::ImageLayout::GENERAL,
    };
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::STORAGE_IMAGE)
        .image_info(std::slice::from_ref(&info));
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn write_acceleration(
    device: &ash::Device,
    set: vk::DescriptorSet,
    binding: u32,
    accel: vk::AccelerationStructureKHR,
) -> Result<(), VulkanError> {
    let structures = [accel];
    let mut write_as = vk::WriteDescriptorSetAccelerationStructureKHR::default()
        .acceleration_structures(&structures);
    let mut write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(binding)
        .descriptor_type(vk::DescriptorType::ACCELERATION_STRUCTURE_KHR)
        .push_next(&mut write_as);
    write.descriptor_count = 1;
    unsafe { device.update_descriptor_sets(&[write], &[]) };
    Ok(())
}

pub fn linear_sampler(
    device: &ash::Device,
    address: vk::SamplerAddressMode,
    mipmap_mode: vk::SamplerMipmapMode,
    max_lod: f32,
) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(mipmap_mode)
                .address_mode_u(address)
                .address_mode_v(address)
                .address_mode_w(address)
                .max_lod(max_lod),
            None,
        )
    }
    .map_err(|error| vk_error("crear un sampler", error))
}

pub fn sampler(
    device: &ash::Device,
    address: vk::SamplerAddressMode,
) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(address)
                .address_mode_v(address)
                .address_mode_w(address)
                .max_lod(16.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear un sampler", error))
}

/// Sampler de texturas de material: lineal/mipmap lineal con anisotropía
/// capada a `min(16, límite del adaptador)`. La feature `samplerAnisotropy`
/// ya está habilitada en el device (incondicional, `gpu/context.rs`), así que
/// basta no pasarse del límite anunciado. Solo para materiales: los samplers
/// de post/volumen/egui siguen en `sampler()` sin anisotropía.
pub fn material_sampler(
    device: &ash::Device,
    address: vk::SamplerAddressMode,
    max_anisotropy_limit: f32,
) -> Result<vk::Sampler, VulkanError> {
    let max_anisotropy = max_anisotropy_limit.min(16.0);
    let anisotropy_enable = max_anisotropy > 1.0;
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(address)
                .address_mode_v(address)
                .address_mode_w(address)
                .anisotropy_enable(anisotropy_enable)
                .max_anisotropy(if anisotropy_enable {
                    max_anisotropy
                } else {
                    1.0
                })
                .max_lod(16.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler de material", error))
}

pub fn nearest_sampler(device: &ash::Device) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST)
                .min_filter(vk::Filter::NEAREST)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .max_lod(0.0),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler nearest de profundidad", error))
}

pub fn compare_sampler(device: &ash::Device) -> Result<vk::Sampler, VulkanError> {
    unsafe {
        device.create_sampler(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .compare_enable(true)
                .compare_op(vk::CompareOp::LESS_OR_EQUAL),
            None,
        )
    }
    .map_err(|error| vk_error("crear el sampler de sombras", error))
}

pub fn vertex_binding(
    binding: u32,
    stride: u32,
    rate: vk::VertexInputRate,
) -> vk::VertexInputBindingDescription {
    vk::VertexInputBindingDescription {
        binding,
        stride,
        input_rate: rate,
    }
}

pub fn vertex_attribute(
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

pub fn alpha_blend_attachment(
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

pub struct GraphicsPipelineDesc<'a> {
    pub layout: vk::PipelineLayout,
    pub vert: vk::ShaderModule,
    pub frag: Option<vk::ShaderModule>,
    pub vertex_bindings: &'a [vk::VertexInputBindingDescription],
    pub vertex_attributes: &'a [vk::VertexInputAttributeDescription],
    pub color_formats: &'a [vk::Format],
    pub depth_format: Option<vk::Format>,
    pub depth_test: bool,
    pub depth_write: bool,
    pub depth_compare: vk::CompareOp,
    pub depth_bias: bool,
    pub blend_attachments: &'a [vk::PipelineColorBlendAttachmentState],
    pub topology: vk::PrimitiveTopology,
    pub cull_mode: vk::CullModeFlags,
    pub rasterization_samples: vk::SampleCountFlags,
    pub view_mask: u32,
    pub vertex_specialization: Option<&'a vk::SpecializationInfo<'a>>,
}

pub fn create_graphics_pipeline(
    device: &ash::Device,
    cache: vk::PipelineCache,
    desc: &GraphicsPipelineDesc<'_>,
) -> Result<vk::Pipeline, VulkanError> {
    let name = c"main";
    let mut stages = vec![
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(desc.vert)
            .name(name),
    ];
    if let Some(spec) = desc.vertex_specialization {
        stages[0] = stages[0].specialization_info(spec);
    }
    if let Some(frag) = desc.frag {
        stages.push(
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag)
                .name(name),
        );
    }
    let vertex_info = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(desc.vertex_bindings)
        .vertex_attribute_descriptions(desc.vertex_attributes);
    let input_assembly =
        vk::PipelineInputAssemblyStateCreateInfo::default().topology(desc.topology);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(desc.cull_mode)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0)
        .depth_bias_enable(desc.depth_bias)
        .depth_bias_constant_factor(if desc.depth_bias { 1.5 } else { 0.0 })
        .depth_bias_slope_factor(if desc.depth_bias { 2.0 } else { 0.0 });
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(desc.rasterization_samples);
    let has_depth = desc.depth_format.is_some();
    let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(has_depth && desc.depth_test)
        .depth_write_enable(has_depth && desc.depth_write)
        .depth_compare_op(desc.depth_compare);
    let blend_state =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(desc.blend_attachments);
    let dynamics = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamics);
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(desc.color_formats)
        .view_mask(desc.view_mask);
    if let Some(depth) = desc.depth_format {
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
        .layout(desc.layout)
        .push_next(&mut rendering);
    match unsafe { device.create_graphics_pipelines(cache, &[info], None) } {
        Ok(mut created) => Ok(created.remove(0)),
        Err((created, error)) => {
            for pipeline in created {
                unsafe { device.destroy_pipeline(pipeline, None) };
            }
            Err(vk_error("crear un pipeline gráfico", error))
        }
    }
}
