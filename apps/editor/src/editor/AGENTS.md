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
| Context menu (flat rows) | `ui_kit::menu_frame` + `menu_row` + `menu_divider` |
| Accordion / modal | `ui_kit::accordion_item` + `accordion_header` / `ui_kit::modal_panel` |
| Colors/icons | `theme::*` / `icons::*` |

**Forbidden in new views:** `ui.button`, `egui::Button`, `Checkbox`, `Slider`, `CollapsingHeader`, `ui.heading`, ad-hoc `Color32::from_rgb`, nested `egui::Window`. If a control is missing, add it in `crates/ui/src/widgets/<component>.rs` (one component per file, re-exported from `widgets/mod.rs`) and export from `components`; no inline lookalikes.

- **Internal modals are forbidden** (`egui::Modal`, an `egui::Window`/`Area` used as a dialog). Every dialog is a native OS window: `editor/modal_window.rs` (`NativeModal`). Questions (confirm, notice, three-way) are a `ConfirmSource` in `ui/dialogs/confirm.rs`; small forms over the editor or one of its windows are a `FormDialog` in `ui/dialogs/mod.rs`. Both block the editor and cancel on Esc/close. Only context menus, combo popups, tooltips and viewport pills stay in-window. `tests/no_internal_modals.rs` enforces it.
- English identifiers; UI strings via `tr(locale, "English source")` backed by `assets/i18n/ui/<locale>.json`. Do not restyle existing views unless requested.

## Guardrails
- Package `rai-editor`. All authoring state lives here, in Rust.
- `EditorWindow` and `ModalWindow` keep `window: Arc<Window>` as the LAST field. GPU changes: read `crates/vulkan/AGENTS.md`.
