# AGENTS.md — Native Launcher (`apps/launcher/`)

Package `rai-launcher` → `rai_engine_launcher`: entry point and project selector.

## Contract
- Launches `rai_engine_editor` (next to the launcher, or `RAI_EDITOR_PATH`) with `std::process::Command`, hides its window and reappears when the editor exits.
  - New project: `--project-type <2D|3D> --confirm-exit`.
  - Saved project: `--save-path <absolute path> --confirm-exit`.
- Own args: `--locale <BCP-47>`, optional UI override.
- Exit `0` on normal close, `1` on fatal errors or a failed update apply. No stdout protocol.
- Selections: new `2D`/`3D`, saved `.save`, apply downloaded update, cancel.
- Does not link the engines or editor and has no game logic: depend only on `rai-engine-core`, `rai-engine-vulkan`, `rai-engine-ui` and `glam`.

## Locale
- Launcher and editor share `rai_engine_core::preferences` (`settings.json` in the user data dir): read at startup, written on language change.
- UI strings: `assets/i18n/ui/<locale>.json`, namespace `ui`, English source as key (`en`, `es`, `de`, `pt-BR`, `zh-Hans`, `ja`). No bilingual `match locale` arms; add new keys to every catalog.

## Updates (full flow: `docs/RELEASE.md`)
- `VelopackApp::build().run()` stays the **first statement** of `main()`.
- Source: `GITHUB_REPO` in `updater.rs` (public GitHub Releases). Stable channel by default (`win`/`linux`), no token; `RAI_UPDATE_CHANNEL=beta` selects `<os>-beta`.
- Dev/portable builds report "not installed": updates silently disabled.
- Apply updates only after window, swapchain and Vulkan objects are dropped (`lib::run`).
- Network I/O only in the updater thread; never block the winit/egui loop.

## Texture library
- `textures.rs`: on-demand download of `assets/texture-library.json` into `{userData}/texture-library` (HTTP ranges, resumable `.part`, pinned SHA-256, generic User-Agent). Files come from `Material::files()`; new maps need no launcher change.
- Network I/O only in its own thread; `textures_panel.rs` sits top-left.

## UI
- Visual parity with the original selector except size (user-requested smaller, same 1.6 ratio): `1152x720`, min `789x677.86` (content-imposed: 741px card row + 24px side padding; update line + 56px top clearance + 24px bottom; the minimum breaks 1.6). Logo `200x200`, cards `220px`, Inter fonts, palette in `theme.rs`.
- Window centered on the primary monitor (if none detected, the OS decides).
- Footer is the single `i18n::FOOTER_TEXT` constant (`Rust · Vulkan · Ash · AI`).
- Repaints at 30 FPS for the 3D cube; input animations temporarily at 60 FPS.

## Environment
- Only allowed env mutation in the repo: Linux display vars (`WAYLAND_DISPLAY`, `GDK_BACKEND`, `GTK_THEME`, `_GTK_THEME_VARIANT`) in `src/main.rs`, before GTK/winit init, after `VelopackApp::run`, with safety comment.
- `LauncherWindow.window: Arc<Window>` stays the LAST field.
