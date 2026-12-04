# AGENTS.md — `rer-engine-core` (`src/main/core/`)

## Role
- Shared infra for `rer_engine_2d`, `rer_engine_3d`, `rer_engine_editor`: `SharedGpu`, `EngineGpuProfile`, swapchain, IPC/protocol, utils.
- Not built standalone; consumed by dependent crates/binaries.

## Rules
- **Vulkan/Ash only**. Single `VkInstance`/`VkDevice`/swapchain per window via `SharedGpu::new(window, options)`.
- No new `unsafe` without justification (sync/barriers/lifetimes).
- No 2D/3D game-specific logic here; only genuinely shared code.
- Before changing public APIs, use `codegraph` to trace usages in `engine/`, `worldgen/`, binaries.
- Quality: `cargo check --manifest-path src/main/Cargo.toml -p rer-engine-core` / `cargo clippy --manifest-path src/main/Cargo.toml -p rer-engine-core --all-targets -- -D warnings` from repo root.
