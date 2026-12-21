use ash::vk;
use rai_engine_core::player_ui::ndc_draw::NdcVertex;
use rai_engine_vulkan::gpu::cmd_image_barrier;
use rai_engine_vulkan::{FRAMES_IN_FLIGHT, MemoryLocation, VulkanError};

use crate::engine2d::mesh::InstanceData;

use super::FrameInput;
use super::Renderer;
use super::support::{area, set_viewport, set_viewport_at};

impl Renderer {
    pub fn render(
        &mut self,
        frame: &rai_engine_vulkan::FrameTarget,
        input: FrameInput<'_>,
    ) -> Result<(), VulkanError> {
        self.render_impl(frame, input, false)
    }

    /// Variante para el editor: dibuja en el sub-rect de `frame` y deja la imagen en
    /// `COLOR_ATTACHMENT_OPTIMAL` para que egui la componga encima.
    pub fn render_into(
        &mut self,
        frame: &rai_engine_vulkan::FrameTarget,
        input: FrameInput<'_>,
    ) -> Result<(), VulkanError> {
        self.render_impl(frame, input, true)
    }

    fn render_impl(
        &mut self,
        frame: &rai_engine_vulkan::FrameTarget,
        input: FrameInput<'_>,
        embedded: bool,
    ) -> Result<(), VulkanError> {
        // El device se toma de una copia del `SharedGpu`: así el préstamo no ata `*self` y se
        // pueden recrear buffers/uniformes mientras el `&ash::Device` sigue vivo.
        let gpu = self.gpu.clone();
        let device = gpu.device();
        let cmd = frame.command;

        self.ensure_meshes(input.meshes)?;

        let slot = frame.slot % FRAMES_IN_FLIGHT;
        self.scene_uniforms[slot].write(0, bytemuck::bytes_of(input.scene_uniforms))?;

        // Instancias de todos los batches en un buffer contiguo; cada batch se dibuja con un
        // offset de instancia.
        let mut flat: Vec<InstanceData> = Vec::new();
        let mut ranges: Vec<(usize, u32)> = Vec::with_capacity(input.batches.len());
        for (mesh_idx, instances) in input.batches {
            let first = flat.len() as u32;
            flat.extend_from_slice(instances);
            ranges.push((*mesh_idx, first));
        }
        let instance_bytes = flat.len() * std::mem::size_of::<InstanceData>();
        if self.instance_buffers[slot].size < instance_bytes.max(4) as u64 {
            self.instance_buffers[slot] = self.gpu.create_buffer(
                instance_bytes.max(4) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-instances",
            )?;
        }
        if !flat.is_empty() {
            self.instance_buffers[slot].write(0, bytemuck::cast_slice(&flat))?;
        }

        // Rejilla + colisiones + overlay de herramienta en un solo buffer de líneas de mundo; tres
        // draws con distinto `first_vertex` y el mismo uniform (igual que la ruta wgpu).
        let grid_verts = input.grid.as_ref().map(|g| g.vertices).unwrap_or(&[]);
        if let Some(grid) = &input.grid {
            self.line_uniforms[slot].write(0, bytemuck::bytes_of(&grid.uniforms))?;
        }
        let line_total = grid_verts.len() + input.collision.len() + input.tool_overlay.len();
        let line_bytes = line_total * std::mem::size_of::<NdcVertex>();
        if self.line_buffers[slot].size < line_bytes.max(4) as u64 {
            self.line_buffers[slot] = self.gpu.create_buffer(
                line_bytes.max(4) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-lines",
            )?;
        }
        if line_total > 0 {
            let mut verts: Vec<NdcVertex> = Vec::with_capacity(line_total);
            verts.extend_from_slice(grid_verts);
            verts.extend_from_slice(input.collision);
            verts.extend_from_slice(input.tool_overlay);
            self.line_buffers[slot].write(0, bytemuck::cast_slice(&verts))?;
        }

        // Overlays NDC: rejilla de pantalla como líneas y objeto/texto/cursor como triángulos.
        let ndc_line_bytes = std::mem::size_of_val(input.ui.screen_grid);
        if self.ndc_line_buffers[slot].size < ndc_line_bytes.max(4) as u64 {
            self.ndc_line_buffers[slot] = self.gpu.create_buffer(
                ndc_line_bytes.max(4) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-ndc-lines",
            )?;
        }
        if !input.ui.screen_grid.is_empty() {
            self.ndc_line_buffers[slot].write(0, bytemuck::cast_slice(input.ui.screen_grid))?;
        }

        let object_len = input.ui.object.len();
        let text_len = input.ui.text.len();
        let caret_len = input.ui.caret.len();
        let tri_total = object_len + text_len + caret_len;
        let tri_bytes = tri_total * std::mem::size_of::<NdcVertex>();
        if self.ndc_tri_buffers[slot].size < tri_bytes.max(4) as u64 {
            self.ndc_tri_buffers[slot] = self.gpu.create_buffer(
                tri_bytes.max(4) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-ndc-tris",
            )?;
        }
        if tri_total > 0 {
            let mut verts: Vec<NdcVertex> = Vec::with_capacity(tri_total);
            verts.extend_from_slice(input.ui.object);
            verts.extend_from_slice(input.ui.text);
            verts.extend_from_slice(input.ui.caret);
            self.ndc_tri_buffers[slot].write(0, bytemuck::cast_slice(&verts))?;
        }

        let hud_instance_count = input
            .hud
            .as_ref()
            .map(|hud| hud.instances.len())
            .unwrap_or(0);
        let hud_bytes = hud_instance_count * std::mem::size_of::<InstanceData>();
        if self.hud_instance_buffers[slot].size < hud_bytes.max(4) as u64 {
            self.hud_instance_buffers[slot] = self.gpu.create_buffer(
                hud_bytes.max(4) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                MemoryLocation::CpuToGpu,
                "2d-hud-instances",
            )?;
        }
        if let Some(hud) = &input.hud {
            self.ensure_hud_quad(hud.quad)?;
            if !hud.instances.is_empty() {
                self.hud_instance_buffers[slot].write(0, bytemuck::cast_slice(hud.instances))?;
            }
        }

        if let Some(gz) = &input.gizmo {
            self.gizmo_uniforms[slot].write(0, bytemuck::bytes_of(&gz.uniforms))?;
        }

        // ── Pase 1: escena fuera de pantalla ────────────────────────────────
        self.scene.begin(device, cmd);
        let extent = self.scene.extent;
        unsafe {
            let color_attachment = vk::RenderingAttachmentInfo::default()
                .image_view(self.scene.color.view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: input.clear,
                    },
                });
            let depth_attachment = vk::RenderingAttachmentInfo::default()
                .image_view(self.scene.depth.view)
                .image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                });
            let colors = [color_attachment];
            let info = vk::RenderingInfo::default()
                .render_area(area(extent))
                .layer_count(1)
                .color_attachments(&colors)
                .depth_attachment(&depth_attachment);
            device.cmd_begin_rendering(cmd, &info);
            set_viewport(device, cmd, extent);

            let pipeline = if input.use_2d_pipeline {
                self.pipe_scene_2d
            } else {
                self.pipe_scene_opaque
            };
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.layout_scene,
                0,
                &[self.scene_sets[slot], self.atlas_set],
                &[],
            );

            for ((mesh_idx, instances), (_, first_instance)) in
                input.batches.iter().zip(ranges.iter())
            {
                if instances.is_empty() {
                    continue;
                }
                let Some(mesh) = self.meshes.get(*mesh_idx) else {
                    continue;
                };
                let offset = (*first_instance as u64) * std::mem::size_of::<InstanceData>() as u64;
                device.cmd_bind_vertex_buffers(
                    cmd,
                    0,
                    &[mesh.vertex.buffer, self.instance_buffers[slot].buffer],
                    &[0, offset],
                );
                device.cmd_bind_index_buffer(cmd, mesh.index.buffer, 0, vk::IndexType::UINT32);
                device.cmd_draw_indexed(cmd, mesh.index_count, instances.len() as u32, 0, 0, 0);
            }
            device.cmd_end_rendering(cmd);
        }
        self.scene.end(device, cmd);

        // ── Pase 2: swapchain (blit + rejilla + colisiones + gizmo) ─────────
        cmd_image_barrier(
            device,
            cmd,
            frame.color_image,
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
        unsafe {
            let color_attachment = vk::RenderingAttachmentInfo::default()
                .image_view(frame.color_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: input.clear,
                    },
                });
            let colors = [color_attachment];
            let target = if embedded {
                vk::Rect2D {
                    offset: frame.offset,
                    extent: frame.extent,
                }
            } else {
                area(extent)
            };
            let info = vk::RenderingInfo::default()
                .render_area(target)
                .layer_count(1)
                .color_attachments(&colors);
            device.cmd_begin_rendering(cmd, &info);
            if embedded {
                set_viewport_at(device, cmd, frame.offset, frame.extent);
            } else {
                set_viewport(device, cmd, extent);
            }

            // Blit del scene target (cubre toda la pantalla).
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_blit);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.layout_blit,
                0,
                &[self.blit_set],
                &[],
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);

            // Rejilla, colisiones y overlay de herramienta comparten uniform y pipeline de líneas.
            if line_total > 0 {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_line);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layout_line,
                    0,
                    &[self.line_sets[slot]],
                    &[],
                );
                device.cmd_bind_vertex_buffers(cmd, 0, &[self.line_buffers[slot].buffer], &[0]);
                if !grid_verts.is_empty() {
                    device.cmd_draw(cmd, grid_verts.len() as u32, 1, 0, 0);
                }
                if !input.collision.is_empty() {
                    device.cmd_draw(
                        cmd,
                        input.collision.len() as u32,
                        1,
                        grid_verts.len() as u32,
                        0,
                    );
                }
                if !input.tool_overlay.is_empty() {
                    device.cmd_draw(
                        cmd,
                        input.tool_overlay.len() as u32,
                        1,
                        (grid_verts.len() + input.collision.len()) as u32,
                        0,
                    );
                }
            }

            // Rejilla NDC de edición de UI (uniform NDC, pipeline de líneas).
            if !input.ui.screen_grid.is_empty() {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_line);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layout_line,
                    0,
                    &[self.ndc_sets[slot]],
                    &[],
                );
                device.cmd_bind_vertex_buffers(cmd, 0, &[self.ndc_line_buffers[slot].buffer], &[0]);
                device.cmd_draw(cmd, input.ui.screen_grid.len() as u32, 1, 0, 0);
            }

            // Overlays NDC triangulados: objeto, texto y cursor (mismo uniform y pipeline).
            if tri_total > 0 {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_gizmo);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layout_line,
                    0,
                    &[self.ndc_sets[slot]],
                    &[],
                );
                device.cmd_bind_vertex_buffers(cmd, 0, &[self.ndc_tri_buffers[slot].buffer], &[0]);
                for (count, first) in [
                    (object_len, 0u32),
                    (text_len, object_len as u32),
                    (caret_len, (object_len + text_len) as u32),
                ] {
                    if count > 0 {
                        device.cmd_draw(cmd, count as u32, 1, first, 0);
                    }
                }
            }

            // Glyphs HUD de pantalla: quad unitario instanciado, atlas de UI y uniformes NDC.
            if let Some(hud) = &input.hud
                && !hud.instances.is_empty()
                && let Some(quad) = &self.hud_quad
            {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_hud);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layout_hud,
                    0,
                    &[self.hud_scene_sets[slot], self.hud_atlas_set],
                    &[],
                );
                device.cmd_bind_vertex_buffers(
                    cmd,
                    0,
                    &[quad.vertex.buffer, self.hud_instance_buffers[slot].buffer],
                    &[0, 0],
                );
                device.cmd_bind_index_buffer(cmd, quad.index.buffer, 0, vk::IndexType::UINT32);
                device.cmd_draw_indexed(cmd, quad.index_count, hud.instances.len() as u32, 0, 0, 0);
            }

            if let Some(gz) = &input.gizmo {
                let _ = gz;
                if self.gizmo_vertex_count > 0 {
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_gizmo);
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.layout_line,
                        0,
                        &[self.gizmo_sets[slot]],
                        &[],
                    );
                    device.cmd_bind_vertex_buffers(cmd, 0, &[self.gizmo_vertices.buffer], &[0]);
                    device.cmd_draw(cmd, self.gizmo_vertex_count, 1, 0, 0);
                }
            }
            device.cmd_end_rendering(cmd);
        }

        if !embedded {
            cmd_image_barrier(
                device,
                cmd,
                frame.color_image,
                vk::ImageAspectFlags::COLOR,
                1,
                1,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::empty(),
            );
        }
        Ok(())
    }
}
