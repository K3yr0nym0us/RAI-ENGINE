# AGENTS.md — RER-ENGINE (Root)

## 1. Architecture
- **Main process (`rer_engine_launcher`):** `src/main/launcher/` builds the native app with winit + egui + Vulkan/Ash. It shows the project selector, launches `rer_engine_editor` as a child and hides until the editor exits. It also hosts Velopack (`VelopackApp::run` first line of `main`, background update checks). **Not the editor.**
- **Rust workspace (`src/main/`):** `Cargo.toml`, `core/` (`rer-engine-core`), `engine/` (2D/3D/editor), `launcher/` (main app), `worldgen/`. Vulkan + Ash + winit + egui + rhai + rapier.
- **Independent engines:** `rer_engine_2d` and `rer_engine_3d` share no game runtime; only `rer-engine-core`.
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
- **GPU:** Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL, fallback, or automatic backend selection.
- **Rust-only app logic:** all app state, types and logic live in Rust. Node/Yarn only run `yarn dev` / `yarn start` (`scripts/run.mjs`); do not add web UI frameworks, TS types or frontend tooling.
- **Build:** no direct `cargo build` for shipping artifacts. Local dev/start: `yarn dev` / `yarn start`; release packaging: `scripts/build-dist.ps1` / `scripts/build-dist.sh`.
- **Target separation (required):** debug → `src/main/target-debug` (default in `.cargo/config.toml`), release → `src/main/target-release`, check/test/CI → `src/main/target-ci`. Never build into `src/main/target`. Packaging scripts set `target-release`; `scripts/rust-feature-suite.sh` defaults to `target-ci`.
- **Rust quality:** after Rust changes, run `cargo fmt --manifest-path src/main/Cargo.toml --all`, then the required checks:
  `cargo check --manifest-path src/main/Cargo.toml --workspace --all-targets`,
  `cargo clippy --manifest-path src/main/Cargo.toml --workspace --all-targets --all-features -- -D warnings`,
  `cargo test --manifest-path src/main/Cargo.toml --workspace --all-features` and `bash scripts/rust-feature-suite.sh` when binaries/features change.
- **Language:** work in English (code, identifiers, comments, docs, commits, rules); respond to the user in Spanish. Engine logs in Spanish. Concise responses.

## 4. Local AGENTS
- `src/main/AGENTS.md` — Rust workspace, Vulkan, shaders, Rust quality.
- `src/main/core/AGENTS.md` — `rer-engine-core` / SharedGpu.
- `src/main/engine/AGENTS.md` — engine crate, 2D/3D separation.
- `src/main/engine/src/editor/AGENTS.md` — egui editor and UI component catalog.
- `src/main/engine/src/engine2d/AGENTS.md` — 2D contract.
- `src/main/engine/src/engine3d/AGENTS.md` — 3D contract.
- `src/main/launcher/AGENTS.md` — native main app, editor launch and Velopack updater.
