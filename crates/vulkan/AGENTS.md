# AGENTS.md — `rai-engine-vulkan` (`crates/vulkan/`)

## Role
- Raw Ash/Vulkan shared layer: instance/device, surface and swapchain, `SharedGpu`, `GpuBuffer`/`GpuImage`, memory and barriers.
- Consumed by both engines, the editor and the launcher.

## Rules
- Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL or fallback.
- One `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- `unsafe` only for justified Vulkan FFI; keep object lifetimes and destruction order explicit.
- Quality: `cargo check -p rai-engine-vulkan` / `cargo clippy -p rai-engine-vulkan --all-targets -- -D warnings`.
