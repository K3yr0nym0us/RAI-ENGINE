# AGENTS.md — `rai-plugin-host` (`crates/plugin-host/`)

FFI and library-lifetime rules: root `AGENTS.md` §3.

- State, install/uninstall, descriptor validation, dynamic loading and capability access. Used by the editor and `rai-engine-3d`.
- Plugins are untrusted native libraries: validate descriptor, API version, ABI version and archive paths before use.
- Never unload a library under a stuck FFI call, even if the UI blocks.
- `install_archive` expects an already verified ZIP; `install_release` owns download + SHA-256 verification.
- `state.json` stays compatible with the editor's `installed`/`enabled`/`preferences` shape.
