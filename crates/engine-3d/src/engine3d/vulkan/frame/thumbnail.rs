//! Miniatura fuera de pantalla de un modelo: pase forward mínimo + copia a CPU.
//!
//! Reutiliza los pipelines y descriptor sets del forward normal, pero con un
//! target propio (5 adjuntos de color + profundidad), un UBO de escena propio,
//! un buffer de instancias propio y su propio command buffer con fence. Así el
//! trabajo de la miniatura nunca comparte estado en vuelo con el frame del
//! editor y la lectura de la copia se sondea sin bloquear.

use bytemuck::Zeroable;

use super::*;

/// Resultado de una miniatura ya copiada a memoria de CPU.
pub struct ThumbnailOutcome {
    pub model_id: String,
    pub request_id: u64,
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
    pub error: Option<String>,
}

/// Datos de la petición que se conservan hasta que el fence señaliza.
struct ThumbnailJob {
    model_id: String,
    request_id: u64,
}

/// Recursos de las miniaturas. Como máximo hay una en vuelo, así que todo el
/// estado (UBO, instancias, adjuntos y readback) se reutiliza sin carreras.
pub struct ThumbnailPass {
    gpu: SharedGpu,
    size: u32,
    color: Vec<GpuImage>,
    depth: GpuImage,
    scene_ubo: GpuBuffer,
    light_ubo: GpuBuffer,
    pool: vk::DescriptorPool,
    scene_set: vk::DescriptorSet,
    instances: GpuBuffer,
    readback: GpuBuffer,
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    in_flight: Option<ThumbnailJob>,
}

impl Drop for ThumbnailPass {
    fn drop(&mut self) {
        // `FrameRenderer::drop` waits for device idle and drops the thumbnail before
        // destroying the pool; `ensure_thumbnail` only replaces it with no work in flight.
        let device = self.gpu.device();
        unsafe {
            let _ = device.free_descriptor_sets(self.pool, &[self.scene_set]);
            device.destroy_fence(self.fence, None);
            device.destroy_command_pool(self.command_pool, None);
        }
    }
}

impl ThumbnailPass {
    fn new(renderer: &FrameRenderer, size: u32) -> Result<Self, VulkanError> {
        let gpu = &renderer.gpu;
        let device = gpu.device();
        let extent = vk::Extent2D {
            width: size,
            height: size,
        };
        let mut color = Vec::with_capacity(5);
        for (index, format) in [COLOR, COLOR, COLOR, WORLD, VELOCITY]
            .into_iter()
            .enumerate()
        {
            let usage = if index == 0 {
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC
            } else {
                vk::ImageUsageFlags::COLOR_ATTACHMENT
            };
            color.push(gpu.create_image(
                extent,
                format,
                usage,
                vk::ImageAspectFlags::COLOR,
                &format!("thumbnail-color-{index}"),
            )?);
        }
        let depth = gpu.create_image(
            extent,
            DEPTH,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            vk::ImageAspectFlags::DEPTH,
            "thumbnail-depth",
        )?;
        let scene_ubo = host_buffer(gpu, SCENE_UBO_BYTES as u64, "thumbnail-scene-ubo")?;
        let mut light_ubo = host_buffer(gpu, LIGHT_UBO_BYTES as u64, "thumbnail-light-ubo")?;
        light_ubo.write(0, bytemuck::bytes_of(&PointLightsUniform::zeroed()))?;
        let instances = host_buffer(gpu, 4096, "thumbnail-instances")?;
        let readback = gpu.create_buffer(
            u64::from(size) * u64::from(size) * 4,
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
            "thumbnail-readback",
        )?;
        let command_pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(gpu.queue_family_index())
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .map_err(|error| vk_error("crear el pool de comandos de miniaturas", error))?;
        let command = match unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
        } {
            Ok(buffers) => buffers[0],
            Err(error) => {
                unsafe { device.destroy_command_pool(command_pool, None) };
                return Err(vk_error("reservar el command buffer de miniaturas", error));
            }
        };
        let fence = match unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) } {
            Ok(fence) => fence,
            Err(error) => {
                unsafe { device.destroy_command_pool(command_pool, None) };
                return Err(vk_error("crear el fence de miniaturas", error));
            }
        };
        let set_layouts = [renderer.set_layouts.scene];
        let scene_set = match unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(renderer.pool)
                    .set_layouts(&set_layouts),
            )
        } {
            Ok(sets) => sets[0],
            Err(error) => {
                unsafe {
                    device.destroy_fence(fence, None);
                    device.destroy_command_pool(command_pool, None);
                }
                return Err(vk_error("reservar el set de escena de miniaturas", error));
            }
        };
        Ok(Self {
            gpu: gpu.clone(),
            size,
            color,
            depth,
            scene_ubo,
            light_ubo,
            pool: renderer.pool,
            scene_set,
            instances,
            readback,
            command_pool,
            command,
            fence,
            in_flight: None,
        })
    }
}

impl FrameRenderer {
    /// `true` mientras la copia de la miniatura anterior siga en la GPU.
    pub fn thumbnail_busy(&self) -> bool {
        self.thumbnail
            .as_ref()
            .is_some_and(|thumbnail| thumbnail.in_flight.is_some())
    }

    /// Sondea el fence sin esperar. Cuando la copia terminó, devuelve los píxeles.
    pub fn poll_model_thumbnail(&mut self) -> Option<ThumbnailOutcome> {
        let thumbnail = self.thumbnail.as_mut()?;
        thumbnail.in_flight.as_ref()?;
        let device = self.gpu.device();
        let signaled =
            unsafe { device.get_fence_status(thumbnail.fence) }.is_ok_and(|signaled| signaled);
        if !signaled {
            return None;
        }
        unsafe {
            let _ = device.reset_fences(&[thumbnail.fence]);
        }
        let job = thumbnail.in_flight.take()?;
        let side = thumbnail.size;
        let needed = (side * side * 4) as usize;
        let mut rgba = thumbnail
            .readback
            .mapped_bytes()
            .map(|bytes| bytes.get(..needed).unwrap_or_default().to_vec())
            .unwrap_or_default();
        if rgba.is_empty() {
            return Some(ThumbnailOutcome {
                model_id: job.model_id,
                request_id: job.request_id,
                size: [0, 0],
                rgba,
                error: Some("No se pudo leer la miniatura de la GPU".to_string()),
            });
        }
        // The pass renders into a UNORM target with linear light, unlike the
        // sRGB swapchain: encode it for the editor thumbnails and item icons.
        super::encode_linear_rgba8_to_srgb_keep_alpha(&mut rgba);
        Some(ThumbnailOutcome {
            model_id: job.model_id,
            request_id: job.request_id,
            size: [side, side],
            rgba,
            error: None,
        })
    }

    /// Graba y envía la miniatura. No espera: el resultado se recoge con
    /// [`Self::poll_model_thumbnail`] en un frame posterior.
    pub fn record_model_thumbnail(
        &mut self,
        model_id: String,
        request_id: u64,
        size: u32,
        scene: &[u8],
        batches: &[MeshBatch<'_>],
        maps_in_mid: bool,
    ) -> Result<(), VulkanError> {
        if self.thumbnail_busy() {
            return Err(VulkanError::new(
                "Ya hay una miniatura en vuelo".to_string(),
            ));
        }
        self.ensure_thumbnail(size)?;
        let mut thumbnail = self
            .thumbnail
            .take()
            .expect("la miniatura se acaba de asegurar");
        let result = self.record_thumbnail_commands(&mut thumbnail, scene, batches, maps_in_mid);
        if result.is_ok() {
            thumbnail.in_flight = Some(ThumbnailJob {
                model_id,
                request_id,
            });
        }
        // If recording/submission fails, the pass returns to the renderer with no work in flight.
        self.thumbnail = Some(thumbnail);
        result
    }

    fn record_thumbnail_commands(
        &mut self,
        thumbnail: &mut ThumbnailPass,
        scene: &[u8],
        batches: &[MeshBatch<'_>],
        maps_in_mid: bool,
    ) -> Result<(), VulkanError> {
        let device = self.gpu.device().clone();
        thumbnail.scene_ubo.write(0, scene)?;

        // Instancias empaquetadas con offsets alineados a 256 B.
        let mut bytes: Vec<u8> = Vec::new();
        let mut offsets: Vec<u64> = Vec::with_capacity(batches.len());
        for batch in batches {
            let offset = (bytes.len() + 255) & !255;
            bytes.resize(offset, 0);
            offsets.push(offset as u64);
            bytes.extend_from_slice(batch.instances);
        }
        if bytes.is_empty() {
            bytes.extend_from_slice(&[0, 0, 0, 0]);
        }
        if thumbnail.instances.size < bytes.len() as u64 {
            thumbnail.instances = host_buffer(
                &self.gpu,
                (bytes.len() as u64).next_power_of_two(),
                "thumbnail-instances",
            )?;
        }
        thumbnail.instances.write(0, &bytes)?;
        write_thumbnail_scene_set(self, thumbnail)?;

        unsafe {
            device
                .reset_command_buffer(thumbnail.command, vk::CommandBufferResetFlags::empty())
                .map_err(|error| vk_error("reiniciar el command buffer de miniaturas", error))?;
            device
                .begin_command_buffer(
                    thumbnail.command,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|error| vk_error("grabar el command buffer de miniaturas", error))?;
        }
        let cmd = thumbnail.command;
        let extent = vk::Extent2D {
            width: thumbnail.size,
            height: thumbnail.size,
        };
        for image in &thumbnail.color {
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                &device,
                cmd,
                image.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::empty(),
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            );
        }
        crate::engine3d::vulkan::gpu::cmd_image_barrier(
            &device,
            cmd,
            thumbnail.depth.image,
            vk::ImageAspectFlags::DEPTH,
            1,
            1,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            vk::AccessFlags::empty(),
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        );

        let colors: [vk::RenderingAttachmentInfo; 5] = std::array::from_fn(|index| {
            vk::RenderingAttachmentInfo::default()
                .image_view(thumbnail.color[index].view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(if index == 0 {
                    vk::AttachmentStoreOp::STORE
                } else {
                    vk::AttachmentStoreOp::DONT_CARE
                })
                .clear_value(clear_color([0.0, 0.0, 0.0, 0.0]))
        });
        let depth_attachment = vk::RenderingAttachmentInfo::default()
            .image_view(thumbnail.depth.view)
            .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .clear_value(vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
            });
        let rendering = vk::RenderingInfo::default()
            .render_area(vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent,
            })
            .layer_count(1)
            .color_attachments(&colors)
            .depth_attachment(&depth_attachment);
        unsafe { device.cmd_begin_rendering(cmd, &rendering) };
        set_viewport(&device, cmd, extent);

        // El forward normal lee estos campos del renderer: se intercambian solo
        // durante la grabación y se restauran antes de tocar el frame del editor.
        let saved_offsets = std::mem::replace(&mut self.static_offsets, offsets);
        let saved_scene = std::mem::replace(&mut self.sets.scene[0], thumbnail.scene_set);
        std::mem::swap(&mut self.instances[0], &mut thumbnail.instances);
        {
            let lights = PointLightsUniform::zeroed();
            let input = thumbnail_frame_input(batches, maps_in_mid, &self.dummy_rgba8, &lights);
            let pipes = self.pipe_handles();
            self.draw_forward(0, &input, &pipes, &device, cmd, 0.0);
        }
        std::mem::swap(&mut self.instances[0], &mut thumbnail.instances);
        self.sets.scene[0] = saved_scene;
        self.static_offsets = saved_offsets;

        unsafe { device.cmd_end_rendering(cmd) };
        crate::engine3d::vulkan::gpu::cmd_image_barrier(
            &device,
            cmd,
            thumbnail.color[0].image,
            vk::ImageAspectFlags::COLOR,
            1,
            1,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::AccessFlags::TRANSFER_READ,
        );
        let region = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D {
                width: thumbnail.size,
                height: thumbnail.size,
                depth: 1,
            });
        unsafe {
            device.cmd_copy_image_to_buffer(
                cmd,
                thumbnail.color[0].image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                thumbnail.readback.buffer,
                &[region],
            );
            device
                .end_command_buffer(cmd)
                .map_err(|error| vk_error("cerrar el command buffer de miniaturas", error))?;
            device
                .reset_fences(&[thumbnail.fence])
                .map_err(|error| vk_error("reiniciar el fence de miniaturas", error))?;
            self.gpu
                .submit(
                    &[vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&cmd))],
                    thumbnail.fence,
                )
                .map_err(|error| vk_error("enviar la miniatura a la GPU", error))?;
        }
        Ok(())
    }

    fn ensure_thumbnail(&mut self, size: u32) -> Result<(), VulkanError> {
        let size = size.clamp(32, 128);
        if self.thumbnail.as_ref().is_some_and(|t| t.size == size) {
            return Ok(());
        }
        if self.thumbnail_busy() {
            return Err(VulkanError::new(
                "La miniatura anterior sigue en vuelo".to_string(),
            ));
        }
        self.thumbnail = None;
        let pass = ThumbnailPass::new(self, size)?;
        self.thumbnail = Some(pass);
        Ok(())
    }
}

fn write_thumbnail_scene_set(
    renderer: &FrameRenderer,
    thumbnail: &ThumbnailPass,
) -> Result<(), VulkanError> {
    let device = renderer.gpu.device();
    write_uniform(device, thumbnail.scene_set, 0, &thumbnail.scene_ubo)?;
    write_uniform(device, thumbnail.scene_set, 4, &thumbnail.scene_ubo)?;
    write_uniform(device, thumbnail.scene_set, 5, &thumbnail.light_ubo)?;
    write_combined(
        device,
        thumbnail.scene_set,
        1,
        renderer.targets.shadow.view,
        renderer.samplers[1],
        vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
    )?;
    write_combined(
        device,
        thumbnail.scene_set,
        6,
        renderer.targets.point_shadow.view,
        renderer.samplers[1],
        vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
    )?;
    let light_view = renderer.volumetric.light_view(0);
    if light_view != vk::ImageView::null() {
        write_combined(
            device,
            thumbnail.scene_set,
            2,
            light_view,
            renderer.volumetric.sampler(),
            vk::ImageLayout::GENERAL,
        )?;
    }
    write_uniform(device, thumbnail.scene_set, 3, renderer.volumetric.ubo(0))?;
    Ok(())
}

fn thumbnail_frame_input<'a>(
    batches: &'a [MeshBatch<'a>],
    maps_in_mid: bool,
    dummy: &'a GpuImage,
    point_lights: &'a PointLightsUniform,
) -> FrameInput<'a> {
    FrameInput {
        scene: &[],
        sky: SkyUniform {
            center_radius: [0.0; 4],
            bottom: [0.0; 4],
            top: [0.0; 4],
            sun: [0.0; 4],
            sun_color: [0.0; 4],
        },
        sun_above_horizon: false,
        shadows: false,
        shadow_map_size: 0,
        shadow_cascades: 0,
        msaa_samples: 1,
        ssaa_scale: 1.0,
        taa_enabled: false,
        taa_blend: 0.0,
        camera_filters: rai_engine_core::camera_filters::CameraFilters::default(),
        underwater: None,
        reflections: false,
        ssr: false,
        raytracing: false,
        rtx: crate::engine3d::config_3d::reflection_graphics::RtxPreset::for_tier(
            crate::engine3d::config_3d::reflection_graphics::ReflectionTier::Off,
        ),
        ssr_preset: crate::engine3d::config_3d::reflection_graphics::SsrPreset::for_tier(
            crate::engine3d::config_3d::reflection_graphics::ReflectionTier::Off,
        ),
        probe_captures: &[],
        debug_ssr_view: false,
        debug_rt_view: false,
        static_batches: batches,
        shadow_static_batches: &[],
        shadow_draws: &[],
        point_shadow_static_draws: &[],
        point_shadow_skinned_draws: &[],
        shadow_skinned_batches: &[],
        static_transparent_batches: &[],
        skinned_batches: &[],
        skinned_transparent_batches: &[],
        gizmos: &[],
        hud_vertex: None,
        hud_index: None,
        hud_index_count: 0,
        hud_instances: &[],
        hud_instance_count: 0,
        hud_atlas: None,
        albedo: dummy,
        model_albedo: None,
        normal_maps: None,
        mid_model_albedo: None,
        mid_normal_maps: None,
        maps_in_mid,
        rt: &[],
        materials: &[],
        material_count: 0,
        bvh_nodes: &[],
        bvh_node_count: 0,
        bvh_tris: &[],
        bvh_tri_count: 0,
        point_lights,
        particles: &[],
        particle_camera: ParticleCamera {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            cam_right: [1.0, 0.0, 0.0, 0.0],
            cam_up: [0.0, 1.0, 0.0, 0.0],
            near_far: [0.1, 100.0],
        },
        volumetric_center: [0.0; 3],
        volumetric_light_dir: [0.0, 1.0, 0.0],
        volumetric_resolution: 0,
        volumetric_steps: 0,
        volumetric_blend: 0.0,
    }
}
