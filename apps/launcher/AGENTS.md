# AGENTS.md — Native Launcher (`apps/launcher/`)

## Role
- Builds `rai_engine_launcher`: the application entry point and project selector (winit + egui + Vulkan/Ash).
- It is not a child process anymore. It launches `rai_engine_editor`, hides its window and reappears when the editor exits.
- It hosts Velopack: `VelopackApp::build().run()` is the first line of `main()` and updates are checked/downloaded on a background thread.

## Contract
- Args: `--locale <BCP-47>` is an optional manual override for the UI.
- Editor launch: `rai_engine_editor` next to the launcher executable, or `RAI_EDITOR_PATH`.
  - New project: `--project-type <2D|3D> --confirm-exit`.
  - Saved project: `--save-path <absolute path> --confirm-exit`.
- Exit `0` on normal close, `1` on fatal errors or a failed update apply.
- No machine-readable stdout protocol: the selection is passed directly to the editor process.
- Supported selections: new `2D`/`3D`, saved `.save`, apply downloaded update, cancel.

## Locale
- The launcher and editor share `rai_engine_core::preferences` (`settings.json` in the user data dir).
- Both read it at startup and write it when the user changes the language.
- UI strings are catalog-driven: `assets/i18n/ui/<locale>.json`, namespace `ui`, English source as key. Supported: `en`, `es`, `de`, `pt-BR`, `zh-Hans`, `ja`.
- Do not hardcode bilingual `match locale` arms for new strings; add the English source to every UI catalog.

## Updates
- Source: `GITHUB_REPO` in `updater.rs` (public GitHub Releases). Stable channel by default (`win`/`linux` from the installed package), no token; `RAI_UPDATE_CHANNEL=beta` opts into the `<os>-beta` prerelease channel. Full flow (publish, integrity, rollback): `docs/RELEASE.md`.
- Dev/portable builds: Velopack reports the app is not installed, so updates are disabled silently.
- Applying an update must happen after the window, swapchain and Vulkan objects are dropped (`lib::run`).
- Never block the winit/egui loop on network I/O; keep all checks in the updater thread.

## UI Rules
- Visual parity with the original selector except window size (user-requested smaller, keeping
  the original 1.6 proportion): `1152x720` (min `789x677.86`, content-imposed: 741px card row +
  24px side padding; block with update line + 56px top clearance + 24px bottom; the minimum breaks
  the 1.6 aspect, the startup size does not), logo `200x200`, cards `220px`,
  Inter fonts, and the palette in `theme.rs`. The window spawns centered on the primary monitor
  (no detectable primary monitor: the OS decides the position).
- Vulkan/Ash only. No `wgpu`, OpenGL, DX12, WebGL or fallback.
- Keep the binary light: depend on `rai-engine-core`, `rai-engine-vulkan`, `rai-engine-ui` and `glam`; never on the engine or editor crates.
- The footer is the single `i18n::FOOTER_TEXT` constant (`Rust · Vulkan · Ash · AI`).
- The launcher repaints continuously at 30 FPS for the 3D cube; input animations temporarily run at 60 FPS.

## Environment / Lifetimes
- Never mutate process env at runtime; only exception is Linux display vars (`WAYLAND_DISPLAY`, `GDK_BACKEND`, `GTK_THEME`, `_GTK_THEME_VARIANT`) in `apps/launcher/src/main.rs` before GTK/winit init, with safety comment and after `VelopackApp::run`. Read startup values via `rai_engine_core::startup_config`; tests use `configure_scoped` + mutex.
- `VelopackApp::build().run()` stays the first statement of `main()`; applying an update still happens only after window/swapchain/Vulkan drops.
- `LauncherWindow.window: Arc<Window>` must stay the LAST field; `GpuBuffer`/`GpuImage` retire via `SharedGpu` (no direct in-flight `destroy_*`); no safe fn/`Drop` hides a precondition that enables UB; document `unsafe` invariants.

## Quality
- Usa `CARGO_TARGET_DIR=target-ci` para checks/tests; `target-debug` para desarrollo.
- `cargo fmt --manifest-path Cargo.toml --all`
- `cargo check --manifest-path Cargo.toml -p rai-launcher`
- `cargo clippy --manifest-path Cargo.toml -p rai-launcher --all-targets -- -D warnings`
- `cargo test --manifest-path Cargo.toml -p rai-launcher`
- Packaging: `scripts/build-dist.ps1` / `scripts/build-dist.sh`.
