# AGENTS.md — Electron/React Launcher (`src/`)

## Scope
- Launcher only: pick 2D/3D project, open `.save`, UI locale, launch `rer_engine_editor`.
- **Not the editor.** No scene/entity/coordinate/camera/physics logic or deep `.save` deserialization (belongs to Rust/editor).

## Boundaries
- `src/shared-types/` is shell-only. Never mirror Rust engine structs/commands/events. See `src/shared-types/AGENTS.md`.
- No React→engine authoring channels. Only TS→engine bridge is `set_locale` (`engine:cmd`); do not extend it.
- Electron main (`src/main/*.ts`) ↔ `rer_engine_editor`: JSON line-by-line over `stdin`/`stdout`. If engine emits `{"event":"error"}` before `ready`, show overlay without blocking.

## Code & Quality
- Strict TS: no `any`, `@ts-ignore`/`@ts-nocheck`, unsafe casts, duplicated types. English identifiers.
- Use Yarn (no npm/pnpm/bun unless explicitly requested).
- Before finishing frontend work: `yarn quality`. Do not hide issues with `eslint-disable`.
- Use `codegraph` before reading files. Read `src/renderer/ARCHITECTURE.md` before launcher UI/IPC changes.
