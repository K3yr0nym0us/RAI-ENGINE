# AGENTS.md — Electron/React Launcher (`src/`)

## Scope
- Electron main only: headless supervisor and updater/installer host. It spawns `rer_engine_launcher` (Rust) for the UI, then `rer_engine_editor` for the project.
- The React renderer, preload and shared-types are retained temporarily for parity reference only; do not add new launcher UI there. The native launcher lives in `src/main/launcher/`.
- **Not the editor.** No scene/entity/coordinate/camera/physics logic or deep `.save` deserialization (belongs to Rust/editor).

## Boundaries
- `src/shared-types/` is shell-only. Never mirror Rust engine structs/commands/events. See `src/shared-types/AGENTS.md`.
- Electron never owns launcher/editor UI state. The UI locale persists in `rer_engine_core::preferences`; both Rust windows read/write it directly.
- Electron only spawns the Rust binaries and forwards their output. No stdin commands, IPC or locale propagation.

## Code & Quality
- Strict TS: no `any`, `@ts-ignore`/`@ts-nocheck`, unsafe casts, duplicated types. English identifiers.
- Use Yarn (no npm/pnpm/bun unless explicitly requested).
- Before finishing frontend work: `yarn quality`. Do not hide issues with `eslint-disable`.
- Use `codegraph` before reading files. Read `src/renderer/ARCHITECTURE.md` before launcher UI/IPC changes.
