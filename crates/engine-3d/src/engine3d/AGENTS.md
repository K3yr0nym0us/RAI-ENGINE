# AGENTS.md — 3D Engine (`crates/engine-3d/src/engine3d/`)

## Contract
- Independent 3D runtime. **No shared game runtime with 2D.**
- No coupling to `engine2d/` or 2D-specific logic.

## Areas
- `engine/`: 3D runtime/logic.
- `vulkan/`: 3D Vulkan render/path.
- `ipc/`: 3D-specific IPC/commands.
- `particles/`: 3D particle system.
- `config_3d/` + `config_compat/`: config and compatibility.
- `assets/`: 3D asset handling.

## Rules
- 3D coordinates, camera, physics, spatial conventions resolved in Rust.
- Reuse `rai-engine-core`/shared infra only when genuinely shared.
- Use `codegraph` before editing to locate definitions and dependencies.
- Verify with `cargo check --manifest-path Cargo.toml -p rai-engine-3d` or the clippy equivalent.
