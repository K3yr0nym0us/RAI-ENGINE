# AGENTS.md — `rai-plugin-api` (`crates/plugin-api/`)

FFI soundness rules: root `AGENTS.md` §3.

- Stable C ABI between host and plugins: descriptor, capability bits, status codes, capability tables (`worldgen`, …).
- No engine dependency, no `String`/`Vec` across the boundary, no Rust trait objects.
- Keep types `#[repr(C)]` and pointers opaque; the plugin owns its handles and buffers. Document `# Safety` preconditions.
- Every layout/function-pointer change bumps `PLUGIN_API_VERSION` or `WORLDGEN_ABI_VERSION`.
- No host-only state (downloads, paths, UI logic) beyond the UI catalog.
