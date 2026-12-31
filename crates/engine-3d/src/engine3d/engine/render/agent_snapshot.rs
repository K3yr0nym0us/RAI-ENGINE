//! Agent inspection camera and its independent offscreen snapshot.
//!
//! The snapshot uses its own [`FrameRenderer`] and a dedicated [`WorkStream`],
//! so it never changes the editor/player camera, the presented frame, TAA
//! history or the renderer targets used by the user's parallel work. Recording
//! only submits GPU work; fence polling, pixel conversion and PNG encoding are
//! handled across later frames and a worker thread.

use std::sync::mpsc;

use ash::vk;
use winit::dpi::PhysicalSize;

use super::*;
use crate::engine3d::config_3d::agent_camera::{
    AgentCamera, DEFAULT_AGENT_CAMERA_FOV_DEGREES, DEFAULT_AGENT_CAMERA_TTL_MS,
    MAX_AGENT_CAMERA_FOV_DEGREES, MIN_AGENT_CAMERA_FOV_DEGREES,
};
use crate::engine3d::engine::commands::system::{validate_capture_png_path, write_capture_png};
use crate::engine3d::vulkan::frame::encode_linear_rgba8_to_srgb_in_place;
use crate::engine3d::vulkan::gpu::{MemoryLocation, WorkStream};
use crate::engine3d::vulkan::{FrameRenderer, FrameTarget, GpuBuffer, GpuImage};

/// Default snapshot size when the caller does not request one.
pub const AGENT_SNAPSHOT_DEFAULT_WIDTH: u32 = 960;
pub const AGENT_SNAPSHOT_DEFAULT_HEIGHT: u32 = 540;
const AGENT_SNAPSHOT_MIN_SIDE: u32 = 160;
const AGENT_SNAPSHOT_MAX_SIDE: u32 = 1280;

/// Finished (or failed) agent snapshot PNG: saved path and image size/result.
pub(crate) type AgentCameraPng = (String, Result<(u32, u32), String>);

pub(crate) struct AgentSnapshotJob {
    path: String,
    width: u32,
    height: u32,
    readback: GpuBuffer,
}

pub(crate) struct AgentSnapshotPng {
    path: String,
    receiver: mpsc::Receiver<AgentSnapshotPngDone>,
}

struct AgentSnapshotPngDone {
    readback: GpuBuffer,
    path: String,
    result: Result<(u32, u32), String>,
}

/// Deferred GPU/CPU state for agent camera snapshots, owned by `State`.
#[derive(Default)]
pub(crate) struct AgentSnapshotState {
    pub(crate) work: Option<WorkStream>,
    pub(crate) target: Option<(vk::Extent2D, GpuImage)>,
    pub(crate) readback: Option<GpuBuffer>,
    pub(crate) job: Option<AgentSnapshotJob>,
    pub(crate) png: Option<AgentSnapshotPng>,
}

pub(crate) struct SnapshotSaved {
    size: PhysicalSize<u32>,
    prev_view_proj: [[f32; 4]; 4],
    last_draw_calls: u32,
    taa_frame: u32,
    snapshot_camera: Option<AgentCamera>,
    snapshot_mode: bool,
    suppress_mouse_hover: bool,
    capture_frame: bool,
    capture_include_ui: bool,
    rt_scene_cache: Option<(u64, std::sync::Arc<crate::engine3d::bvh::RtSceneBlob>)>,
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

fn encode_snapshot_png(
    path: &str,
    width: u32,
    height: u32,
    readback: &GpuBuffer,
) -> Result<(u32, u32), String> {
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "the agent snapshot size overflows".to_string())?;
    let mut rgba = readback
        .mapped_bytes()
        .and_then(|bytes| bytes.get(..len))
        .ok_or_else(|| "the agent snapshot readback is incomplete".to_string())?
        .to_vec();
    encode_linear_rgba8_to_srgb_in_place(&mut rgba);
    write_capture_png(path, width, height, &rgba)
}

impl State {
    pub(crate) fn save_offscreen_state(&mut self) -> SnapshotSaved {
        SnapshotSaved {
            size: self.size,
            prev_view_proj: self.prev_view_proj,
            last_draw_calls: self.last_draw_calls,
            taa_frame: self.taa_frame,
            snapshot_camera: self.snapshot_camera,
            snapshot_mode: self.snapshot_mode,
            suppress_mouse_hover: self.suppress_mouse_hover,
            capture_frame: self.capture_frame,
            capture_include_ui: self.capture_include_ui,
            rt_scene_cache: self.rt_scene_cache.take(),
            rt_skinned_triangles: std::mem::take(&mut self.rt_skinned_triangles),
            rt_skinned_materials: std::mem::take(&mut self.rt_skinned_materials),
            rt_skinned_instances: std::mem::take(&mut self.rt_skinned_instances),
            rt_skinned_rebuild: self.rt_skinned_rebuild,
            rt_skinned_tick: self.rt_skinned_tick,
            static_scene: std::mem::take(&mut self.static_scene),
            lod_transitions: std::mem::take(&mut self.lod_transitions),
        }
    }

    pub(crate) fn restore_offscreen_state(&mut self, saved: SnapshotSaved) {
        self.size = saved.size;
        self.prev_view_proj = saved.prev_view_proj;
        self.last_draw_calls = saved.last_draw_calls;
        self.taa_frame = saved.taa_frame;
        self.snapshot_camera = saved.snapshot_camera;
        self.snapshot_mode = saved.snapshot_mode;
        self.suppress_mouse_hover = saved.suppress_mouse_hover;
        self.capture_frame = saved.capture_frame;
        self.capture_include_ui = saved.capture_include_ui;
        self.rt_scene_cache = saved.rt_scene_cache;
        self.rt_skinned_triangles = saved.rt_skinned_triangles;
        self.rt_skinned_materials = saved.rt_skinned_materials;
        self.rt_skinned_instances = saved.rt_skinned_instances;
        self.rt_skinned_rebuild = saved.rt_skinned_rebuild;
        self.rt_skinned_tick = saved.rt_skinned_tick;
        self.static_scene = saved.static_scene;
        self.lod_transitions = saved.lod_transitions;
    }

    /// Precreates the offscreen snapshot renderer and its default buffers on
    /// the caller's thread (the editor calls it from the engine loader thread),
    /// so the first agent screenshot does not build pipelines on the UI thread.
    pub fn warm_agent_snapshot(&mut self) {
        let extent = vk::Extent2D {
            width: AGENT_SNAPSHOT_DEFAULT_WIDTH,
            height: AGENT_SNAPSHOT_DEFAULT_HEIGHT,
        };
        if self.agent_snapshot.work.is_none() {
            match WorkStream::new(&self.vulkan, "agent-snapshot") {
                Ok(work) => self.agent_snapshot.work = Some(work),
                Err(error) => {
                    log::warn!("[agente] no se pudo crear el stream de capturas: {error}");
                    return;
                }
            }
        }
        if !self
            .agent_snapshot
            .target
            .as_ref()
            .is_some_and(|(current, _)| *current == extent)
        {
            match self.vulkan.create_image(
                extent,
                self.vulkan.swapchain_format(),
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                vk::ImageAspectFlags::COLOR,
                "agent-camera-target",
            ) {
                Ok(target) => self.agent_snapshot.target = Some((extent, target)),
                Err(error) => {
                    log::warn!("[agente] no se pudo crear el target de captura: {error}");
                    return;
                }
            }
        }
        let byte_len = u64::from(extent.width) * u64::from(extent.height) * 4;
        let needs_readback = self
            .agent_snapshot
            .readback
            .as_ref()
            .is_none_or(|buffer| buffer.size < byte_len);
        if needs_readback {
            match self.vulkan.create_buffer(
                byte_len,
                vk::BufferUsageFlags::TRANSFER_DST,
                MemoryLocation::GpuToCpu,
                "agent-snapshot-readback",
            ) {
                Ok(buffer) => self.agent_snapshot.readback = Some(buffer),
                Err(error) => {
                    log::warn!("[agente] no se pudo crear el buffer de lectura: {error}");
                }
            }
        }
        if self.agent_snapshot_renderer.is_none() {
            match FrameRenderer::new_for_extent(&self.vulkan, self.texture_array.image(), extent) {
                Ok(renderer) => self.agent_snapshot_renderer = Some(renderer),
                Err(error) => {
                    log::warn!("[agente] no se pudo precrear el renderer de capturas: {error}");
                }
            }
        }
    }

    /// Sets the independent inspection camera of `owner`. Each owner has its
    /// own camera; the edit-mode viewport shows every camera's colored frustum.
    pub fn set_agent_camera(
        &mut self,
        owner: &str,
        eye: [f32; 3],
        target: [f32; 3],
        fov_degrees: f32,
        now_ms: u64,
    ) -> Result<AgentCamera, String> {
        let fov = if fov_degrees.is_finite() {
            fov_degrees.clamp(MIN_AGENT_CAMERA_FOV_DEGREES, MAX_AGENT_CAMERA_FOV_DEGREES)
        } else {
            DEFAULT_AGENT_CAMERA_FOV_DEGREES
        };
        let camera = AgentCamera::new(eye, target, fov)?;
        self.agent_cameras
            .prune(now_ms, DEFAULT_AGENT_CAMERA_TTL_MS);
        self.agent_cameras.set(owner, camera, now_ms)?;
        Ok(camera)
    }

    /// Removes `owner`'s camera and its frustum gizmo; returns whether it existed.
    pub fn clear_agent_camera(&mut self, owner: &str) -> bool {
        self.agent_cameras.remove(owner)
    }

    /// `owner`'s camera, refreshing its last use timestamp.
    pub fn agent_camera(&mut self, owner: &str, now_ms: u64) -> Option<AgentCamera> {
        self.agent_cameras
            .prune(now_ms, DEFAULT_AGENT_CAMERA_TTL_MS);
        self.agent_cameras.touch(owner, now_ms)
    }

    /// Drops idle agent cameras (TTL cleanup) before the next frame is drawn.
    pub fn prune_agent_cameras(&mut self, now_ms: u64) {
        self.agent_cameras
            .prune(now_ms, DEFAULT_AGENT_CAMERA_TTL_MS);
    }

    /// Starts an offscreen render from `owner`'s agent camera to `path`.
    /// `camera_override` atomically sets that owner's camera first (one-call
    /// set+capture) and never affects another owner. Recording and submission
    /// happen here; reading the GPU result and writing the PNG are completed
    /// asynchronously by [`Self::poll_agent_camera_png`].
    pub fn begin_agent_camera_png(
        &mut self,
        owner: &str,
        path: &str,
        width: u32,
        height: u32,
        now_ms: u64,
        camera_override: Option<AgentCamera>,
    ) -> Result<(), String> {
        validate_capture_png_path(path)?;
        if self.agent_snapshot.job.is_some() || self.agent_snapshot.png.is_some() {
            return Err("another agent screenshot is still in progress".to_string());
        }
        self.agent_cameras
            .prune(now_ms, DEFAULT_AGENT_CAMERA_TTL_MS);
        let camera = match camera_override {
            Some(camera) => {
                self.agent_cameras.set(owner, camera, now_ms)?;
                camera
            }
            None => self
                .agent_cameras
                .touch(owner, now_ms)
                .ok_or_else(|| {
                    format!(
                        "agent camera is not set for '{owner}'; use agent_camera set or pass position and target"
                    )
                })?,
        };
        let (width, height) = snapshot_size(width, height);
        let extent = vk::Extent2D { width, height };
        let gpu = self.vulkan.clone();

        if self.agent_snapshot.work.is_none() {
            let stream = WorkStream::new(&gpu, "agent-snapshot")
                .map_err(|error| format!("could not create the agent snapshot stream: {error}"))?;
            self.agent_snapshot.work = Some(stream);
        }

        let target_ready = self
            .agent_snapshot
            .target
            .as_ref()
            .is_some_and(|(current, _)| *current == extent);
        if !target_ready {
            let target = gpu
                .create_image(
                    extent,
                    gpu.swapchain_format(),
                    vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    vk::ImageAspectFlags::COLOR,
                    "agent-camera-target",
                )
                .map_err(|error| error.to_string())?;
            self.agent_snapshot.target = Some((extent, target));
        }
        let Some((target_view, target_image)) = self
            .agent_snapshot
            .target
            .as_ref()
            .map(|(_, target)| (target.view, target.image))
        else {
            return Err("the agent snapshot target is missing".to_string());
        };

        let mut snapshot_renderer = match self.agent_snapshot_renderer.take() {
            Some(renderer) => renderer,
            None => match FrameRenderer::new_for_extent(&gpu, self.texture_array.image(), extent) {
                Ok(renderer) => renderer,
                Err(error) => {
                    return Err(format!(
                        "could not create the agent snapshot renderer: {error}"
                    ));
                }
            },
        };
        if let Err(error) = snapshot_renderer.set_offscreen_extent(extent) {
            self.agent_snapshot_renderer = Some(snapshot_renderer);
            return Err(format!(
                "could not resize the agent snapshot renderer: {error}"
            ));
        }

        let byte_len = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "the agent snapshot size overflows".to_string())?;
        let reuse_readback = self
            .agent_snapshot
            .readback
            .as_ref()
            .is_some_and(|buffer| buffer.size >= byte_len);
        let readback = if reuse_readback {
            self.agent_snapshot
                .readback
                .take()
                .expect("readback was checked")
        } else {
            match gpu.create_buffer(
                byte_len,
                vk::BufferUsageFlags::TRANSFER_DST,
                MemoryLocation::GpuToCpu,
                "agent-snapshot-readback",
            ) {
                Ok(buffer) => buffer,
                Err(error) => {
                    self.agent_snapshot_renderer = Some(snapshot_renderer);
                    return Err(error.to_string());
                }
            }
        };

        let command = match self.agent_snapshot.work.as_ref().map(|work| work.begin()) {
            Some(Ok(command)) => command,
            Some(Err(error)) => {
                self.agent_snapshot_renderer = Some(snapshot_renderer);
                self.agent_snapshot.readback = Some(readback);
                return Err(format!("could not begin the agent snapshot: {error}"));
            }
            None => {
                self.agent_snapshot_renderer = Some(snapshot_renderer);
                self.agent_snapshot.readback = Some(readback);
                return Err("the agent snapshot stream is missing".to_string());
            }
        };

        let main_renderer = self.frame_renderer.replace(snapshot_renderer);
        let saved = self.save_offscreen_state();
        self.snapshot_camera = Some(camera);
        self.snapshot_mode = true;
        self.suppress_mouse_hover = true;
        self.capture_frame = false;
        self.capture_include_ui = false;
        self.size = PhysicalSize::new(width, height);

        let frame = FrameTarget {
            slot: 0,
            image_index: 0,
            command,
            color_view: target_view,
            color_image: target_image,
            extent,
            offset: vk::Offset2D::default(),
            format: gpu.swapchain_format(),
        };
        let mut rendered_dims = (width, height);
        let record_result = (|| -> Result<(), String> {
            self.render_into(&frame)
                .map_err(|error| format!("could not render the agent snapshot: {error:?}"))?;
            let renderer = self
                .frame_renderer
                .as_ref()
                .ok_or_else(|| "the agent snapshot renderer is missing".to_string())?;
            let dims = renderer
                .record_presented_readback(command, &readback)
                .map_err(|error| format!("could not read the agent snapshot: {error}"))?;
            rendered_dims = dims;
            Ok(())
        })();

        self.restore_offscreen_state(saved);
        let snapshot_renderer = self
            .frame_renderer
            .take()
            .expect("snapshot renderer was installed");
        self.frame_renderer = main_renderer;
        self.agent_snapshot_renderer = Some(snapshot_renderer);

        if let Err(error) = record_result {
            if let Some(work) = self.agent_snapshot.work.as_ref() {
                work.abort();
            }
            self.agent_snapshot.readback = Some(readback);
            return Err(error);
        }
        let submit_result = self
            .agent_snapshot
            .work
            .as_ref()
            .ok_or_else(|| "the agent snapshot stream is missing".to_string())
            .and_then(|work| {
                work.submit()
                    .map_err(|error| format!("could not submit the agent snapshot: {error}"))
            });
        match submit_result {
            Ok(()) => {
                self.agent_snapshot.job = Some(AgentSnapshotJob {
                    path: path.to_string(),
                    width: rendered_dims.0,
                    height: rendered_dims.1,
                    readback,
                });
                Ok(())
            }
            Err(error) => {
                self.agent_snapshot.readback = Some(readback);
                Err(error)
            }
        }
    }

    /// Advances a pending agent-camera screenshot without blocking. Returns the
    /// finished PNG result once the GPU fence signaled and the worker wrote it.
    pub fn poll_agent_camera_png(&mut self) -> Option<AgentCameraPng> {
        if self.agent_snapshot.job.is_some() {
            let signaled = self
                .agent_snapshot
                .work
                .as_ref()
                .is_some_and(|work| work.poll());
            if !signaled {
                return None;
            }
            let job = self
                .agent_snapshot
                .job
                .take()
                .expect("agent snapshot job was checked");
            let path = job.path.clone();
            let worker_path = job.path.clone();
            let (sender, receiver) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("agent-snapshot-png".into())
                .spawn(move || {
                    let result =
                        encode_snapshot_png(&job.path, job.width, job.height, &job.readback);
                    let _ = sender.send(AgentSnapshotPngDone {
                        readback: job.readback,
                        path: job.path,
                        result,
                    });
                });
            match spawned {
                Ok(_) => {
                    self.agent_snapshot.png = Some(AgentSnapshotPng {
                        path: worker_path,
                        receiver,
                    });
                    return None;
                }
                Err(error) => {
                    return Some((
                        path,
                        Err(format!(
                            "could not start the agent screenshot encoder: {error}"
                        )),
                    ));
                }
            }
        }

        let received = self.agent_snapshot.png.as_ref()?.receiver.try_recv();
        match received {
            Ok(done) => {
                self.agent_snapshot.png = None;
                self.agent_snapshot.readback = Some(done.readback);
                Some((done.path, done.result))
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                let path = self
                    .agent_snapshot
                    .png
                    .take()
                    .map(|png| png.path)
                    .unwrap_or_default();
                Some((
                    path,
                    Err("the agent screenshot encoder stopped unexpectedly".to_string()),
                ))
            }
        }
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
