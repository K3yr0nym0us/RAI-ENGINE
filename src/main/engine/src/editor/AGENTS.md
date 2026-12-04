# AGENTS.md — egui Editor (`src/main/engine/src/editor/`)

## Role
- `rer_engine_editor`: `winit` window + `egui` UI, hosts `rer_engine_2d`/`rer_engine_3d` in-process on `SharedGpu`.
- Editor/engine state lives in Rust; the editor owns all authoring state.

## UI: Use Component Catalog
Before building a new view, read `src/main/engine/src/editor/ui/components/mod.rs`. Reuse nearby views (`ui/sidebar_left/`, `ui/delete_scene_modal.rs`, `ui/create_scene_modal.rs`).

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

**Forbidden in new views:** `ui.button`, `egui::Button`, `Checkbox`, `Slider`, `CollapsingHeader`, `ui.heading`, ad-hoc `Color32::from_rgb`, nested `egui::Window`. If a control is missing, add it in `editor/ui/widgets.rs` and export from `components`; no inline lookalikes.

- Native extra window: `editor/modal_window.rs` (`NativeModal`). Viewport overlay: `egui::Modal` (see `clear_scene_modal.rs`).
- English identifiers; UI strings via `tr(locale, "es", "en")`. Do not restyle existing views unless requested.

## Guardrails
- No TypeScript mirrors: all types and state live in Rust.
- Use `codegraph` before reading; quality: `cargo check --manifest-path src/main/Cargo.toml -p rer-engine --no-default-features --features editor`.
