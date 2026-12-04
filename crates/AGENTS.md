# AGENTS.md — Rust Workspace (`./`)

## Scope
- Rust workspace: `crates/` (libraries), `apps/` (binaries), `plugins/` (modular crates), `rustfmt.toml`, `clippy.toml`.
- **`crates/core`**: shared types, IPC, i18n, text shaping and utilities. **`crates/vulkan`**: Ash/Vulkan context, `SharedGpu`, swapchain and GPU memory. **`crates/ui`**: egui theme, widgets and texture upload. **`crates/plugin-api`**: stable plugin ABI and catalog. **`crates/plugin-host`**: plugin state, install, loading and worldgen capability. **`crates/engine-2d`** / **`crates/engine-3d`**: independent runtimes. **`apps/editor`**: egui editor and its binary. **`apps/launcher`**: native main app (`rer_engine_launcher`). **`plugins/worldgen`**: first installable plugin.

## Launcher crate
- `rer-launcher` is the application entry point: winit + egui + Vulkan/Ash, plus Velopack.
- `VelopackApp::build().run()` is the first statement of `main()` (before winit, Ash or egui).
- It spawns `rer_engine_editor` directly (`std::process::Command`) with the project selection, hides its window and returns when the editor exits.
- It does not link the engines or add game logic. Reuse `rer-engine-core`; the editor design lives in its own crate.
- Update source: public GitHub Releases configured in `apps/launcher/src/updater.rs` (`GITHUB_REPO`); checks/downloads run on a background thread and never block the render loop.

## Rust Rules
- **Target separation (required):** debug builds use `target-debug` (default in `.cargo/config.toml`), release uses `target-release`, and checks/tests/CI use `target-ci`. Never compile into `target`.
- **Vulkan/Ash only**. Single `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- `unsafe` only when necessary and justified (sync/barriers/lifetimes).
- No `wgpu`, OpenGL, DX12, WebGL, fallback, or dynamic backend.
- GLSL shaders in `shaders/` (`2d/`, `raster/`, `rt/`, `bvh/`), compiled to SPIR-V via `glslc`; verify pipeline/build when changed.
- Rhai `engine.*` API: check `docs/yaml/scripting/RHAI_API.yaml` before exposing new functions.

## Rust Quality (required before finishing)
After any Rust change in the affected area, always run `cargo fmt` first, then the relevant checks/tests. Do not skip fmt.

```bash
cargo fmt --manifest-path Cargo.toml --all
cargo fmt --manifest-path Cargo.toml --all -- --check
cargo check --manifest-path Cargo.toml --workspace --all-targets
cargo clippy --manifest-path Cargo.toml --workspace --all-targets --all-features -- -D warnings
cargo test --manifest-path Cargo.toml --workspace --all-features
cargo audit --file Cargo.lock
```
For the shipped binaries (2D / 3D / editor / launcher / worldgen): `bash scripts/rust-feature-suite.sh`.
No unjustified `#[allow(...)]`; no ignored warnings; no weakened config.
