//! Reusable auxiliary GPU stream for work that must not block the frame loop.
//!
//! One command buffer and one fence are reused across submissions. The stream
//! is registered with the retirement queue as a secondary frame stream so any
//! shared resource dropped while the work is in flight stays alive until the
//! fence signals.

use ash::vk;

use super::retire::{FrameStreamId, destroy_retired_resources};
use super::{FRAMES_IN_FLIGHT, SharedGpu};
use crate::error::{VulkanError, vk_error};

pub struct WorkStream {
    gpu: SharedGpu,
    stream: FrameStreamId,
    fence: vk::Fence,
    command: vk::CommandBuffer,
    pool: vk::CommandPool,
}

impl WorkStream {
    pub fn new(gpu: &SharedGpu, name: &str) -> Result<Self, VulkanError> {
        let device = gpu.device();
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(gpu.queue_family_index())
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
        }
        .map_err(|error| vk_error(&format!("crear el command pool de {name}"), error))?;
        let command = match unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
        } {
            Ok(mut buffers) => buffers.remove(0),
            Err(error) => {
                unsafe { device.destroy_command_pool(pool, None) };
                return Err(vk_error(
                    &format!("reservar el command buffer de {name}"),
                    error,
                ));
            }
        };
        let fence = match unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) } {
            Ok(fence) => fence,
            Err(error) => {
                unsafe { device.destroy_command_pool(pool, None) };
                return Err(vk_error(&format!("crear el fence de {name}"), error));
            }
        };
        let mut fences = [vk::Fence::null(); FRAMES_IN_FLIGHT];
        fences[0] = fence;
        let stream = gpu.register_frame_stream(fences);
        Ok(Self {
            gpu: gpu.clone(),
            stream,
            fence,
            command,
            pool,
        })
    }

    /// Resets the fence and command buffer and starts a new one-shot recording.
    /// Call only after the previous submission has been observed complete.
    pub fn begin(&self) -> Result<vk::CommandBuffer, VulkanError> {
        let device = self.gpu.device();
        // SAFETY: the fence and command buffer belong to this stream and the
        // previous submission completed (caller polls `poll` before `begin`).
        unsafe {
            device
                .reset_fences(std::slice::from_ref(&self.fence))
                .map_err(|error| vk_error("reiniciar el fence del trabajo auxiliar", error))?;
            device
                .reset_command_buffer(self.command, vk::CommandBufferResetFlags::empty())
                .map_err(|error| vk_error("reiniciar el command buffer auxiliar", error))?;
            device
                .begin_command_buffer(
                    self.command,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|error| vk_error("abrir el command buffer auxiliar", error))?;
        }
        // Mark before recording so resources dropped while the command buffer is
        // being recorded also wait for this stream (cleared by `abort` or submit failure).
        self.gpu.inner.note_frame_submitted(self.stream, 0);
        Ok(self.command)
    }

    /// Ends the current recording and submits it with this stream's fence.
    pub fn submit(&self) -> Result<(), VulkanError> {
        let device = self.gpu.device();
        // SAFETY: the command buffer was opened by `begin` on this stream.
        if let Err(error) = unsafe { device.end_command_buffer(self.command) } {
            self.gpu.inner.note_frame_submit_failed(self.stream, 0);
            return Err(vk_error("cerrar el command buffer auxiliar", error));
        }
        let commands = [self.command];
        let submits = [vk::SubmitInfo::default().command_buffers(&commands)];
        let result = unsafe { self.gpu.submit(&submits, self.fence) };
        if result.is_err() {
            self.gpu.inner.note_frame_submit_failed(self.stream, 0);
        }
        result.map_err(|error| vk_error("enviar el trabajo auxiliar a la cola", error))
    }

    /// Clears the in-flight mark for a recording that will not be submitted.
    pub fn abort(&self) {
        self.gpu.inner.note_frame_submit_failed(self.stream, 0);
    }

    /// Non-blocking completion poll. Returns true once the fence signals and
    /// advances the retirement stream.
    pub fn poll(&self) -> bool {
        // SAFETY: the fence is owned by this stream and valid until Drop.
        let signaled = unsafe { self.gpu.device().get_fence_status(self.fence) } == Ok(true);
        if !signaled {
            return false;
        }
        let ready = {
            let mut retire = self
                .gpu
                .inner
                .retire
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            retire.note_frame_boundary_if_in_flight(self.stream, 0);
            retire.take_ready()
        };
        destroy_retired_resources(&self.gpu.inner.device, &self.gpu.inner.allocator, ready);
        true
    }
}

impl Drop for WorkStream {
    fn drop(&mut self) {
        let device = self.gpu.device();
        let _ = self.gpu.wait_idle();
        self.gpu.flush_retired_after_idle();
        self.gpu.unregister_frame_stream(self.stream);
        // SAFETY: the device is idle (or teardown is failing), no submission
        // references these handles and the stream is no longer registered.
        unsafe {
            device.destroy_command_pool(self.pool, None);
            device.destroy_fence(self.fence, None);
        }
    }
}
