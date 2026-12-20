# AGENTS.md — RAI-ENGINE (Root)

## 1. Architecture
- **Main process (`rai_engine_launcher`):** `apps/launcher/` builds the native app with winit + egui + Vulkan/Ash. It shows the project selector, launches `rai_engine_editor` as a child and hides until the editor exits. It also hosts Velopack (`VelopackApp::run` first line of `main`, background update checks). **Not the editor.**
- **Rust workspace (`./`):** `crates/core` (`rai-engine-core`), `crates/vulkan` (`rai-engine-vulkan`), `crates/ui` (`rai-engine-ui`), `crates/plugin-api` (`rai-plugin-api`), `crates/plugin-host` (`rai-plugin-host`), `crates/engine-2d`, `crates/engine-3d`, `apps/editor`, `apps/launcher` and `plugins/worldgen`. Shared assets in `assets/` and GLSL in `shaders/`.
- **Independent engines:** `rai_engine_2d` and `rai_engine_3d` share no game runtime; only `rai-engine-core`.
- **Engine-first:** transforms, cameras, physics, entities, scenes, HUD, scripting, render resolved in Rust.
- **Rust desktop:** launcher, editor and engines are native Rust; Node/Yarn only run local `yarn dev` / `yarn start`. Distribution and auto-updates use Velopack + GitHub Releases.
- **Platform:** Windows 10/11, Linux (X11/Wayland). No macOS/WSL. Preserve Windows behavior when adding Linux support.

## 2. MCPs (mandatory, token-efficient)
**Do not** read full files blindly, mass `cat`, or exploratory `grep` before using MCPs.
1. **`engram`**: start by checking relevant prior context/decisions; end by saving only new durable technical decisions, resolved bugs, or IPC contract changes.
2. **`codegraph`**: before opening `.rs`, locate definitions/references/blast radius; read only returned line ranges.
3. **`context7`**: use for current library/framework/SDK/API/CLI docs when the task depends on them; prefer over web search for library docs.
4. **`trello`**: **explicit user request only**. Never use Trello tools without explicit permission.

## 3. Guardrails
- **Surgical:** do only what was requested. No unrelated refactors, cleanup, formatting, or comments.
- **File size:** keep source files under 1500 lines; do not let them grow past that. When a file reaches or exceeds 1500 lines, split it by responsibility into focused child modules (behavior/API-preserving refactor, tests moved to separate files where practical; aim for <1000 lines per file).
- **GPU:** Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL, fallback, or automatic backend selection.
- **Rust-only app logic:** all app state, types and logic live in Rust. Node/Yarn only run `yarn dev` / `yarn start` (`scripts/run.mjs`); do not add web UI frameworks, TS types or frontend tooling.
- **Unsafe/FFI soundness:** no safe fn/`Drop` may hide a precondition that lets safe code cause UB; new `unsafe` only when necessary, with documented invariants (`# Safety`/comment). Validate untrusted FFI (non-null/aligned pointers, checked arithmetic, sane caps) before raw slices; no unwinding across `extern "C"` (`catch_unwind`); free FFI outputs exactly once via guard. Keep plugin DLLs loaded while any fn pointer/handle/worker can use them, and join/quiesce workers before `world_free`/unload.
- **Untrusted inputs:** cap `.raiasset` LZ4 (`MAX_DECOMPRESSED_CHUNK_BYTES` 64 MiB, validated prefix/ratio, `decompress_into`), decode images only through `assets::image_decode` limits (16,384 px side, 512 MiB) and keep Rhai limits. No `unwrap`/`expect` on recoverable untrusted-input or GPU-allocation paths where fallback exists.
- **GPU lifetimes:** `GpuBuffer`/`GpuImage` `Drop` is deferred via `SharedGpu` retirement (`crates/vulkan/src/gpu/retire.rs`); never directly destroy/free handles referenced by in-flight command buffers. Raw Vulkan handles need explicit wait/retirement. With `FRAMES_IN_FLIGHT = 2`, per-frame GPU buffers/descriptors must be per-slot (`begin_frame` waits only its slot); CPU writes to shared mapped memory need sync, rare transitions wait idle, caches stay bounded, and `window: Arc<Window>` is the LAST field in GPU-owning structs.
- **Environment:** never call `std::env::set_var`/`remove_var` at runtime; use `rai_engine_core::startup_config` (install explicit config before spawning engine threads; env fallback is read-only legacy). Tests use `configure_scoped` + mutex, never env mutation. Only exception: Linux display env vars in `apps/launcher/src/main.rs` before GTK/winit init, with safety comment.
- **Build:** no direct `cargo build` for shipping artifacts. Local dev/start: `yarn dev` / `yarn start`; release packaging: `scripts/build-dist.ps1` / `scripts/build-dist.sh`.
- **Target separation (required):** debug → `target-debug` (default in `.cargo/config.toml`), release → `target-release`, check/test/CI → `target-ci`. Never build into `target`. Packaging scripts set `target-release`; `scripts/rust-feature-suite.sh` defaults to `target-ci`.
- **Rust quality — scope the checks to what changed.** Always run `cargo fmt --manifest-path Cargo.toml --all`, then for the crate(s) you touched:
  `cargo check --manifest-path Cargo.toml -p <crate> --all-targets`,
  `cargo clippy --manifest-path Cargo.toml -p <crate> --all-targets --all-features -- -D warnings`,
  `cargo test --manifest-path Cargo.toml -p <crate>`.
  A change in a shared crate (`rai-engine-core`, `rai-engine-vulkan`, `rai-plugin-api`) also covers the crates that depend on it.
  FFI/Vulkan/lifetime changes require targeted tests for pure helpers, debug validation layer when runnable, `cargo clippy` with `-D warnings`, and `cargo audit` for dependencies. No `#[allow]` to hide warnings; use Miri for pure CPU unsafe when feasible. Behavior-equivalent changes need no legacy compatibility shim, but preserve tests and contracts.
- **Full gate (large changes only):** `--workspace` check/clippy/test plus `bash scripts/rust-feature-suite.sh` (compiles the 2D / 3D / editor / launcher / worldgen binaries). Required for changes that touch binaries, cargo features or the shader pipeline, and before packaging or a release — **not** on every change: the suite takes long and blocks the work.
- **Language:** work in English (code, identifiers, comments, docs, commits, rules); respond to the user in Spanish. Engine logs in Spanish. Concise responses.

## 4. Local AGENTS
- `crates/AGENTS.md` — Rust workspace, Vulkan, shaders, Rust quality.
- `crates/core/AGENTS.md` — `rai-engine-core` / shared text, i18n and IPC.
- `crates/vulkan/AGENTS.md` — Ash context, `SharedGpu`, swapchain and GPU memory.
- `crates/ui/AGENTS.md` — egui theme, widgets and texture upload.
- `crates/plugin-api/AGENTS.md` — stable plugin ABI and worldgen capability.
- `crates/plugin-host/AGENTS.md` — plugin state, install and dynamic loading.
- `crates/engine-2d/src/engine2d/AGENTS.md` — 2D contract.
- `crates/engine-3d/src/engine3d/AGENTS.md` — 3D contract.
- `apps/editor/src/editor/AGENTS.md` — egui editor and UI component catalog.
- `apps/launcher/AGENTS.md` — native main app, editor launch and Velopack updater.
