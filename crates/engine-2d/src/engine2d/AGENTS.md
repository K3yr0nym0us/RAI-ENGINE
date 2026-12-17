# AGENTS.md — 2D Engine (`crates/engine-2d/src/engine2d/`)

## Contract
- Independent 2D runtime. **No shared game runtime with 3D.**
- No coupling to `engine3d/` or 3D-specific logic.

## Areas
- `engine/`: 2D runtime/logic.
- `vulkan/`: 2D Vulkan render/path.
- `config_2d/` + `config_compat/`: config and format compatibility.
- `assets/`: 2D asset handling.

## Rules
- 2D coordinates, camera, physics, spatial conventions resolved in Rust.
- Reuse `rai-engine-core`/shared infra only when genuinely shared.
- Use `codegraph` before editing to locate structs/traits/functions and blast radius.
- Verify with `cargo check --manifest-path Cargo.toml -p rai-engine-2d` or the clippy equivalent; targeted tests for pure lifetime/FFI helpers, debug validation layer when runnable, no `#[allow]` hiding warnings.
- **Vulkan/GPU:** `GpuBuffer`/`GpuImage` Drop is deferred via `SharedGpu` retirement; never direct-destroy handles in flight. `FRAMES_IN_FLIGHT = 2`: per-frame buffers/descriptors per-slot, CPU writes to shared mapped memory synchronized, rare transitions wait idle; keep caches bounded; `State.window: Arc<Window>` stays the LAST field.
- **Unsafe/inputs:** no safe fn/`Drop` may hide a precondition that enables UB; document `unsafe` invariants; validate untrusted assets/scripts (keep `.raiasset` LZ4 64 MiB cap, image limits, Rhai limits); no `unwrap`/`expect` on recoverable input/GPU-allocation paths.
- **Startup config:** never call `std::env::set_var`/`remove_var` at runtime; use `rai_engine_core::startup_config` (legacy env read-only); tests use `configure_scoped` + mutex.
