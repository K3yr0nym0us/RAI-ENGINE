---
name: egui-spatial-layout-design
description: Mandatory for creating or editing any egui interface in RAI-ENGINE (editor modals, panels, sidebars, cards and toolbars; launcher screens; new widgets in crates/ui). Box-first spatial composition on top of the existing ui_kit catalog and theme tokens: classify the surface, copy one reference skeleton, fill it with catalog controls only, and self-audit before handoff — so generated interfaces arrive ordered instead of needing manual rearrangement.
---

# egui Spatial Layout — RAI-ENGINE

The catalog decides how controls **look**; this skill decides **where they go**.
Catalog source of truth: `apps/editor/src/editor/ui/components/mod.rs` (re-exports
`crates/ui/src/widgets/`) and `crates/ui/src/theme.rs` (`crate::editor::theme::*`).
Generic egui advice you may know (panel order, `ui.button`, `DragValue`, `set_style`
in the view) is **overridden** by this repo wherever they conflict.

## 0. Mandatory workflow — in this order, no skipping

1. **Classify the surface** and pick its reference view (§0 table). Exactly one.
2. **Box sketch before code.** Write, in your plan, the regions top→bottom (and
   left→right), each region's width source (`ui.available_width()`, a `theme::*`
   size, or a named const), and where the primary action sits. No sketch, no code.
3. **Copy that reference's skeleton**: containers, `add_space` rhythm, action row.
   Replace only the contents. If two references conflict, this skill and
   `components/mod.rs` win; legacy local exceptions (e.g. the private
   `styled_button`/colors in `plugins_modal/render.rs`) are never copied into new views.
4. **Implement outer→inner.** Containers first, leaves last. Leaf controls come
   only from the catalog (§3, §7). A missing control is added to the catalog (§8),
   never imitated inline.
5. **Self-audit** (§10) and run the touched crate's checks before handoff.

| Surface | Copy skeleton from |
|---|---|
| Native modal (form or confirm) | `ui/create_scene_modal.rs`, `ui/delete_scene_modal.rs` + `ui_kit::modal_panel` |
| Overlay modal on the viewport | `ui/clear_scene_modal.rs` (`egui::Modal`, called after the panels) |
| Sidebar section | `ui/sidebar_left/mod.rs` (`section()`/`sub_at()` → `accordion::item`+`header`) |
| Top toolbar | `ui/top_bar.rs` (`ui.columns(3)`) |
| Bottom console | `ui/bottom_bar.rs` |
| Inspector / properties | `ui/entity_properties_modal.rs` (caption-stack fields, §3) |
| Fixed-footprint card | Geometry of `plugin_card` in `ui/plugins_modal/render.rs` only (styling via catalog/`theme::*`) |
| Viewport overlay / HUD pill | `ui/frame.rs` CentralPanel hints; `ui/metrics_overlay.rs` painter pattern |
| Launcher screen | Nearest view in `apps/launcher/src/` + its `theme.rs` consts |
| New reusable control | `crates/ui/src/widgets/<component>.rs` (§8) |

## 1. The shell already exists — never recreate it

`ui/frame.rs` owns the editor shell, in this exact order and API:

1. `egui::Panel::left` — `theme::SIDEBAR_WIDTH`, full height, not resizable
2. `egui::Panel::right` — same
3. `egui::Panel::top` — `theme::TOP_BAR_HEIGHT`, **central column only**
4. `egui::Panel::bottom` — log console, resizable (`size_range` clamped)
5. `egui::CentralPanel` with `Frame::NONE`, **last** — engine viewport rect

The generic "top/bottom first, then sides" order is **wrong here**: it would
stretch the top bar across the sidebars. All panels use `.show_separator_line(false)`
and `panel_frame(theme::PANEL_BG|LOG_BG)`. A genuinely new panel is added to
`frame.rs` following the same pattern — never declared inside a view. The viewport
lives in `CentralPanel`, never inside a floating `egui::Window` (§7).

## 2. Box-first rule

Define the container before any widget, and let the container own the width:
capture `let width = ui.available_width();` **after** entering the container and
pass it to the `*_sized` catalog variants. Outer containers, by surface:

- **Native modal:** `ui_kit::modal_panel(ui, …)` — `PANEL_BG` fill, 16 px inner margin. Never a hand-made `Frame` with invented colors.
- **Overlay modal:** `egui::Modal::new(egui::Id::new("<unique_id>"))` with
  `Frame::popup(&ctx.style_of(Theme::Dark)).fill(theme::SIDEBAR_BG).stroke(1.0, theme::BORDER).inner_margin(Margin::same(16))`,
  then `ui.set_width(<named const>)` (see template B).
- **Card:** `egui::Frame::new().stroke(Stroke::new(1.0, theme::BORDER)).corner_radius(6).inner_margin(Margin{left:12,right:12,top:8,bottom:12})`,
  content width = card width − 26 (the horizontal margins + border), actions full width.
- **Sidebar section:** `accordion::item` + `accordion::header` (header and body touch
  inside the item; do not override its internal `item_spacing`).
- **Scrolling list:** `ScrollArea::vertical()` owns **only the list**. Header, tabs
  and footer actions stay outside it, fixed. Never scroll a whole modal.
- **Painter overlay** (metrics, viewport pills): allowed only with an explicit
  bounds guard against the viewport rect (see `metrics_overlay.rs`: compute the
  rect, bail out if it leaves the viewport).

## 3. Layout decision table

| Need | Use | Never |
|---|---|---|
| Form/inspector field (default) | Vertical stack: `caption` → `add_space(4.0)` → control at full width | One `ui.horizontal` per label+control row (misaligns on resize/locale change) |
| ≥3 short label/value pairs that must align in columns | `egui::Grid::new("<view-unique id>").num_columns(2).spacing([12.0, 8.0])` with catalog controls in cells (`number_input`, `switch_value`, `label_value`…) | `DragValue`/`Slider` in cells; reusing one generic Grid id in several views |
| Single `label … value` readout | `ui_kit::label_value` | Hand-rolled `right_to_left` label |
| Left/right split row (title vs badge/value) | `ui.horizontal` + `with_layout(Layout::right_to_left(Align::Center))` — note: first added in `right_to_left` lands **rightmost** | `add_space(200.0)`-style manual spacers |
| Modal footer actions | `separator` → `add_space(8.0)` → `horizontal`+`right_to_left`: **Primary first** (rightmost), then Secondary | Centered or left-aligned confirm rows; mixing button helpers in one footer |
| 3-zone toolbar (left / center / right) | `ui.columns(3, …)` as in `top_bar.rs`; `add_space(8.0)` at outer edges | Nested `right_to_left` inside `right_to_left` |
| Row of cards/controls of unequal height | `ui_kit::top_row` (`Align::Min`) | `ui.horizontal` (staircase effect) |
| Choice (one/tiered) | `pill_button_click` / `tier_row_choice` / `modal_tab_sized` | `RadioButton`, `SelectableLabel`, underlined `Button` |
| On/off | `switch_value` (or `icon_toggle_value`) | `Checkbox` |
| Numeric field | `number_input` + `NumberDraft` | `DragValue`, `Slider` as number entry |
| Tabs above content | Row of `modal_tab*`, then `separator`, then the active body | `CollapsingHeader` as fake tabs; nesting >1 level |
| Centered block (empty state) | `ui.vertical_centered` + content; cap the leading space to a fraction of `available_height()` | Absolute `Pos2` centering outside the viewport-overlay pattern (§2) |
| Long list of rows | `ScrollArea::vertical()` around the list only (§2) | Unbounded vertical stacks in panels/modals |

## 4. Rhythm and tokens — already applied, do not restyle

`theme::apply` (in `crates/ui/src/theme.rs`) already sets, for every view:
`item_spacing = vec2(8.0, 6.0)`, `button_padding = vec2(8.0, 4.0)`, text styles
Body 14 / Button 13.5 / Small 12 / Monospace 13, Dark theme, instant tooltips.
**Never** call `ctx.set_style` / `all_styles_mut` / `spacing_mut` overrides in a
view to "fix" spacing — fix the layout structure instead (§3).

Vertical rhythm scale — these are the only `add_space` values a view may use
without a named, justified const:

- `2.0` — after an accordion section (`sidebar_left::section`)
- `4.0` — between a `caption` and its control
- `6.0` — between related body lines (`body_text` → `note`)
- `8.0` — between groups; after a `separator`, before the action row
- `10.0` — before a `separator`; between field groups

Anything larger is either a named const at the top of the file (the
`WIDTH`/`PAD`/`ROW_H` pattern in `metrics_overlay.rs`, card sizes in
`plugins_modal/render.rs`) or a panel size from `theme::*`. Horizontal pushes are done
with layout (`right_to_left`, `columns`, `top_row`), never with `add_space`.
Radii and control heights (buttons 30 px, text fields 26 px, icon buttons 30×30,
radius 4–6) live inside the catalog widgets — do not set them per view.

## 5. Actions and hierarchy

- Exactly **one** primary action per footer: `ModalButtonStyle::Primary`
  (confirm/create/apply) or `Danger` (destructive — always through a confirm
  modal, never a bare inline delete). `Secondary` = cancel/close.
- Order inside `right_to_left`: primary **first** so it lands rightmost, then
  secondary to its left (templates A/B). Widths in the 100–130 range used by the
  reference modals (Danger 110, Cancel 100, Create 130); keep footer buttons on
  the same helper (`modal_button`) so heights match.
- Disabled is a parameter (`enabled: false`), not omission: the button stays
  visible, dimmed by the catalog (alpha 0.45).
- Icon-only row actions: `small_icon_button_click` / `icon_action` /
  `solid_icon_button_click` — never a text button shrunk to fit.

## 6. Text, icons, i18n — layouts must survive translation

- Text hierarchy only from the catalog: `modal_title` (15, strong, `TEXT`) →
  `body_text` (13) → `caption` (12, strong, `TEXT_MUTED`) → `note` (12, italic) →
  `hint` (10) → `tiny` (9.5). No ad-hoc `RichText` size/color in views; the only
  exceptions are phosphor icon glyphs and the progress-bar text inside catalog
  widgets.
- Icons: `use egui_phosphor::regular as icons;`, pass `icons::TRASH` etc. to
  catalog functions. No emoji, no image icons.
- Every user-visible string via `tr(locale, "English source")`. Translated
  strings are longer (de/es): the §3 caption-above stack survives this; a fixed
  label width or a label+control row does not. For width-critical bars, follow
  `top_bar.rs`: branch on `ui.available_width() < 600.0` (compact) instead of
  letting groups collide.

## 7. Forbidden in new views

- Raw controls: `ui.button`, `egui::Button`, `Checkbox`, `Slider`, `DragValue`,
  `CollapsingHeader`, loose `ComboBox`, raw `TextEdit`, `ui.heading`,
  `ui.colored_label`, `RadioButton`, `SelectableLabel`. (Allowed only inside
  `crates/ui/src/widgets/`, §8.)
- Absolute `Pos2` and inline pixel literals for control geometry — named consts
  at file top or `theme::*` sizes only; stretch with `available_width/height`.
- `add_space` as an alignment spacer (§4), and more than 3 unrelated controls in
  one `ui.horizontal` without a separator or group const.
- Per-view style overrides (§4) and invented colors: `theme::*` only, no new
  `Color32::from_rgb` in views.
- Nested `egui::Window`, nested `CollapsingHeader` beyond the accordion's two
  depths, a `Window` around the viewport, a `ScrollArea` around a footer.
- Inline lookalike controls. If the catalog lacks the control, add it there (§8).

## 8. Adding a missing control — the `crates/ui` boundary

Hand-painting (`allocate_exact_size`, `painter`) is allowed **only** in
`crates/ui/src/widgets/<component>.rs`, one component per file, re-exported from `widgets/mod.rs` (and internally in `theme.rs`/`accordion.rs`); views
compose, they do not paint controls. A new catalog widget must:

- Take `(ui, …, width or ui.available_width(), state, hint)` and return
  `bool`/`Response`; document its fixed height in the doc comment (existing
  heights: text field 26, buttons 30, icon button 30×30).
- Use `theme::*` colors only; disabled state via alpha (see `modal_button_font`,
  0.45) and hover cursor `PointingHand` when enabled.
- Be exported automatically through `rai_engine_ui::widgets::*` →
  editor `ui/widgets.rs` → `components`; add its row to the table in
  `components/mod.rs`. Then use it from the view — do not keep a local copy.

## 9. Templates (copy, then adapt the contents)

Templates age: before using one, confirm each control's current signature in `crates/ui/src/widgets/`.

### A. Native modal — form (`create_scene_modal.rs` pattern)

```rust
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};
use egui_phosphor::regular as icons;

ui_kit::modal_panel(ui, |ui| {
    ui_kit::caption(ui, tr(locale, "Scene name"));
    ui.add_space(4.0);
    ui_kit::text_field(ui, &mut draft.name, tr(locale, "Scene name"));
    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui_kit::modal_button(ui, icons::PLUS, tr(locale, "Create scene"),
                    ModalButtonStyle::Primary, 130.0, can_create) {
                confirm = true;
            }
        });
    });
});
```

### B. Overlay modal — destructive confirm (`clear_scene_modal.rs` pattern)

```rust
let modal = egui::Modal::new(egui::Id::new("editor_<my>_modal"))
    .frame(egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
        .fill(theme::SIDEBAR_BG)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .inner_margin(egui::Margin::same(16)))
    .show(ctx, |ui| {
        ui.set_width(MODAL_WIDTH); // named const at file top
        ui_kit::modal_title(ui, tr(locale, "Clear scene"));
        ui.add_space(8.0);
        ui_kit::body_text(ui, tr(locale, "…"));
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Primary FIRST in right_to_left → lands rightmost.
                if ui_kit::modal_button(ui, icons::TRASH, tr(locale, "Delete"),
                        ModalButtonStyle::Danger, 110.0, true) { confirm = true; }
                if ui_kit::modal_button(ui, icons::X, tr(locale, "Cancel"),
                        ModalButtonStyle::Secondary, 100.0, true) { cancel = true; }
            });
        });
    });
if modal.should_close() { cancel = true; } // Esc / click outside
```

For a blocked/empty confirm state, follow `delete_scene_modal.rs`: `body_text`,
`add_space(6.0)`, `note`, and an early return — no footer.

### C. Sidebar section (inside `sidebar_left`/`sidebar_right`)

Reuse the local `section()`/`sub_at()` helpers (they wrap `accordion::item` with
a stable `Id::new(("editor_acc_section", section.id()))`); the body is a §3
caption-stack: `caption` → 4 → control, groups split by 8/10. Outside those
modules, call `accordion::item(ui, egui::Id::new(("<unique>", id)), 0, open,
|ui, openness| accordion::header(ui, icon, title, open, openness, 0), |ui| …)`
exactly as `sidebar_right/mod.rs` does.

### D. Fixed-footprint card (`plugins_modal/render.rs::plugin_card` geometry)

```rust
egui::Frame::new()
    .stroke(egui::Stroke::new(1.0, theme::BORDER))
    .corner_radius(6)
    .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 12 })
    .show(ui, |ui| {
        ui.set_width(CARD_WIDTH - 26.0);
        ui.vertical_centered(|ui| { /* icon / title / badge cluster */ });
        ui.add_space(8.0);
        /* full-width catalog actions: let width = ui.available_width(); */
    });
```

Rows of cards use `ui_kit::top_row`, never `ui.horizontal` (§3).

## 10. Self-audit before handoff

Run against your own diff; any hit is a defect to fix, not a style choice:

```text
rg "ui\.button|egui::Button|Checkbox|Slider|DragValue|CollapsingHeader|ui\.heading|Color32::from_rgb|set_style|all_styles_mut" <touched view files>
rg "add_space\((1[3-9]|[2-9][0-9])" <touched view files>   # >12 needs a named const
```

Then confirm, line by line: outer container owns the width (§2) · fields are
caption-stacks or a justified Grid (§3) · one primary action, rightmost (§5) ·
rhythm only from §4 · strings via `tr` + helpers (§6) · lists scroll, footers
don't (§2) · no §7 items. Finish with the touched crate's fmt/check/clippy/test
per the root `AGENTS.md` §4. Do not restyle existing views beyond the request.
