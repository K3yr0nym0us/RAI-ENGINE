# AGENTS.md — `rer-plugin-host` (`crates/plugin-host/`)

## Role
- Host side of the plugin system: state, install/uninstall, descriptor validation, dynamic loading and worldgen capability access.
- Used by the editor (install UI) and by `rer-engine-3d` (loading the installed library).

## Rules
- Plugins are untrusted native libraries: validate the descriptor, API version, worldgen ABI and archive paths before use.
- Keep the library alive while any handle or function pointer is in use.
- `install_archive` expects an already verified ZIP; `install_release` owns download + SHA-256 verification.
- `state.json` stays compatible with the editor's existing `installed`/`enabled`/`preferences` shape.
- Quality: `cargo check -p rer-plugin-host` / `cargo clippy -p rer-plugin-host --all-targets -- -D warnings`.
