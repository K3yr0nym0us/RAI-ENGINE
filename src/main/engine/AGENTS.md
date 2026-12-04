# AGENTS.md — Engine Crate (`src/main/engine/`)

## Role
- Main Rust crate: hosts `rer_engine_2d`, `rer_engine_3d`, `rer_engine_editor`, scripting, IPC, player UI, assets, i18n, text.
- `rer_engine_editor` hosts 2D/3D **in-process** on `SharedGpu` (Ash/Vulkan). Standalone 2D/3D binaries are debug-only.

## 2D/3D Separation
- `src/engine2d/` and `src/engine3d/` share **no game runtime**. Do not move game logic between them except genuine extraction to `rer-engine-core`.
- Real shared code goes in `src/main/core/`.

## Rules
- **Engine-first:** transforms, physics, cameras, entities, scenes, HUD, scripting, render resolved in Rust.
- **Vulkan/Ash only**. No `wgpu`, OpenGL, DX12, WebGL, fallback, or automatic backend selection.
- **No external world renderer/overlay:** no Win32/X11/Wayland overlay windows, Three.js, Babylon, React Three Fiber.
- **No TS mirror:** there is no TypeScript shell; all state and types live in Rust.
- GLSL shaders in `engine/shaders/` (`2d/`, `raster/`, `rt/`, `bvh/`), compiled to SPIR-V via `glslc`.
- Use `codegraph` before reading; edit by ranges. Quality: `cargo check --manifest-path src/main/Cargo.toml -p rer-engine` / `cargo clippy --manifest-path src/main/Cargo.toml -p rer-engine --all-targets -- -D warnings`.
