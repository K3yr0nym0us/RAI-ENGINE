use super::*;

impl FrameRenderer {
    /// Pases de billboards (F3):
    /// 1. Directos sobre el HDR de escena: aditivo (fuego) y alpha (lluvia/nieve), en un
    ///    solo rendering instance con la depth del forward en READ_ONLY.
    /// 2. WBOIT (humo/niebla): acumulación en `particles_accum` + `particles_reveal` con
    ///    depth en READ_ONLY, y resolve fullscreen sobre `particles_out` que `copy_color`
    ///    lleva al HDR (muestrear y escribir `scene` en el mismo pase es un feedback
    ///    loop ilegal). Sin ordenar partículas en CPU.
    pub fn particles_draw(
        &self,
        slot: usize,
        input: &FrameInput<'_>,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) -> Result<(), VulkanError> {
        let pool = &self.particle_pool;
        let drawable: Vec<&ParticleBatch> = input
            .particles
            .iter()
            .filter(|batch| pool.active.contains_key(&batch.id))
            .collect();
        if drawable.is_empty() {
            return Ok(());
        }
        let (direct, wboit): (Vec<&ParticleBatch>, Vec<&ParticleBatch>) =
            drawable.iter().copied().partition(|batch| batch.wboit == 0);
        let extent = self.targets.extent;
        // El forward escribió el color del HDR: visibilidad para la mezcla del pase.
        crate::engine3d::vulkan::gpu::cmd_image_barrier(
            device,
            cmd,
            self.targets.scene.image,
            vk::ImageAspectFlags::COLOR,
            1,
            1,
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::AccessFlags::COLOR_ATTACHMENT_READ,
        );

        // ── 1. Pases directos sobre el HDR ──────────────────────────────────────
        if !direct.is_empty() {
            let color = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.scene.view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE);
            // La depth llegó aquí en READ_ONLY (la dejó `forward_pass`) y se mantiene:
            // test activo, escritura deshabilitada; los soft particles la muestrean.
            let depth = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.depth.view)
                .image_layout(DEPTH_READ_ONLY)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::NONE);
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&color))
                .depth_attachment(&depth);
            unsafe {
                device.cmd_begin_rendering(cmd, &rendering);
                set_viewport(device, cmd, extent);
                for batch in &direct {
                    let entry = match pool.active.get(&batch.id) {
                        Some(entry) => entry,
                        None => continue,
                    };
                    // El modo de mezcla lo decide el material (fuego aditivo,
                    // lluvia/nieve alpha). Pipeline + flag del fragmento van alineados.
                    let pipeline = if batch.blend_alpha == 1 {
                        pool.draw_alpha_pipeline
                    } else {
                        pool.draw_pipeline
                    };
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    // `misc.w` = material_kind: el fragmento elige llama / nube / gota / grano.
                    let push = PushDraw {
                        view_proj: input.particle_camera.view_proj,
                        cam_right: input.particle_camera.cam_right,
                        cam_up: input.particle_camera.cam_up,
                        misc: [
                            batch.read_is_a,
                            batch.blend_alpha,
                            batch.soft,
                            batch.params.misc[0],
                        ],
                        depth_params: [
                            input.particle_camera.near_far[0],
                            input.particle_camera.near_far[1],
                            // Banda del preset del lote (niebla: 2,0 m).
                            if batch.softness > 0.0 {
                                batch.softness
                            } else {
                                SOFTNESS_M
                            },
                            0.0,
                        ],
                    };
                    device.cmd_push_constants(
                        cmd,
                        pool.draw_layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytes_of(&push),
                    );
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pool.draw_layout,
                        0,
                        &[entry.sets[slot]],
                        &[],
                    );
                    device.cmd_draw_indirect(cmd, entry.indirect.buffer, 0, 1, 0);
                }
                device.cmd_end_rendering(cmd);
            }
        }

        // ── 2. WBOIT: acumulación + resolve ─────────────────────────────────────
        if !wboit.is_empty() {
            // El resolve muestrea la escena (con los pases directos ya mezclados).
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                cmd,
                self.targets.scene.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            // Acumulación: clear de accum (0) y reveal (1.0) en el propio adjunto.
            let accum = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.particles_accum.view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(clear_color([0.0, 0.0, 0.0, 0.0]));
            let reveal = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.particles_reveal.view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(clear_color([1.0, 0.0, 0.0, 0.0]));
            let depth = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.depth.view)
                .image_layout(DEPTH_READ_ONLY)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::NONE);
            let attachments = [accum, reveal];
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                })
                .layer_count(1)
                .color_attachments(&attachments)
                .depth_attachment(&depth);
            unsafe {
                device.cmd_begin_rendering(cmd, &rendering);
                set_viewport(device, cmd, extent);
                for batch in &wboit {
                    let entry = match pool.active.get(&batch.id) {
                        Some(entry) => entry,
                        None => continue,
                    };
                    device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pool.wboit_pipeline,
                    );
                    let push = PushDraw {
                        view_proj: input.particle_camera.view_proj,
                        cam_right: input.particle_camera.cam_right,
                        cam_up: input.particle_camera.cam_up,
                        misc: [batch.read_is_a, 0, batch.soft, batch.params.misc[0]],
                        depth_params: [
                            input.particle_camera.near_far[0],
                            input.particle_camera.near_far[1],
                            // Banda del preset del lote (niebla: 2,0 m).
                            if batch.softness > 0.0 {
                                batch.softness
                            } else {
                                SOFTNESS_M
                            },
                            0.0,
                        ],
                    };
                    device.cmd_push_constants(
                        cmd,
                        pool.draw_layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        bytes_of(&push),
                    );
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        pool.draw_layout,
                        0,
                        &[entry.sets[slot]],
                        &[],
                    );
                    device.cmd_draw_indirect(cmd, entry.indirect.buffer, 0, 1, 0);
                }
                device.cmd_end_rendering(cmd);
            }
            // Los tres samplers del resolve leen imágenes escritas en este frame.
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                cmd,
                self.targets.scene.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                cmd,
                self.targets.particles_accum.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                cmd,
                self.targets.particles_reveal.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ,
            );
            // Resolve sobre `particles_out` (no sobre `scene`: feedback loop).
            let out = vk::RenderingAttachmentInfo::default()
                .image_view(self.targets.particles_out.view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE);
            let resolve = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&out));
            unsafe {
                device.cmd_begin_rendering(cmd, &resolve);
                set_viewport(device, cmd, extent);
                device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pool.resolve_pipeline,
                );
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    pool.resolve_layout,
                    0,
                    &[pool.resolve_sets[slot]],
                    &[],
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_rendering(cmd);
            }
            // El resolve muestreó la escena y las imágenes WBOIT: antes del copy y del
            // uso posterior como adjunto, visibilidad de esas lecturas como escrituras.
            crate::engine3d::vulkan::gpu::cmd_image_barrier(
                device,
                cmd,
                self.targets.scene.image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::SHADER_READ,
                vk::AccessFlags::TRANSFER_READ,
            );
            copy_color(
                device,
                cmd,
                &self.targets.particles_out,
                &self.targets.scene,
                extent,
                0,
            );
        }
        Ok(())
    }
}
