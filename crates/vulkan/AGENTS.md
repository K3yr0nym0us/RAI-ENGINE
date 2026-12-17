# AGENTS.md — `rai-engine-vulkan` (`crates/vulkan/`)

## Role
- Raw Ash/Vulkan shared layer: instance/device, surface and swapchain, `SharedGpu`, `GpuBuffer`/`GpuImage`, memory and barriers.
- Consumed by both engines, the editor and the launcher.

## Rules
- Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL or fallback.
- One `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- `unsafe` only for justified Vulkan FFI; keep object lifetimes and destruction order explicit and document invariants. No safe fn/`Drop` may hide a precondition that lets safe code cause UB.
- **Deferred retirement:** `GpuBuffer`/`GpuImage` `Drop` only enqueues handles in the `SharedGpu` retirement queue (`gpu/retire.rs`); never add direct `destroy_buffer`/`destroy_image` or allocator frees for handles possibly referenced by in-flight command buffers. Use retirement/idle paths and flush before device teardown (`GpuInner::drop`).
- **Raw handles:** pipelines, descriptor sets, acceleration structures, swapchain/surface and command pools still require explicit lifetime/sync. `Accel::Drop` waits idle; destroy only after safe wait/retirement. `begin_frame`/present users must preserve `note_frame_submitted`/`note_frame_boundary` bookkeeping.
- **Frames in flight:** `FRAMES_IN_FLIGHT = 2`; `begin_frame` waits only the current slot's fence. Per-frame mutated GPU buffers/descriptors must be per-slot; never rewrite all slots' descriptor sets while another frame/thumbnail is pending (use `device_wait_idle` on rare transitions or per-slot rebind). `RAI_VK_SYNC_FRAMES=1` is diagnostic only, never a fix.
- **Host memory:** CPU writes to shared mapped memory (dynamic meshes, gizmo/HUD/texture arrays, skinned pose, RT buffers) need explicit sync or per-slot buffers; rare target/RT/SSR/MSAA/descriptor/tier transitions wait idle.
- **Bounded resources:** no unbounded GPU maps/caches; release via stable slots and clean on scene reset/unbind (skinned/static meshes, BLAS cache eviction 120 RT frames/geometry identity, gbuffer pipe cache prune, thumbnail sets).
- **Window lifetime:** `window: Arc<Window>` must be the LAST field in GPU-owning structs (`State` 3D/2D, `EditorWindow`, `LauncherWindow`, `ModalWindow`) so the native window outlives surface/swapchain/device drops.
- Quality: `cargo check -p rai-engine-vulkan` / `cargo clippy -p rai-engine-vulkan --all-targets -- -D warnings`; targeted tests for pure logic (e.g. `RetirementQueue`) and debug validation layer when runnable.
