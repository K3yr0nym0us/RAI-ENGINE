use ash::vk;
use rai_engine_vulkan::gpu::{
    alloc_set, linear_sampler, pipeline_layout, set_layout, shader, vertex_binding,
};
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, MemoryLocation, SharedGpu, VulkanError};

use crate::engine2d::engine::types::{SceneUniforms, ScreenHudSceneUniforms};
use crate::engine2d::gizmo;
use crate::engine2d::mesh::{InstanceData, Vertex};
use rai_engine_core::player_ui::ndc_draw::NdcVertex;

use super::super::targets::{COLOR_FORMAT, DEPTH_FORMAT, SceneTargets};
use super::support::{
    DepthConfig, line_vertex_attributes, make_pipeline, scene_vertex_attributes, vk_msg,
};
use super::{ATLAS_FORMAT, ATLAS_SIZE, Atlas, NDC_UNIFORM, Renderer};

impl Renderer {
    pub fn new(gpu: &SharedGpu) -> Result<Self, VulkanError> {
        let device = gpu.device();
        let scene = SceneTargets::new(gpu, gpu.extent())?;

        // Atlas 4096²: el mismo tamaño que la ruta wgpu. `transition_initial` lo deja en GENERAL,
        // que es el layout desde el que se muestrea y al que vuelve cada subida por staging.
        let atlas_image = gpu.create_image(
            vk::Extent2D {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
            },
            ATLAS_FORMAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            vk::ImageAspectFlags::COLOR,
            "2d-atlas",
        )?;
        // Espejo del atlas wgpu de glyphs/UI de pantalla: mismo tamaño y formato que la ruta wgpu.
        let hud_atlas_image = gpu.create_image(
            vk::Extent2D {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
            },
            ATLAS_FORMAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            vk::ImageAspectFlags::COLOR,
            "2d-hud-atlas",
        )?;

        let sampler_atlas = linear_sampler(
            device,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
            vk::SamplerMipmapMode::NEAREST,
            0.0,
        )?;
        let sampler_blit = linear_sampler(
            device,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
            vk::SamplerMipmapMode::NEAREST,
            0.0,
        )?;
        let sampler_hud = linear_sampler(
            device,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
            vk::SamplerMipmapMode::NEAREST,
            0.0,
        )?;

        let set_layout_scene = set_layout(
            device,
            &[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)],
        )?;
        let set_layout_atlas = set_layout(
            device,
            &[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)],
        )?;
        let set_layout_line = set_layout(
            device,
            &[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX)],
        )?;
        let set_layout_blit = set_layout(
            device,
            &[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)],
        )?;

        let layout_scene = pipeline_layout(device, &[set_layout_scene, set_layout_atlas], 0)?;
        let layout_line = pipeline_layout(device, &[set_layout_line], 0)?;
        let layout_blit = pipeline_layout(device, &[set_layout_blit], 0)?;
        // El HUD reutiliza el bloque uniforme de escena (set 0) y el muestreador del atlas (set 1).
        let layout_hud = pipeline_layout(device, &[set_layout_scene, set_layout_atlas], 0)?;

        let pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(32)
                    .pool_sizes(&[
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::UNIFORM_BUFFER,
                            descriptor_count: 16,
                        },
                        vk::DescriptorPoolSize {
                            ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                            descriptor_count: 4,
                        },
                    ]),
                None,
            )
        }
        .map_err(|error| vk_msg("crear el pool de descriptores", error))?;

        let mut scene_sets = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut line_sets = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut gizmo_sets = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut ndc_sets = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut hud_scene_sets = Vec::with_capacity(FRAMES_IN_FLIGHT);
        for _ in 0..FRAMES_IN_FLIGHT {
            scene_sets.push(alloc_set(device, pool, set_layout_scene)?);
            line_sets.push(alloc_set(device, pool, set_layout_line)?);
            gizmo_sets.push(alloc_set(device, pool, set_layout_line)?);
            ndc_sets.push(alloc_set(device, pool, set_layout_line)?);
            hud_scene_sets.push(alloc_set(device, pool, set_layout_scene)?);
        }
        let atlas_set = alloc_set(device, pool, set_layout_atlas)?;
        let hud_atlas_set = alloc_set(device, pool, set_layout_atlas)?;
        let blit_set = alloc_set(device, pool, set_layout_blit)?;

        let mut shaders = Vec::new();
        let vert_scene = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_shader.vert.spv")),
            &mut shaders,
        )?;
        let frag_scene = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_shader.frag.spv")),
            &mut shaders,
        )?;
        let vert_blit = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_scene_blit.vert.spv")),
            &mut shaders,
        )?;
        let frag_blit = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_scene_blit.frag.spv")),
            &mut shaders,
        )?;
        let vert_line = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_gizmo.vert.spv")),
            &mut shaders,
        )?;
        let frag_line = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_gizmo.frag.spv")),
            &mut shaders,
        )?;
        let vert_hud = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_shader_screen_hud.vert.spv")),
            &mut shaders,
        )?;
        let frag_hud = shader(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/2d_shader_screen_hud.frag.spv")),
            &mut shaders,
        )?;

        let scene_bindings = vec![
            vertex_binding(
                0,
                std::mem::size_of::<Vertex>() as u32,
                vk::VertexInputRate::VERTEX,
            ),
            vertex_binding(
                1,
                std::mem::size_of::<InstanceData>() as u32,
                vk::VertexInputRate::INSTANCE,
            ),
        ];
        let scene_attributes = scene_vertex_attributes();
        let line_bindings = vec![vertex_binding(
            0,
            std::mem::size_of::<NdcVertex>() as u32,
            vk::VertexInputRate::VERTEX,
        )];
        let line_attributes = line_vertex_attributes();

        let swapchain_format = gpu.swapchain_format();
        let pipe_scene_opaque = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_scene,
            vert_scene,
            frag_scene,
            &scene_bindings,
            &scene_attributes,
            &[COLOR_FORMAT],
            Some(DepthConfig {
                format: DEPTH_FORMAT,
                test: true,
                write: true,
                compare: vk::CompareOp::LESS,
            }),
            true,
            vk::CullModeFlags::BACK,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )?;
        let pipe_scene_2d = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_scene,
            vert_scene,
            frag_scene,
            &scene_bindings,
            &scene_attributes,
            &[COLOR_FORMAT],
            Some(DepthConfig {
                format: DEPTH_FORMAT,
                test: true,
                write: false,
                compare: vk::CompareOp::ALWAYS,
            }),
            true,
            vk::CullModeFlags::NONE,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )?;
        let pipe_blit = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_blit,
            vert_blit,
            frag_blit,
            &[],
            &[],
            &[swapchain_format],
            None,
            false,
            vk::CullModeFlags::NONE,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )?;
        let pipe_line = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_line,
            vert_line,
            frag_line,
            &line_bindings,
            &line_attributes,
            &[swapchain_format],
            None,
            true,
            vk::CullModeFlags::NONE,
            vk::PrimitiveTopology::LINE_LIST,
        )?;
        let pipe_gizmo = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_line,
            vert_line,
            frag_line,
            &line_bindings,
            &line_attributes,
            &[swapchain_format],
            None,
            true,
            vk::CullModeFlags::NONE,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )?;

        // Glyphs HUD de pantalla: mismo layout de vértice/instancia que la escena, pero muestrea
        // el atlas de UI y usa los uniformes NDC (`ScreenHudSceneUniforms::ndc_identity`).
        let pipe_hud = make_pipeline(
            device,
            gpu.pipeline_cache(),
            layout_hud,
            vert_hud,
            frag_hud,
            &scene_bindings,
            &scene_attributes,
            &[swapchain_format],
            None,
            true,
            vk::CullModeFlags::NONE,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )?;

        let mut scene_uniforms = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut line_uniforms = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut gizmo_uniforms = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut ndc_uniforms = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut hud_scene_uniforms = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut instance_buffers = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut line_buffers = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut ndc_line_buffers = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut ndc_tri_buffers = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let mut hud_instance_buffers = Vec::with_capacity(FRAMES_IN_FLIGHT);
        let hud_identity = ScreenHudSceneUniforms::ndc_identity();
        for _ in 0..FRAMES_IN_FLIGHT {
            scene_uniforms.push(gpu.create_buffer(
                std::mem::size_of::<SceneUniforms>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-scene-uniforms",
            )?);
            line_uniforms.push(gpu.create_buffer(
                std::mem::size_of::<[[f32; 4]; 9]>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-line-uniforms",
            )?);
            gizmo_uniforms.push(gpu.create_buffer(
                std::mem::size_of::<[[f32; 4]; 9]>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-gizmo-uniforms",
            )?);
            ndc_uniforms.push(gpu.create_buffer_with_data(
                bytemuck::bytes_of(&NDC_UNIFORM),
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-ndc-uniforms",
            )?);
            hud_scene_uniforms.push(gpu.create_buffer_with_data(
                bytemuck::bytes_of(&hud_identity),
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-hud-scene-uniforms",
            )?);
            instance_buffers.push(gpu.create_buffer(
                4,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-instances",
            )?);
            line_buffers.push(gpu.create_buffer(
                4,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-lines",
            )?);
            ndc_line_buffers.push(gpu.create_buffer(
                4,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-ndc-lines",
            )?);
            ndc_tri_buffers.push(gpu.create_buffer(
                4,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-ndc-tris",
            )?);
            hud_instance_buffers.push(gpu.create_buffer(
                4,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-hud-instances",
            )?);
        }

        // Ejes del gizmo: geometría fija, se escribe aquí una sola vez y nadie hace `.write(`
        // sobre ella, así que vive en VRAM y el vertex fetch no cruza el bus cada frame.
        let gizmo_verts = gizmo::axes_vertices(1.14);
        let gizmo_vertices = gpu.create_buffer_with_data_device_local(
            bytemuck::cast_slice(&gizmo_verts),
            vk::BufferUsageFlags::VERTEX_BUFFER,
            "2d-gizmo-vertices",
        )?;

        let mut renderer = Self {
            gpu: gpu.clone(),
            scene,
            atlas: Atlas { image: atlas_image },
            hud_atlas: Atlas {
                image: hud_atlas_image,
            },
            meshes: Vec::new(),
            mesh_signature: None,
            hud_quad: None,
            hud_quad_signature: None,
            shaders,
            sampler_atlas,
            sampler_blit,
            sampler_hud,
            set_layout_scene,
            set_layout_atlas,
            set_layout_line,
            set_layout_blit,
            layout_scene,
            layout_line,
            layout_blit,
            layout_hud,
            pool,
            scene_sets,
            line_sets,
            gizmo_sets,
            ndc_sets,
            hud_scene_sets,
            atlas_set,
            hud_atlas_set,
            blit_set,
            scene_uniforms,
            line_uniforms,
            gizmo_uniforms,
            ndc_uniforms,
            hud_scene_uniforms,
            instance_buffers,
            line_buffers,
            ndc_line_buffers,
            ndc_tri_buffers,
            hud_instance_buffers,
            gizmo_vertices,
            gizmo_vertex_count: gizmo_verts.len() as u32,
            pipe_scene_opaque,
            pipe_scene_2d,
            pipe_blit,
            pipe_line,
            pipe_gizmo,
            pipe_hud,
        };
        renderer.write_static_descriptors()?;
        Ok(renderer)
    }
}
