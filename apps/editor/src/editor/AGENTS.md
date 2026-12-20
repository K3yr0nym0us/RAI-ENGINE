# AGENTS.md — egui Editor (`apps/editor/src/editor/`)

## Role
- `rai_engine_editor`: `winit` window + `egui` UI, hosts `rai_engine_2d`/`rai_engine_3d` in-process on `SharedGpu`.
- Editor/engine state lives in Rust; the editor owns all authoring state.

## UI: Use Component Catalog
Before building a new view, read `apps/editor/src/editor/ui/components/mod.rs`. Reuse nearby views (`ui/sidebar_left/`, `ui/delete_scene_modal.rs`, `ui/create_scene_modal.rs`).
- **Spatial layout (mandatory):** before creating/editing any view under `ui/`, load skill `egui-spatial-layout-design` (`.opencode/skills/egui-spatial-layout-design/SKILL.md`) and follow its workflow: classify the surface → box sketch → copy one reference skeleton → catalog controls only → self-audit. It overrides generic egui advice (top-first panel order, `ui.button`, `DragValue`, per-view `set_style`): `ui/frame.rs`, this catalog and `theme::apply` (in `crates/ui`) win.

```rust
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
use crate::editor::theme;
use crate::editor::i18n::tr;
use egui_phosphor::regular as icons;
```

| Need | Use |
|---|---|
| Primary/danger/cancel button | `ui_kit::modal_button(..., ModalButtonStyle::Primary\|Danger\|Secondary, ...)` |
| Wide/icon button | `ui_kit::wide_button_click_sized` / `small_icon_button_click` / `icon_action` |
| Switch / slider / combo | `ui_kit::switch_value` / `range_slider` / `combo_text` / `combo_u32_labeled` |
| Text/input | `ui_kit::text_field`, `modal_title`, `body_text`, `caption`, `hint` |
| Accordion / modal | `ui_kit::accordion_item` + `accordion_header` / `ui_kit::modal_panel` |
| Colors/icons | `theme::*` / `icons::*` |

**Forbidden in new views:** `ui.button`, `egui::Button`, `Checkbox`, `Slider`, `CollapsingHeader`, `ui.heading`, ad-hoc `Color32::from_rgb`, nested `egui::Window`. If a control is missing, add it in `crates/ui/src/widgets/<component>.rs` (one component per file, re-exported from `widgets/mod.rs`) and export from `components`; no inline lookalikes.

- Native extra window: `editor/modal_window.rs` (`NativeModal`). Viewport overlay: `egui::Modal` (see `clear_scene_modal.rs`).
- English identifiers; UI strings via `tr(locale, "English source")` backed by `assets/i18n/ui/<locale>.json`. Do not restyle existing views unless requested.

## Guardrails
- No TypeScript mirrors: all types and state live in Rust.
- **Startup config:** never call `std::env::set_var`/`remove_var` at runtime; install `rai_engine_core::startup_config` (`configure`) before spawning engine threads, read via getters (legacy env fallback read-only). Tests use `configure_scoped` + mutex.
- **GPU/FFI lifetimes:** `EditorWindow` and `ModalWindow` keep `window: Arc<Window>` as the LAST field; `GpuBuffer`/`GpuImage` retire via `SharedGpu` (never direct in-flight `destroy_*`); no safe fn/`Drop` hides a precondition that enables UB; validate untrusted FFI before raw slices, `catch_unwind` across `extern "C"`, free outputs once via guard, keep plugin DLLs loaded while fn pointers/handles/workers exist.
- Use `codegraph` before reading; quality: `cargo check --manifest-path Cargo.toml -p rai-editor`; FFI/Vulkan/lifetime changes need targeted pure-helper tests, debug validation layer when runnable, `clippy -D warnings`, no `#[allow]` hiding warnings.
