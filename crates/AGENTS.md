# AGENTS.md — Library crates (`crates/`)

Global rules and the crate map are in the root `AGENTS.md`.

- Libraries live in `crates/`, binaries in `apps/`, installable plugins in `plugins/`. Workspace config: `rustfmt.toml`, `clippy.toml`.
- New shared code goes to `core` only if genuinely shared by several consumers.
- Rhai `engine.*` API: check `docs/yaml/scripting/RHAI_API.yaml` before exposing new functions.
- Shader changes (`shaders/`): verify pipeline and build (full gate).
