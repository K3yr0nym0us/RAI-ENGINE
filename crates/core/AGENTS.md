# AGENTS.md — `rai-engine-core` (`crates/core/`)

## Role
- Shared infra for the engines and editor: IPC/protocol, i18n catalogs and runtime, text shaping, player UI and utilities.
- Not built standalone; consumed by dependent crates/binaries.

## Rules
- No Vulkan/GPU code here: `SharedGpu` lives in `crates/vulkan`.
- No new `unsafe` without justification (sync/barriers/lifetimes).
- No 2D/3D game-specific logic here; only genuinely shared code.
- Before changing public APIs, use `codegraph` to trace usages in `crates/engine-2d`, `crates/engine-3d`, `apps/` and `plugins/`.
- Quality: `cargo check --manifest-path Cargo.toml -p rai-engine-core` / `cargo clippy --manifest-path Cargo.toml -p rai-engine-core --all-targets -- -D warnings` from repo root.
