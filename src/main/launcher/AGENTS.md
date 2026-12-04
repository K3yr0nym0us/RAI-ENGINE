# AGENTS.md — Native Launcher (`src/main/launcher/`)

## Role
- Builds `rer_engine_launcher`: the application entry point and project selector (winit + egui + Vulkan/Ash).
- It is not a child process anymore. It launches `rer_engine_editor`, hides its window and reappears when the editor exits.
- It hosts Velopack: `VelopackApp::build().run()` is the first line of `main()` and updates are checked/downloaded on a background thread.

## Contract
- Args: `--locale <en|es>` is an optional manual override for the UI.
- Editor launch: `rer_engine_editor` next to the launcher executable, or `RER_EDITOR_PATH`.
  - New project: `--project-type <2D|3D> --confirm-exit`.
  - Saved project: `--save-path <absolute path> --confirm-exit`.
- Exit `0` on normal close, `1` on fatal errors or a failed update apply.
- No machine-readable stdout protocol: the selection is passed directly to the editor process.
- Supported selections: new `2D`/`3D`, saved `.save`, apply downloaded update, cancel.

## Locale
- The launcher and editor share `rer_engine_core::preferences` (`settings.json` in the user data dir).
- Both read it at startup and write it when the user changes the language.

## Updates
- Source: `GITHUB_REPO` in `updater.rs` (public GitHub Releases). Stable channel, no token.
- Dev/portable builds: Velopack reports the app is not installed, so updates are disabled silently.
- Applying an update must happen after the window, swapchain and Vulkan objects are dropped (`lib::run`).
- Never block the winit/egui loop on network I/O; keep all checks in the updater thread.

## UI Rules
- Visual parity with the original selector: `1280x800` (min `900x600`), logo `200x200`, cards `220px`,
  Inter fonts, and the palette in `theme.rs`.
- Vulkan/Ash only. No `wgpu`, OpenGL, DX12, WebGL or fallback.
- Keep the binary light: depend on `rer-engine-core` only, never on the engine crates.
- The footer caption is the single `i18n::FOOTER_TEXT` constant (`Rust · Vulkan`).
- Idle repaint is input-driven (`last_activity`); do not pin the GPU at refresh rate.

## Quality
- Usa `CARGO_TARGET_DIR=src/main/target-ci` para checks/tests; `src/main/target-debug` para desarrollo.
- `cargo fmt --manifest-path src/main/Cargo.toml --all`
- `cargo check --manifest-path src/main/Cargo.toml -p rer-launcher`
- `cargo clippy --manifest-path src/main/Cargo.toml -p rer-launcher --all-targets -- -D warnings`
- `cargo test --manifest-path src/main/Cargo.toml -p rer-launcher`
- Packaging: `scripts/build-dist.ps1` / `scripts/build-dist.sh`.
