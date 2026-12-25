# AGENTS.md — 3D crate (`crates/engine-3d/`)

- `rai-engine-3d`: 3D runtime, renderer and standalone `rai_engine_3d` binary. The editor hosts it in-process on `SharedGpu`.
- No shared game runtime with `crates/engine-2d`; only genuine extractions go to `crates/core`.
- No external world renderer or overlay: no Win32/X11/Wayland overlay windows, Three.js, Babylon or React Three Fiber.
- Source rules: `src/engine3d/AGENTS.md`. Contracts: `ARCHITECTURE.md` (use its section index).
- GPU changes: read `crates/vulkan/AGENTS.md` first.
