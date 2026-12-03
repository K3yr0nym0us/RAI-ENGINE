# AGENTS.md — Shared Types (`src/shared-types/`)

## Critical Rule
- `src/shared-types/` is **Electron shell** code (launcher/preload/main TS), **not** an editor/engine contract.
- **FORBIDDEN:** add/modify/"sync" types here due to Rust changes (`src/main/**/*.rs`): engine, egui editor, commands/events, entities, scenes, HUD, scripting, camera, physics.
- Engine contracts live in Rust (`src/main/engine/src/**/ipc/`); egui editor consumes in-process. No TS mirror needed.

## When Allowed
- Only for explicit launcher/shell changes used by `src/main/*.ts`, `src/preload/`, or `src/renderer/`.
- Valid examples: startup payload, `.save` path, locale. Justify why it cannot live in Rust.
- No plugin types or engine command catalogs; Rust owns them.

## Quality
- Strict TS; no `any`, `@ts-ignore`, unsafe casts. Pass `yarn quality:frontend`.
