# AGENTS.md — Engine Crate (`crates/engine-3d/`)

## Role
- `rai-engine-3d` library: 3D runtime, renderer and standalone `rai_engine_3d` binary.
- The editor hosts it **in-process** on `SharedGpu`; shared text/i18n live in `crates/core`.

## 2D/3D Separation
- 3D lives here; 2D lives in `crates/engine-2d`. They share **no game runtime**. Do not move game logic between them except genuine extraction to `rai-engine-core`.
- Real shared code goes in `crates/core/`.

## Rules
- **Engine-first:** transforms, physics, cameras, entities, scenes, HUD, scripting, render resolved in Rust.
- **Vulkan/Ash only**. No `wgpu`, OpenGL, DX12, WebGL, fallback, or automatic backend selection.
- **No external world renderer/overlay:** no Win32/X11/Wayland overlay windows, Three.js, Babylon, React Three Fiber.
- **No TS mirror:** there is no TypeScript shell; all state and types live in Rust.
- GLSL shaders in `shaders/` (`2d/`, `raster/`, `rt/`, `bvh/`), compiled to SPIR-V via `glslc`.
- Use `codegraph` before reading; edit by ranges. Quality: `cargo check --manifest-path Cargo.toml -p rai-engine-3d` / `cargo clippy --manifest-path Cargo.toml -p rai-engine-3d --all-targets -- -D warnings`; targeted tests for FFI/Vulkan lifetime pure helpers, debug validation layer when runnable.
- **GPU lifetimes/sync:** `GpuBuffer`/`GpuImage` retire via `SharedGpu` (no direct in-flight `destroy_*`); `Accel::Drop`/raw handles wait idle/retire before destroy; `FRAMES_IN_FLIGHT = 2` needs per-slot buffers/descriptors, explicit sync for shared mapped writes, idle waits on rare target/RT/SSR/MSAA/descriptor/tier transitions; bounded caches release cleanly on scene reset/unbind (`blas_cache` max age 120 RT frames + geometry identity). `State.window: Arc<Window>` stays last field.
- **FFI/inputs:** worldgen workers must join/quiesce before `world_free`/unload; keep plugin DLL loaded while handles/fn pointers/workers exist; plugin callbacks synchronous; `catch_unwind` at FFI boundaries; outputs freed once via guard; `PluginStr` bounded/copied immediately. Reuse `assets::image_decode` limits (16,384 px side, 512 MiB) for new image decoders; `.raiasset` LZ4 cap 64 MiB and Rhai limits remain; no `unwrap`/`expect` on recoverable input/GPU-allocation paths.
- **Startup config:** no runtime `std::env::set_var`/`remove_var`; read via `rai_engine_core::startup_config` (legacy env read-only); tests use `configure_scoped` + mutex.
