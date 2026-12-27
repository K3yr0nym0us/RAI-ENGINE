# AGENTS.md — `rai-engine-vulkan` (`crates/vulkan/`)

Owner of the GPU lifetime/sync rules for the whole repo (engines, editor, launcher consume it).

## Scope
- Raw Ash layer: instance/device, surface, swapchain, `SharedGpu`, `GpuBuffer`/`GpuImage`, memory and barriers.
- One `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- Keep object lifetimes and destruction order explicit and documented.

## Lifetime and sync rules
- **Queue access:** `vkQueueSubmit`/`vkQueuePresentKHR`/`vkDeviceWaitIdle` need the queue externally synchronized (the loader thread and the main thread share it). Use `SharedGpu::wait_idle`/`submit`; never call them on the raw device (`gpu/queue.rs` has a source test). Do not call either while holding the queue lock.
- **Deferred retirement:** `GpuBuffer`/`GpuImage` `Drop` only enqueues handles (`src/gpu/retire.rs`). Never add direct `destroy_buffer`/`destroy_image` or allocator frees for handles possibly in flight. Flush before device teardown (`GpuInner::drop`).
- **Retirement readiness:** completion is tracked per slot. The main stream waits for every slot; a secondary stream slot also counts when not in flight, and idle secondary streams are fence-polled. Unregister a stream before destroying its fences.
- `begin_frame`/present users must preserve `note_frame_submitted`/`note_frame_boundary` bookkeeping.
- **Raw handles** (pipelines, descriptor sets, acceleration structures, swapchain/surface, command pools) need explicit wait/retirement. `Accel::Drop` waits idle.
- **Frames in flight** (`FRAMES_IN_FLIGHT = 2`): `begin_frame` waits only its slot's fence. Mutated per-frame buffers/descriptors are per-slot; never rewrite all slots' descriptor sets while another frame/thumbnail is pending.
- **Shared mapped memory** (dynamic meshes, gizmo/HUD/texture arrays, skinned pose, RT buffers): explicit sync or per-slot buffers.
- **Rare transitions** (target/RT/SSR/MSAA/descriptor/tier): `device_wait_idle` or per-slot rebind.
- **Bounded resources:** no unbounded GPU maps/caches; stable slots, released on scene reset/unbind (skinned/static meshes, BLAS cache eviction after 120 RT frames + geometry identity, gbuffer pipe cache prune, thumbnail sets).
- `window: Arc<Window>` is the LAST field (`State` 3D/2D, `EditorWindow`, `LauncherWindow`, `ModalWindow`) so the window outlives surface/swapchain/device.
- `RAI_VK_SYNC_FRAMES=1` is diagnostic only, never a fix.
