//! Omnidirectional point-light shadows (MaterialKind::Light and fire emitters).
//!
//! Each shadowed light owns six consecutive layers of a 2D depth array (one
//! per cube face, rendered with `shadow.vert`/`shadow_skinned.vert` using a
//! per-face view-projection pushed as a constant). With no shadowed light the
//! pass is skipped and the array is only transitioned to the layout declared by
//! its descriptor.
//!
//! Faces are cached per slot when the light anchor/range/near plane and the
//! caster geometry are unchanged, so a static fire with static nearby geometry
//! does not re-render 6 × 512² depth maps every frame.

use super::*;
use crate::engine3d::particles::light::{
    MAX_ACTIVE_POINT_LIGHTS, MAX_SHADOWED_POINT_LIGHTS, POINT_SHADOW_FACES, cube_face_view_proj,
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

/// Per-slot key of the rendered shadow map: stable anchor, range and near plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PointShadowSlotKey {
    position: [u32; 3],
    range: u32,
    near: u32,
}

impl PointShadowSlotKey {
    fn new(position: [f32; 3], range: f32, near: f32) -> Self {
        Self {
            position: [
                position[0].to_bits(),
                position[1].to_bits(),
                position[2].to_bits(),
            ],
            range: range.to_bits(),
            near: near.to_bits(),
        }
    }
}

/// Cached shadow faces of the last frame plus the caster geometry they were built from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PointShadowCache {
    geometry_hash: u64,
    slots: [Option<PointShadowSlotKey>; MAX_SHADOWED_POINT_LIGHTS],
}

impl PointShadowCache {
    pub(super) fn invalidate(&mut self) {
        *self = Self::default();
    }
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x100_0000_01b3);
    }
}

fn hash_usize(hash: &mut u64, value: usize) {
    hash_bytes(hash, &(value as u64).to_ne_bytes());
}

/// Fingerprint of every caster batch the point shadow pass can draw. Covers
/// instance transforms, skinned palettes, LOD/index counts and buffer identity
/// so a static scene hashes to the same value while moving/animated casters,
/// edits, LOD switches or mesh swaps invalidate the cached faces.
fn point_shadow_geometry_hash(input: &FrameInput<'_>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut seen_static = vec![false; input.shadow_static_batches.len()];
    hash_usize(&mut hash, input.point_shadow_static_draws.len());
    for list in input.point_shadow_static_draws {
        hash_usize(&mut hash, list.len());
        for draw in list {
            hash_usize(&mut hash, draw.batch);
            hash_usize(&mut hash, draw.first as usize);
            hash_usize(&mut hash, draw.count as usize);
            hash_usize(&mut hash, draw.index_count as usize);
            let Some(batch) = input.shadow_static_batches.get(draw.batch) else {
                continue;
            };
            if std::mem::replace(&mut seen_static[draw.batch], true) {
                continue;
            }
            hash_usize(&mut hash, batch.instance_count as usize);
            hash_usize(&mut hash, batch.index_count as usize);
            hash_usize(&mut hash, std::ptr::from_ref(batch.vertex) as usize);
            hash_usize(&mut hash, std::ptr::from_ref(batch.index) as usize);
            hash_bytes(&mut hash, batch.instances);
        }
    }
    let mut seen_skinned = vec![false; input.shadow_skinned_batches.len()];
    hash_usize(&mut hash, input.point_shadow_skinned_draws.len());
    for list in input.point_shadow_skinned_draws {
        hash_usize(&mut hash, list.len());
        for draw in list {
            hash_usize(&mut hash, draw.batch);
            hash_usize(&mut hash, draw.first as usize);
            hash_usize(&mut hash, draw.count as usize);
            let Some(batch) = input.shadow_skinned_batches.get(draw.batch) else {
                continue;
            };
            if std::mem::replace(&mut seen_skinned[draw.batch], true) {
                continue;
            }
            hash_usize(&mut hash, batch.instance_count as usize);
            hash_usize(&mut hash, batch.index_count as usize);
            hash_usize(&mut hash, std::ptr::from_ref(batch.vertex) as usize);
            hash_usize(&mut hash, std::ptr::from_ref(batch.index) as usize);
            hash_bytes(&mut hash, batch.instances);
            hash_usize(&mut hash, batch.palettes.len());
            for palette in batch.palettes {
                for matrix in palette.iter() {
                    for row in matrix {
                        hash_bytes(&mut hash, bytemuck::cast_slice(row));
                    }
                }
            }
        }
    }
    hash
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
        // (shadow slot, stable shadow anchor, range, near plane)
        let shadowed: Vec<(usize, [f32; 3], f32, f32)> = input.point_lights.lights[..count]
            .iter()
            .filter_map(|light| {
                let slot_value = light.shadow_info[0];
                if slot_value < 0.0 {
                    return None;
                }
                let shadow_slot = slot_value.round() as usize;
                if shadow_slot >= MAX_SHADOWED_POINT_LIGHTS {
                    return None;
                }
                Some((
                    shadow_slot,
                    [
                        light.shadow_pos_near[0],
                        light.shadow_pos_near[1],
                        light.shadow_pos_near[2],
                    ],
                    light.position_range[3],
                    light.shadow_pos_near[3],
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
                self.point_shadow_cache.invalidate();
            }
            self.point_shadow_read_only(device, cmd);
            return Ok(());
        }

        let geometry_hash = point_shadow_geometry_hash(input);
        let cache_valid = self.point_shadow_cache.geometry_hash == geometry_hash;
        let mut present = [false; MAX_SHADOWED_POINT_LIGHTS];
        let mut changed = Vec::new();
        for &(shadow_slot, position, range, near) in &shadowed {
            let key = PointShadowSlotKey::new(position, range, near);
            present[shadow_slot] = true;
            if !cache_valid || self.point_shadow_cache.slots[shadow_slot] != Some(key) {
                changed.push((shadow_slot, position, range, near, key));
            }
        }
        for shadow_slot in 0..MAX_SHADOWED_POINT_LIGHTS {
            if !present[shadow_slot] {
                self.point_shadow_cache.slots[shadow_slot] = None;
            }
        }
        if changed.is_empty() {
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
        for (shadow_slot, position, range, near, key) in changed {
            let drawable = range > near && near > 0.0;
            for face in 0..POINT_SHADOW_FACES {
                let layer = shadow_slot as u32 * POINT_SHADOW_FACES as u32 + face as u32;
                let Some(layer_view) = self.targets.point_shadow.layer_view(layer) else {
                    break;
                };
                // Every face of a redrawn slot is cleared, even without casters,
                // so it reads as "no occluder" instead of stale depth.
                begin_depth(device, cmd, layer_view, extent);
                if drawable {
                    let list = shadow_slot * POINT_SHADOW_FACES + face;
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
                    if !static_draws.is_empty() || !skinned_draws.is_empty() {
                        set_viewport(device, cmd, extent);
                        let view_proj = cube_face_view_proj(position, range, near, face);
                        let push = face_push(&view_proj);
                        self.draw_point_depth(
                            slot,
                            input,
                            static_draws,
                            skinned_draws,
                            &push,
                            device,
                            cmd,
                        );
                    }
                }
                unsafe { device.cmd_end_rendering(cmd) };
            }
            self.point_shadow_cache.slots[shadow_slot] = Some(key);
        }
        self.point_shadow_cache.geometry_hash = geometry_hash;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_tracks_anchor_range_and_near() {
        let base = PointShadowSlotKey::new([0.0, 1.0, 0.0], 8.0, 0.35);
        assert_eq!(base, PointShadowSlotKey::new([0.0, 1.0, 0.0], 8.0, 0.35));
        assert_ne!(base, PointShadowSlotKey::new([0.1, 1.0, 0.0], 8.0, 0.35));
        assert_ne!(base, PointShadowSlotKey::new([0.0, 1.0, 0.0], 9.0, 0.35));
        assert_ne!(base, PointShadowSlotKey::new([0.0, 1.0, 0.0], 8.0, 0.4));
    }
}
