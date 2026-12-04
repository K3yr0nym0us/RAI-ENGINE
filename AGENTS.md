# AGENTS.md — RER-ENGINE (Root)

## 1. Architecture
- **Launcher (Rust winit + egui + Vulkan):** `src/main/launcher/` builds `rer_engine_launcher`. It shows the native project selector and returns the selection to Electron on `stdout` (`RER_LAUNCHER_RESULT`). Electron main (`src/main/*.ts`) is a headless supervisor: updater/installer, launcher/editor lifecycle and engine log capture. **Not the editor.**
- **Rust workspace (`src/main/`):** `Cargo.toml`, `core/` (`rer-engine-core`), `engine/` (2D/3D/editor), `launcher/` (native launcher), `worldgen/`. Vulkan + Ash + winit + egui + rhai + rapier.
- **Independent engines:** `rer_engine_2d` and `rer_engine_3d` share no game runtime; only `rer-engine-core`.
- **Engine-first:** transforms, cameras, physics, entities, scenes, HUD, scripting, render resolved in Rust.
- **Platform:** Windows 10/11, Linux (X11/Wayland). Node 22, Rust 1.100. No macOS/WSL. Preserve Windows behavior when adding Linux support.

## 2. MCPs (mandatory, token-efficient)
**Do not** read full files blindly, mass `cat`, or exploratory `grep` before using MCPs.
1. **`engram`**: start by checking relevant prior context/decisions; end by saving only new durable technical decisions, resolved bugs, or IPC contract changes.
2. **`codegraph`**: before opening `.rs`/`.ts`, locate definitions/references/blast radius; read only returned line ranges.
3. **`context7`**: use for current library/framework/SDK/API/CLI docs when the task depends on them; prefer over web search for library docs.
4. **`trello`**: **explicit user request only**. Never use Trello tools without explicit permission.

## 3. Guardrails
- **Surgical:** do only what was requested. No unrelated refactors, cleanup, formatting, or comments.
- **GPU:** Vulkan + Ash only. No `wgpu`, OpenGL, DX12, WebGL, fallback, or automatic backend selection.
- **TS/Rust boundary:** Rust changes **never** add/modify types in `src/shared-types/`.
- **Build:** no direct `cargo build`. Frontend: `yarn quality:frontend` / `yarn dev:local`. Rust: after Rust changes, run `cargo fmt --manifest-path src/main/Cargo.toml --all` (or `yarn rust:fmt:fix`), then `yarn rust:check`, `yarn rust:clippy`, `yarn rust:build:editor` and relevant tests.
- **Language:** work in English (code, identifiers, comments, docs, commits, rules); respond to the user in Spanish. Engine logs in Spanish. Concise responses.

## 4. Local AGENTS
- `src/AGENTS.md` — Electron/React launcher, IPC, frontend quality.
- `src/shared-types/AGENTS.md` — shell vs engine type boundary.
- `src/main/AGENTS.md` — Rust workspace, Vulkan, shaders, Rust quality.
- `src/main/core/AGENTS.md` — `rer-engine-core` / SharedGpu.
- `src/main/engine/AGENTS.md` — engine crate, 2D/3D separation.
- `src/main/engine/src/editor/AGENTS.md` — egui editor and UI component catalog.
- `src/main/engine/src/engine2d/AGENTS.md` — 2D contract.
- `src/main/engine/src/engine3d/AGENTS.md` — 3D contract.
