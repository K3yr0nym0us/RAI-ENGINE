# AGENTS.md — `rai-plugin-host` (`crates/plugin-host/`)

## Role
- Host side of the plugin system: state, install/uninstall, descriptor validation, dynamic loading and worldgen capability access.
- Used by the editor (install UI) and by `rai-engine-3d` (loading the installed library).

## Rules
- Plugins are untrusted native libraries: validate the descriptor, API version, worldgen ABI and archive paths before use.
- Keep the library alive while any handle or function pointer is in use; join/quiesce workers before `world_free`/unload, and never unload under a stuck FFI call even if UI blocks.
- No unwinding across `extern "C"` (`catch_unwind`); plugin callbacks are synchronous during the call; free outputs exactly once via guard; `PluginStr` bounded/copied immediately.
- No safe fn/`Drop` may hide a precondition that lets safe code cause UB; validate untrusted FFI before raw slices (non-null/aligned pointers, checked arithmetic, sane caps) and document invariants.
- Tests use `startup_config::configure_scoped` + mutex, never process env mutation.
- `install_archive` expects an already verified ZIP; `install_release` owns download + SHA-256 verification.
- `state.json` stays compatible with the editor's existing `installed`/`enabled`/`preferences` shape.
- Quality: `cargo check -p rai-plugin-host` / `cargo clippy -p rai-plugin-host --all-targets -- -D warnings`.
