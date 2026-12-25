# AGENTS.md — 2D Engine (`crates/engine-2d/src/engine2d/`)

Package `rai-engine-2d`. Contract details: `ARCHITECTURE.md` in this folder.

- Independent 2D runtime: **no shared game runtime with 3D**, no coupling to `engine3d/`.
- Areas: `engine/` (runtime), `vulkan/` (render), `config_2d/` + `config_compat/` (config, compatibility), `assets/`.
- 2D coordinates, camera, physics and spatial conventions are resolved in Rust.
- GPU changes: read `crates/vulkan/AGENTS.md` first.
