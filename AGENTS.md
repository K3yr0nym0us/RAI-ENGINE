# AGENTS.md — RAI-ENGINE (Root)

Global rules live **only here**. Local `AGENTS.md` files (§5) add area-specific rules; read the one for the area you touch.

## 1. Architecture
Native Rust desktop app: winit + egui + Vulkan/Ash. Workspace at `./`.

| Path | Package / role |
|---|---|
| `apps/launcher` | `rai-launcher` → `rai_engine_launcher`: **main process**, project selector + Velopack updates. Spawns the editor. **Not the editor.** |
| `apps/editor` | `rai-editor` → `rai_engine_editor`: egui editor, hosts both engines in-process on `SharedGpu`; owns the MCP server |
| `crates/engine-2d`, `crates/engine-3d` | Independent runtimes; they share no game runtime, only `rai-engine-core` |
| `crates/core` | Shared types, IPC, i18n, text, scripting, utilities |
| `crates/vulkan` | Ash context, `SharedGpu`, swapchain, GPU memory |
| `crates/ui` | egui theme, widgets, UI catalogs, texture upload |
| `crates/player-ui` | `rai-engine-player-ui`: in-game player HUD |
| `crates/mcp` | `rai-engine-mcp`: stdio bridge `rai_engine_mcp` |
| `crates/plugin-api`, `crates/plugin-host` | Plugin C ABI; install and dynamic loading |
| `plugins/worldgen`, `plugins/ai-upscale` | Installable native plugins |
| `assets/`, `shaders/` | Shared assets; GLSL (`2d/`, `raster/`, `rt/`, `bvh/`) compiled with `glslc` |

- **Engine-first:** transforms, cameras, physics, entities, scenes, HUD, scripting and render are resolved in Rust.
- **Platforms:** Windows 10/11, Linux (X11/Wayland). No macOS/WSL. Preserve Windows behavior when adding Linux support.
- Distribution and auto-updates: Velopack + GitHub Releases.

## 2. Context and MCPs (mandatory, token-efficient)
Do not read whole files blindly, mass `cat`, or run exploratory `grep` before using the MCPs.
1. **`engram`**: start by checking relevant prior decisions; end by saving only new durable decisions, resolved bugs or IPC contract changes.
2. **`codegraph`**: before opening `.rs`, locate definitions/references/blast radius; read only the returned ranges.
3. **`context7`**: current library/framework/SDK/CLI docs when the task depends on them; prefer over web search.
4. **`trello`**: **only on explicit user request**.

**Docs on demand:** `docs/README.md` indexes the per-feature contracts in `docs/yaml/`. Open only the one that applies; some are very large, so search inside them. Engine architecture (read the relevant section only): `crates/engine-3d/ARCHITECTURE.md`, `crates/engine-2d/src/engine2d/ARCHITECTURE.md`.

## 3. Guardrails
- **Surgical:** only what was requested. No unrelated refactors, cleanup, formatting or comments.
- **File size:** source files stay at or under 1000 lines. Before a change would exceed it, split by responsibility into child modules (behavior/API-preserving, tests in separate files where practical).
- **GPU:** Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL, fallback or backend selection.
- **Rust-only app:** all state, types and logic in Rust. Node/Yarn only run `yarn dev` / `yarn start` (`scripts/run.mjs`); no web UI frameworks, TS types or frontend tooling.
- **Unsafe/FFI:** new `unsafe` only when necessary, with documented invariants (`# Safety`/comment). No safe fn/`Drop` may hide a precondition that lets safe code cause UB. Validate untrusted FFI before raw slices (non-null, aligned, checked arithmetic, sane caps). No unwinding across `extern "C"` (`catch_unwind`). Free FFI outputs exactly once via guard. Plugin callbacks are synchronous during the call; `PluginStr` is bounded and copied immediately. Keep plugin DLLs loaded while any fn pointer/handle/worker can use them; join/quiesce workers before `world_free`/unload.
- **Untrusted inputs:** `.raiasset` LZ4 capped (`MAX_DECOMPRESSED_CHUNK_BYTES` 64 MiB, validated prefix/ratio/offsets/sizes, `decompress_into`); images only through `assets::image_decode` limits (16,384 px side, 512 MiB); keep Rhai limits. No `unwrap`/`expect` on recoverable input or GPU-allocation paths with a fallback.
- **GPU lifetimes:** `GpuBuffer`/`GpuImage` `Drop` is deferred (`crates/vulkan/src/gpu/retire.rs`); never directly destroy handles that in-flight command buffers may reference. `FRAMES_IN_FLIGHT = 2`: per-frame buffers/descriptors are per-slot. `window: Arc<Window>` is the LAST field of GPU-owning structs. **Before touching GPU code read `crates/vulkan/AGENTS.md`.**
- **Environment:** never call `std::env::set_var`/`remove_var` at runtime; use `rai_engine_core::startup_config` (install config before spawning engine threads; env fallback is read-only). Tests use `configure_scoped` + mutex. Only exception: Linux display vars in `apps/launcher/src/main.rs`.
- **Build:** no direct `cargo build` for shipping artifacts. Dev: `yarn dev` / `yarn start`; packaging: `scripts/build-dist.ps1` / `.sh`.
- **Target dirs:** debug → `target-debug` (default in `.cargo/config.toml`), release → `target-release`, check/test/CI → `target-ci` (set `CARGO_TARGET_DIR` and `CARGO_INCREMENTAL=0`; `yarn dev` empties it above 60 GB). Never `target`.
- **Language:** English for code, identifiers, comments, docs, commits and rules; respond to the user in Spanish. Engine logs in Spanish. Concise.

## 4. Rust quality — only for what changed
```bash
cargo fmt --manifest-path Cargo.toml --all
cargo check  --manifest-path Cargo.toml -p <package> --all-targets
cargo clippy --manifest-path Cargo.toml -p <package> --all-targets --all-features -- -D warnings
cargo test   --manifest-path Cargo.toml -p <package>
```
- A change in a shared crate (`rai-engine-core`, `rai-engine-vulkan`, `rai-plugin-api`) also covers its dependents.
- FFI/Vulkan/lifetime changes: targeted tests for pure helpers, debug validation layer when runnable, `cargo audit` for dependencies, Miri for pure CPU unsafe when feasible.
- No `#[allow]` to hide warnings, no weakened config. Behavior-equivalent rewrites need no compatibility shim, but preserve tests and contracts.
- **Test workflow (day-to-day):** while iterating, run `cargo test -p <package> --lib` (or `cargo nextest run -p <package> --lib` when available). Before closing the change, also run the relevant integration tests for the touched package (`--test <name>` / package tests). Never use `--workspace`.
- **STRICTLY FORBIDDEN: whole-project checks.** Never run `cargo check`/`clippy`/`test`/`build` with `--workspace` (or without `-p <package>`), nor `bash scripts/rust-feature-suite.sh`, not even before a commit, push, packaging or release: GitHub CI does that. Check only the packages you changed. This applies to subagents too and overrides any other document.

## 5. Local AGENTS
- `crates/AGENTS.md` — library crates.
- `crates/core/AGENTS.md`, `crates/vulkan/AGENTS.md`, `crates/ui/AGENTS.md`
- `crates/plugin-api/AGENTS.md`, `crates/plugin-host/AGENTS.md`
- `plugins/worldgen/AGENTS.md` — world design rules.
- `crates/engine-2d/src/engine2d/AGENTS.md`, `crates/engine-3d/AGENTS.md`, `crates/engine-3d/src/engine3d/AGENTS.md`
- `apps/editor/src/editor/AGENTS.md` — editor UI component catalog.
- `apps/launcher/AGENTS.md`
