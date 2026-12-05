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
- Use `codegraph` before reading; edit by ranges. Quality: `cargo check --manifest-path Cargo.toml -p rai-engine-3d` / `cargo clippy --manifest-path Cargo.toml -p rai-engine-3d --all-targets -- -D warnings`.
