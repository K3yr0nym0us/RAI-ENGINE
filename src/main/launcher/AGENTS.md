# AGENTS.md — Native Launcher (`src/main/launcher/`)

## Role
- Builds `rer_engine_launcher`: the native project selector (winit + egui + Vulkan/Ash).
- It is a short-lived child of Electron. It only collects the user's choice and returns it.

## Contract
- Args: `--locale <en|es>` is an optional manual override. Electron never passes it.
- stdout: exactly one `RER_LAUNCHER_RESULT <json>` line from `result::LauncherSelection`.
- stderr: human diagnostics only. Never print JSON logs to stdout.
- Exit `0` after a result (launch/cancel), `1` on fatal errors.
- Supported results: new `2D`/`3D`, `save` with an absolute path, `cancel`, `error`.
- The result does not carry the locale.

## Locale
- The launcher and editor share `rer_engine_core::preferences` (`settings.json` in the user data dir).
- Both read it at startup and write it when the user changes the language.
- Electron is not part of the language flow: no `--locale`, no `editor_locale` events.

## UI Rules
- Replicate the React launcher: `1280x800` (min `900x600`), logo `200x200`, cards `220px`,
  Inter fonts, and the palette in `theme.rs`.
- Vulkan/Ash only. No `wgpu`, OpenGL, DX12, WebGL or fallback.
- Keep the binary light: depend on `rer-engine-core` only, never on the engine crates.
- The footer caption is the single `i18n::FOOTER_TEXT` constant.
- Idle repaint is input-driven (`last_activity`); do not pin the GPU at refresh rate.

## Quality
- `cargo fmt --manifest-path src/main/Cargo.toml --all`
- `yarn rust:check`, `yarn rust:clippy`, `cargo test -p rer-launcher`
- `yarn quality:frontend` for the Electron supervisor side.
