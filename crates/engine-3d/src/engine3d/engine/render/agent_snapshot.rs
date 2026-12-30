//! Agent inspection camera and its independent offscreen snapshot.
//!
//! The snapshot uses its own [`FrameRenderer`] and command buffer, so it never
//! changes the editor/player camera, the presented frame, TAA history or the
//! renderer targets used by the user's parallel work.

use ash::vk;
use winit::dpi::PhysicalSize;

use super::*;
use crate::engine3d::config_3d::agent_camera::{
    AgentCamera, DEFAULT_AGENT_CAMERA_FOV_DEGREES, MAX_AGENT_CAMERA_FOV_DEGREES,
    MIN_AGENT_CAMERA_FOV_DEGREES,
};
use crate::engine3d::engine::commands::system::{
    validate_capture_png_path, write_capture_png,
};

/// Default snapshot size when the caller does not request one.
pub const AGENT_SNAPSHOT_DEFAULT_WIDTH: u32 = 960;
pub const AGENT_SNAPSHOT_DEFAULT_HEIGHT: u32 = 540;
const AGENT_SNAPSHOT_MIN_SIDE: u32 = 160;
const AGENT_SNAPSHOT_MAX_SIDE: u32 = 1280;

struct SnapshotSaved {
    size: PhysicalSize<u32>,
    prev_view_proj: [[f32; 4]; 4],
    last_draw_calls: u32,
    taa_frame: u32,
    snapshot_camera: Option<AgentCamera>,
    snapshot_mode: bool,
    rt_scene_cache: Option<(
        u64,
        std::sync::Arc<crate::engine3d::bvh::RtSceneBlob>,
    )>,
    rt_skinned_triangles: Vec<crate::engine3d::bvh::RtTriangle>,
    rt_skinned_materials: Vec<crate::engine3d::bvh::RtMaterialGpu>,
    rt_skinned_instances: Vec<crate::engine3d::bvh::SkinnedRtInstance>,
    rt_skinned_rebuild: bool,
    rt_skinned_tick: u32,
    static_scene: crate::engine3d::engine::render::static_scene::StaticSceneCache,
    lod_transitions: crate::engine3d::config_3d::lod_transition::LodTransitions,
}

fn snapshot_size(width: u32, height: u32) -> (u32, u32) {
    let width = if width == 0 {
        AGENT_SNAPSHOT_DEFAULT_WIDTH
    } else {
        width
    };
    let height = if height == 0 {
        AGENT_SNAPSHOT_DEFAULT_HEIGHT
    } else {
        height
    };
    (
        width.clamp(AGENT_SNAPSHOT_MIN_SIDE, AGENT_SNAPSHOT_MAX_SIDE),
        height.clamp(AGENT_SNAPSHOT_MIN_SIDE, AGENT_SNAPSHOT_MAX_SIDE),
    )
}

impl State {
    /// Sets the agent inspection camera. It is independent from the editor and
    /// player cameras; the edit-mode viewport shows its frustum in cyan.
    pub fn set_agent_camera(
        &mut self,
        eye: [f32; 3],
        target: [f32; 3],
        fov_degrees: f32,
    ) -> Result<AgentCamera, String> {
        let fov = if fov_degrees.is_finite() {
            fov_degrees.clamp(
                MIN_AGENT_CAMERA_FOV_DEGREES,
                MAX_AGENT_CAMERA_FOV_DEGREES,
            )
        } else {
            DEFAULT_AGENT_CAMERA_FOV_DEGREES
        };
        let camera = AgentCamera::new(eye, target, fov)?;
        self.agent_camera = Some(camera);
        Ok(camera)
    }

    /// Removes the agent camera and its frustum gizmo.
    pub fn clear_agent_camera(&mut self) {
        self.agent_camera = None;
    }

    #[must_use]
    pub fn agent_camera(&self) -> Option<AgentCamera> {
        self.agent_camera
    }

    /// Renders the current scene from the agent camera into an offscreen target
    /// and writes a PNG at `path`. Does not move the user's camera or present.
    pub fn capture_agent_camera_png(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32), String> {
        validate_capture_png_path(path)?;
        let camera = self
            .agent_camera
            .ok_or_else(|| "agent camera is not set; use agent_camera first".to_string())?;
        let (width, height) = snapshot_size(width, height);
        let extent = vk::Extent2D { width, height };
        let gpu = self.vulkan.clone();
        let device = gpu.device().clone();
        gpu.wait_idle()
            .map_err(|error| format!("could not wait for the GPU: {error:?}"))?;

        let target = gpu
            .create_image(
                extent,
                gpu.swapchain_format(),
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                vk::ImageAspectFlags::COLOR,
                "agent-camera-target",
            )
            .map_err(|error| error.to_string())?;

        let command_pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(gpu.queue_family_index())
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .map_err(|error| format!("could not create the snapshot command pool: {error:?}"))?;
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
                return Err(format!(
                    "could not allocate the snapshot command buffer: {error:?}"
                ));
            }
        };
        let fence = match unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) } {
            Ok(fence) => fence,
            Err(error) => {
                unsafe { device.destroy_command_pool(command_pool, None) };
                return Err(format!("could not create the snapshot fence: {error:?}"));
            }
        };

        let snapshot_renderer = match self.agent_snapshot_renderer.take() {
            Some(renderer) => renderer,
            None => match crate::engine3d::vulkan::FrameRenderer::new_for_extent(
                &gpu,
                self.texture_array.image(),
                extent,
            ) {
                Ok(renderer) => renderer,
                Err(error) => {
                    unsafe {
                        device.destroy_fence(fence, None);
                        device.destroy_command_pool(command_pool, None);
                    }
                    return Err(format!(
                        "could not create the agent snapshot renderer: {error}"
                    ));
                }
            },
        };
        let main_renderer = self.frame_renderer.replace(snapshot_renderer);
        let saved = SnapshotSaved {
            size: self.size,
            prev_view_proj: self.prev_view_proj,
            last_draw_calls: self.last_draw_calls,
            taa_frame: self.taa_frame,
            snapshot_camera: self.snapshot_camera,
            snapshot_mode: self.snapshot_mode,
            rt_scene_cache: self.rt_scene_cache.take(),
            rt_skinned_triangles: std::mem::take(&mut self.rt_skinned_triangles),
            rt_skinned_materials: std::mem::take(&mut self.rt_skinned_materials),
            rt_skinned_instances: std::mem::take(&mut self.rt_skinned_instances),
            rt_skinned_rebuild: self.rt_skinned_rebuild,
            rt_skinned_tick: self.rt_skinned_tick,
            static_scene: std::mem::take(&mut self.static_scene),
            lod_transitions: std::mem::take(&mut self.lod_transitions),
        };
        self.snapshot_camera = Some(camera);
        self.snapshot_mode = true;
        self.size = PhysicalSize::new(width, height);

        let frame = FrameTarget {
            slot: 0,
            image_index: 0,
            command,
            color_view: target.view,
            color_image: target.image,
            extent,
            offset: vk::Offset2D::default(),
            format: gpu.swapchain_format(),
        };
        let render_result = unsafe {
            device
                .begin_command_buffer(
                    command,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|error| format!("could not begin the snapshot frame: {error:?}"))
            .and_then(|()| {
                self.render_into(&frame)
                    .map_err(|error| format!("could not render the agent snapshot: {error:?}"))
            })
            .and_then(|()| unsafe {
                device
                    .end_command_buffer(command)
                    .map_err(|error| format!("could not end the snapshot frame: {error:?}"))
            })
            .and_then(|()| unsafe {
                device
                    .reset_fences(&[fence])
                    .map_err(|error| format!("could not reset the snapshot fence: {error:?}"))
            })
            .and_then(|()| {
                let submit =
                    vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command));
                unsafe { gpu.submit(&[submit], fence) }
                    .map_err(|error| format!("could not submit the snapshot frame: {error:?}"))
            })
            .and_then(|()| unsafe {
                device
                    .wait_for_fences(&[fence], true, u64::MAX)
                    .map_err(|error| format!("could not wait for the snapshot frame: {error:?}"))
            })
        };

        self.size = saved.size;
        self.prev_view_proj = saved.prev_view_proj;
        self.last_draw_calls = saved.last_draw_calls;
        self.taa_frame = saved.taa_frame;
        self.snapshot_camera = saved.snapshot_camera;
        self.snapshot_mode = saved.snapshot_mode;
        self.rt_scene_cache = saved.rt_scene_cache;
        self.rt_skinned_triangles = saved.rt_skinned_triangles;
        self.rt_skinned_materials = saved.rt_skinned_materials;
        self.rt_skinned_instances = saved.rt_skinned_instances;
        self.rt_skinned_rebuild = saved.rt_skinned_rebuild;
        self.rt_skinned_tick = saved.rt_skinned_tick;
        self.static_scene = saved.static_scene;
        self.lod_transitions = saved.lod_transitions;
        let snapshot_renderer = self
            .frame_renderer
            .take()
            .expect("snapshot renderer was installed");
        self.frame_renderer = main_renderer;

        let png_result = render_result.and_then(|()| {
            snapshot_renderer
                .capture_presented_rgba8()
                .map_err(|error| format!("could not read the agent snapshot: {error}"))
                .and_then(|(width, height, rgba)| write_capture_png(path, width, height, &rgba))
        });
        self.agent_snapshot_renderer = Some(snapshot_renderer);
        unsafe {
            device.destroy_fence(fence, None);
            device.destroy_command_pool(command_pool, None);
        }
        drop(target);
        png_result
    }
}

#[cfg(test)]
mod tests {
    use super::snapshot_size;

    #[test]
    fn snapshot_size_defaults_and_clamps() {
        assert_eq!(snapshot_size(0, 0), (960, 540));
        assert_eq!(snapshot_size(1, 10_000), (160, 1280));
        assert_eq!(snapshot_size(640, 480), (640, 480));
    }
}
