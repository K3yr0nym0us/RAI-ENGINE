# AGENTS.md — Rust Workspace (`./`)

## Scope
- Rust workspace: `crates/` (libraries), `apps/` (binaries), `plugins/` (modular crates), `rustfmt.toml`, `clippy.toml`.
- **`crates/core`**: shared types, IPC, i18n, text shaping and utilities. **`crates/vulkan`**: Ash/Vulkan context, `SharedGpu`, swapchain and GPU memory. **`crates/ui`**: egui theme, widgets, UI catalogs and texture upload. **`crates/plugin-api`**: stable plugin ABI and catalog. **`crates/plugin-host`**: plugin state, install and dynamic loading. **`crates/engine-2d`** / **`crates/engine-3d`**: independent runtimes. **`apps/editor`**: egui editor and its binary. **`apps/launcher`**: native main app (`rai_engine_launcher`). **`plugins/worldgen`**: first installable plugin.

## Launcher crate
- `rai-launcher` is the application entry point: winit + egui + Vulkan/Ash, plus Velopack.
- `VelopackApp::build().run()` is the first statement of `main()` (before winit, Ash or egui).
- It spawns `rai_engine_editor` directly (`std::process::Command`) with the project selection, hides its window and returns when the editor exits.
- It does not link the engines or add game logic. Reuse `rai-engine-core`; the editor design lives in its own crate.
- Update source: public GitHub Releases configured in `apps/launcher/src/updater.rs` (`GITHUB_REPO`); checks/downloads run on a background thread and never block the render loop.

## Rust Rules
- **Target separation (required):** debug builds use `target-debug` (default in `.cargo/config.toml`), release uses `target-release`, and checks/tests/CI use `target-ci`. Never compile into `target`.
- **Vulkan/Ash only**. Single `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- `unsafe` only when necessary and justified (sync/barriers/lifetimes).
- No `wgpu`, OpenGL, DX12, WebGL, fallback, or dynamic backend.
- GLSL shaders in `shaders/` (`2d/`, `raster/`, `rt/`, `bvh/`), compiled to SPIR-V via `glslc`; verify pipeline/build when changed.
- Rhai `engine.*` API: check `docs/yaml/scripting/RHAI_API.yaml` before exposing new functions.

## Rust Quality (required before finishing)
After any Rust change in the affected area, always run `cargo fmt` first, then the checks/tests **of the crate(s) you touched**. Do not skip fmt.

```bash
cargo fmt --manifest-path Cargo.toml --all
cargo fmt --manifest-path Cargo.toml --all -- --check
cargo check --manifest-path Cargo.toml -p <crate> --all-targets
cargo clippy --manifest-path Cargo.toml -p <crate> --all-targets --all-features -- -D warnings
cargo test --manifest-path Cargo.toml -p <crate>
cargo audit --file Cargo.lock
```

A change in a shared crate (`rai-engine-core`, `rai-engine-vulkan`, `rai-plugin-api`) also covers the crates that depend on it.

**Full gate — large changes only:** `--workspace` check/clippy/test plus `bash scripts/rust-feature-suite.sh` (compiles the 2D / 3D / editor / launcher / worldgen binaries). Required when a change touches binaries, cargo features or the shader pipeline, and before packaging or a release. Never as the per-change loop: the suite takes long and blocks the work.
No unjustified `#[allow(...)]`; no ignored warnings; no weakened config.
