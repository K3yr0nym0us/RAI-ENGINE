# AGENTS.md — 2D Engine (`src/main/engine/src/engine2d/`)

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
- Reuse `rer-engine-core`/shared infra only when genuinely shared.
- Use `codegraph` before editing to locate structs/traits/functions and blast radius.
- Verify with `cargo check --manifest-path src/main/Cargo.toml -p rer-engine --no-default-features --features engine2d` or the clippy equivalent.
