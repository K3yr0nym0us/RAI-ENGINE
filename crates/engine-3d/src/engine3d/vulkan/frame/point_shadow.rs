//! Omnidirectional point-light shadows (MaterialKind::Light).
//!
//! Each shadowed light owns six consecutive layers of a 2D depth array (one
//! per cube face, rendered with `shadow.vert`/`shadow_skinned.vert` using a
//! per-face view-projection pushed as a constant). With no shadowed light the
//! pass is skipped and the array is only transitioned to the layout declared by
//! its descriptor.

use super::*;
use crate::engine3d::particles::light::{
    MAX_ACTIVE_POINT_LIGHTS, POINT_LIGHT_NEAR, POINT_SHADOW_FACES, cube_face_view_proj,
};

fn begin_depth_layers(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    view: vk::ImageView,
    extent: vk::Extent2D,
    layers: u32,
) {
    let depth = vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(DEPTH_ATTACHMENT)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .clear_value(vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: 0,
            },
        });
    let info = vk::RenderingInfo::default()
        .render_area(vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent,
        })
        .layer_count(layers)
        .depth_attachment(&depth);
    unsafe { device.cmd_begin_rendering(cmd, &info) };
}

fn transition_layers(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    current: &mut vk::ImageLayout,
    want: vk::ImageLayout,
) {
    if *current == want {
        return;
    }
    let barrier = crate::engine3d::vulkan::gpu::image_memory_barrier2(
        image,
        vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: POINT_SHADOW_ARRAY_LAYERS,
        },
        *current,
        want,
        vk::PipelineStageFlags::ALL_COMMANDS,
        vk::PipelineStageFlags::ALL_COMMANDS,
        vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
        vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
    );
    let barriers = [barrier];
    let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
    unsafe { device.cmd_pipeline_barrier2(cmd, &dependency) };
    *current = want;
}

fn face_push(view_proj: &[[f32; 4]; 4]) -> [u8; 80] {
    let mut push = [0u8; 80];
    let bytes = bytemuck::cast_slice::<[f32; 4], u8>(&view_proj[..]);
    push[..64].copy_from_slice(bytes);
    push
}

impl FrameRenderer {
    pub fn point_shadow_read_only(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        transition_layers(
            device,
            cmd,
            self.targets.point_shadow.image,
            &mut self.point_shadow_layout,
            DEPTH_READ_ONLY,
        );
    }

    pub fn point_shadow_pass(
        &mut self,
        slot: usize,
        input: &FrameInput<'_>,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) -> Result<(), VulkanError> {
        let count = (input.point_lights.header[0].round() as usize).min(MAX_ACTIVE_POINT_LIGHTS);
        let shadowed: Vec<(u8, [f32; 3], f32)> = input.point_lights.lights[..count]
            .iter()
            .filter_map(|light| {
                let slot_value = light.shadow_info[0];
                if slot_value < 0.0 {
                    return None;
                }
                Some((
                    slot_value as u8,
                    [
                        light.position_range[0],
                        light.position_range[1],
                        light.position_range[2],
                    ],
                    light.position_range[3],
                ))
            })
            .collect();
        if shadowed.is_empty() {
            // No light samples the map without a shadow slot, but keep the
            // layers defined as "no occluder" while any point light is active
            // instead of leaving stale/undefined depth from a previous frame.
            if count > 0 {
                let image = self.targets.point_shadow.image;
                let extent = self.targets.point_shadow.extent;
                transition_layers(
                    device,
                    cmd,
                    image,
                    &mut self.point_shadow_layout,
                    DEPTH_ATTACHMENT,
                );
                begin_depth_layers(
                    device,
                    cmd,
                    self.targets.point_shadow.view,
                    extent,
                    POINT_SHADOW_ARRAY_LAYERS,
                );
                unsafe { device.cmd_end_rendering(cmd) };
            }
            self.point_shadow_read_only(device, cmd);
            return Ok(());
        }
        let image = self.targets.point_shadow.image;
        let extent = self.targets.point_shadow.extent;
        transition_layers(
            device,
            cmd,
            image,
            &mut self.point_shadow_layout,
            DEPTH_ATTACHMENT,
        );
        begin_depth_layers(
            device,
            cmd,
            self.targets.point_shadow.view,
            extent,
            POINT_SHADOW_ARRAY_LAYERS,
        );
        unsafe { device.cmd_end_rendering(cmd) };
        transition_layers(
            device,
            cmd,
            image,
            &mut self.point_shadow_layout,
            DEPTH_READ_ONLY,
        );
        for (shadow_slot, position, range) in shadowed {
            if range <= POINT_LIGHT_NEAR {
                continue;
            }
            for face in 0..POINT_SHADOW_FACES {
                let layer = u32::from(shadow_slot) * POINT_SHADOW_FACES as u32 + face as u32;
                let Some(layer_view) = self.targets.point_shadow.layer_view(layer) else {
                    break;
                };
                let list = usize::from(shadow_slot) * POINT_SHADOW_FACES + face;
                let static_draws: &[ShadowDraw<'_>] =
                    match input.point_shadow_static_draws.get(list) {
                        Some(draws) => draws.as_slice(),
                        None => &[],
                    };
                let skinned_draws: &[SkinnedShadowDraw] =
                    match input.point_shadow_skinned_draws.get(list) {
                        Some(draws) => draws.as_slice(),
                        None => &[],
                    };
                if static_draws.is_empty() && skinned_draws.is_empty() {
                    continue;
                }
                transition_layers(
                    device,
                    cmd,
                    image,
                    &mut self.point_shadow_layout,
                    DEPTH_ATTACHMENT,
                );
                begin_depth(device, cmd, layer_view, extent);
                set_viewport(device, cmd, extent);
                let view_proj = cube_face_view_proj(position, range, face);
                let push = face_push(&view_proj);
                self.draw_point_depth(slot, input, static_draws, skinned_draws, &push, device, cmd);
                unsafe { device.cmd_end_rendering(cmd) };
                transition_layers(
                    device,
                    cmd,
                    image,
                    &mut self.point_shadow_layout,
                    DEPTH_READ_ONLY,
                );
            }
        }
        transition_layers(
            device,
            cmd,
            image,
            &mut self.point_shadow_layout,
            DEPTH_READ_ONLY,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_point_depth(
        &self,
        slot: usize,
        input: &FrameInput<'_>,
        static_draws: &[ShadowDraw<'_>],
        skinned_draws: &[SkinnedShadowDraw],
        push: &[u8; 80],
        device: &ash::Device,
        cmd: vk::CommandBuffer,
    ) {
        if !static_draws.is_empty() {
            unsafe {
                device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.point_shadow_pipeline,
                );
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layouts[2],
                    0,
                    &[self.sets.scene[slot]],
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.layouts[2],
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    push,
                );
            }
            let stride = std::mem::size_of::<crate::engine3d::mesh::InstanceData>() as u64;
            for draw in static_draws {
                let base = self.shadow_offsets.get(draw.batch).copied().unwrap_or(0);
                draw_one(
                    device,
                    cmd,
                    draw.vertex,
                    draw.index,
                    draw.index_count,
                    draw.count,
                    &self.instances[slot],
                    base + u64::from(draw.first) * stride,
                );
            }
        }
        if !skinned_draws.is_empty() {
            unsafe {
                device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.point_shadow_skinned_pipeline,
                );
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layouts[3],
                    0,
                    &[
                        self.sets.scene[slot],
                        self.sets.empty,
                        self.sets.joints[slot],
                    ],
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.layouts[3],
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    push,
                );
            }
            let stride = std::mem::size_of::<crate::engine3d::mesh::SkinnedInstanceData>() as u64;
            for draw in skinned_draws {
                let Some(batch) = input.shadow_skinned_batches.get(draw.batch) else {
                    continue;
                };
                let base = self
                    .shadow_skinned_offsets
                    .get(draw.batch)
                    .copied()
                    .unwrap_or(0);
                draw_one(
                    device,
                    cmd,
                    batch.vertex,
                    batch.index,
                    batch.index_count,
                    draw.count,
                    &self.instances[slot],
                    base + u64::from(draw.first) * stride,
                );
            }
        }
    }
}
