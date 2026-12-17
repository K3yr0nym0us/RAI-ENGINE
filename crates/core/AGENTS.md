# AGENTS.md — `rai-engine-core` (`crates/core/`)

## Role
- Shared infra for the engines and editor: IPC/protocol, i18n catalogs and runtime, text shaping, player UI and utilities.
- Not built standalone; consumed by dependent crates/binaries.

## Rules
- No Vulkan/GPU code here: `SharedGpu` lives in `crates/vulkan`.
- No new `unsafe` without justification (sync/barriers/lifetimes); document invariants and never let a safe fn/`Drop` hide a precondition that enables UB.
- **FFI:** validate untrusted pointers/arithmetic/caps before raw slices; keep libraries loaded while fn pointers/handles/workers exist; no unwinding across `extern "C"` (`catch_unwind`); outputs freed exactly once via guard. Plugin callbacks are synchronous during the call; `PluginStr` bounded/copied immediately.
- **Untrusted inputs:** `.raiasset` LZ4 uses `MAX_DECOMPRESSED_CHUNK_BYTES` (64 MiB) with validated prefix/ratio and `decompress_into`; checked offsets/sizes; images use `assets::image_decode` limits (16,384 px side, 512 MiB); keep Rhai limits; no `unwrap`/`expect` on recoverable untrusted-input paths.
- **Startup config:** never call `std::env::set_var`/`remove_var` at runtime; use `startup_config` (`configure`/`configure_scoped`, env fallback read-only legacy). Tests use `configure_scoped` + mutex.
- No 2D/3D game-specific logic here; only genuinely shared code.
- Before changing public APIs, use `codegraph` to trace usages in `crates/engine-2d`, `crates/engine-3d`, `apps/` and `plugins/`.
- Quality: `cargo check --manifest-path Cargo.toml -p rai-engine-core` / `cargo clippy --manifest-path Cargo.toml -p rai-engine-core --all-targets -- -D warnings` from repo root.
