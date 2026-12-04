# AGENTS.md — `rer-plugin-api` (`crates/plugin-api/`)

## Role
- Stable C ABI shared by the host and dynamically loaded plugins.
- Contains the generic plugin descriptor, capability bits, status codes and the `worldgen` capability table.
- No engine dependency, no `String`/`Vec` across the boundary, no Rust trait objects.

## Rules
- Every layout/function-pointer change bumps `PLUGIN_API_VERSION` or `WORLDGEN_ABI_VERSION`.
- Keep types `#[repr(C)]` and pointers opaque; the plugin owns handles and buffers.
- Do not put host-only state (downloads, paths, UI catalog logic) here beyond the UI catalog.
- Quality: `cargo check -p rer-plugin-api` / `cargo clippy -p rer-plugin-api --all-targets -- -D warnings`.
