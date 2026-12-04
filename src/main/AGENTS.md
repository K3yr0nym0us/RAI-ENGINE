# AGENTS.md — Rust Workspace (`src/main/`)

## Scope
- Mixed dir: top-level `*.ts` = Electron main process (see `src/AGENTS.md`); Rust workspace = `Cargo.toml`, `core/`, `engine/`, `worldgen/`, `rustfmt.toml`, `clippy.toml`.
- **`core/`**: shared infra (`SharedGpu`, IPC/protocol, utils). **`engine/`**: 2D/3D/editor crates/binaries. **`worldgen/`**: procedural generation.

## Rust Rules
- **Vulkan/Ash only**. Single `VkInstance`/`VkDevice`/swapchain per window (`SharedGpu::new`).
- `unsafe` only when necessary and justified (sync/barriers/lifetimes).
- No `wgpu`, OpenGL, DX12, WebGL, fallback, or dynamic backend.
- GLSL shaders in `engine/shaders/` (`2d/`, `raster/`, `rt/`, `bvh/`), compiled to SPIR-V via `glslc`; verify pipeline/build when changed.
- Rhai `engine.*` API: check `docs/yaml/scripting/RHAI_API.yaml` before exposing new functions.
- Rust changes never add types to `src/shared-types/`.

## Rust Quality (required before finishing)
After any Rust change in the affected area, always run `cargo fmt` first, then the relevant checks/tests. Do not skip fmt.

```bash
cargo fmt --manifest-path src/main/Cargo.toml --all
cargo fmt --manifest-path src/main/Cargo.toml --all -- --check
cargo check --manifest-path src/main/Cargo.toml --workspace --all-targets
cargo clippy --manifest-path src/main/Cargo.toml --workspace --all-targets --all-features -- -D warnings
cargo test --manifest-path src/main/Cargo.toml --workspace --all-features
cargo audit --file src/main/Cargo.lock
```
Or from repo root: `yarn rust:fmt:fix && yarn rust:fmt` then `yarn quality:rust` / `yarn quality`. No unjustified `#[allow(...)]`; no ignored warnings; no weakened config.
