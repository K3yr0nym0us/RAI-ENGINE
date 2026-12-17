# AGENTS.md — `rai-plugin-api` (`crates/plugin-api/`)

## Role
- Stable C ABI shared by the host and dynamically loaded plugins.
- Contains the generic plugin descriptor, capability bits, status codes and the `worldgen` capability table.
- No engine dependency, no `String`/`Vec` across the boundary, no Rust trait objects.

## Rules
- Every layout/function-pointer change bumps `PLUGIN_API_VERSION` or `WORLDGEN_ABI_VERSION`.
- Keep types `#[repr(C)]` and pointers opaque; the plugin owns handles and buffers.
- **FFI soundness:** document `# Safety` preconditions; validate untrusted pointers/arithmetic/caps before raw slices; no unwinding across `extern "C"` (`catch_unwind`); plugin callbacks are synchronous during the call. Free outputs exactly once via guard; `PluginStr` bounded/copied immediately.
- Do not put host-only state (downloads, paths, UI catalog logic) here beyond the UI catalog.
- Quality: `cargo check -p rai-plugin-api` / `cargo clippy -p rai-plugin-api --all-targets -- -D warnings`.
