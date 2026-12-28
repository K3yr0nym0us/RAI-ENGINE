//! Externally synchronized access to the device queue.
//!
//! The engine loader thread and the main thread share one `VkQueue`. Submits, presents and
//! `vkDeviceWaitIdle` (which implicitly uses every queue) all require the queue mutex.

use ash::prelude::VkResult;
use ash::vk;

use super::{GpuInner, SharedGpu};

impl GpuInner {
    /// `vkDeviceWaitIdle` under the queue lock. Must not be called while holding it.
    pub(super) fn wait_idle(&self) -> VkResult<()> {
        let _queue = self.lock_queue();
        // SAFETY: the device is alive as long as `self`, and the only queue is locked.
        unsafe { self.device.device_wait_idle() }
    }
}

impl SharedGpu {
    /// Waits for the device to be idle without racing submits from other threads.
    pub fn wait_idle(&self) -> VkResult<()> {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("gpu/wait_idle");
        self.inner.wait_idle()
    }

    /// `vkQueueSubmit` under the queue lock.
    ///
    /// # Safety
    /// Command buffers, semaphores and `fence` must be valid handles of this device, in the
    /// state required by `vkQueueSubmit`.
    pub unsafe fn submit(&self, submits: &[vk::SubmitInfo<'_>], fence: vk::Fence) -> VkResult<()> {
        let queue = self.inner.lock_queue();
        // SAFETY: handle validity is the caller's contract; the queue is locked.
        unsafe { self.inner.device.queue_submit(*queue, submits, fence) }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// Calls that need the queue lock and the only files allowed to make them.
    const GUARDED: &[(&str, &[&str])] = &[
        ("device_wait_idle(", &["crates/vulkan/src/gpu/queue.rs"]),
        ("queue_wait_idle(", &[]),
        (
            "queue_submit(",
            &[
                "crates/vulkan/src/gpu/queue.rs",
                "crates/vulkan/src/gpu/frame_driver.rs",
                "crates/vulkan/src/gpu/memory/copy_blit.rs",
            ],
        ),
        ("queue_submit2(", &[]),
        ("queue_present(", &["crates/vulkan/src/gpu/frame_driver.rs"]),
        ("queue_bind_sparse(", &[]),
        // `egui-ash-renderer` submits and waits on the queue on its own.
        (".set_textures(", &[]),
    ];

    fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("readable source directory") {
            let path = entry.expect("readable directory entry").path();
            if path.is_dir() {
                rust_sources(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn queue_calls_only_happen_behind_the_queue_lock() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut sources = Vec::new();
        for dir in ["apps", "crates", "plugins"] {
            rust_sources(&root.join(dir), &mut sources);
        }
        let mut offenders = Vec::new();
        for path in sources {
            let relative = path
                .strip_prefix(&root)
                .expect("source under the workspace")
                .to_string_lossy()
                .replace('\\', "/");
            // This file names the calls in its own table.
            if relative == "crates/vulkan/src/gpu/queue.rs" {
                continue;
            }
            let source = std::fs::read(&path).expect("readable source file");
            let source = String::from_utf8_lossy(&source);
            for (call, allowed) in GUARDED {
                let found = source.lines().any(|line| {
                    let code = line.trim_start();
                    !code.starts_with("//") && code.contains(call)
                });
                if found && !allowed.contains(&relative.as_str()) {
                    offenders.push(format!("{relative}: {call}"));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "use SharedGpu::wait_idle/submit: {offenders:?}"
        );
    }
}
