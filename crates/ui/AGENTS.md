# AGENTS.md — `rai-engine-ui` (`crates/ui/`)

## Role
- egui UI shared by editor and launcher: theme/palette, widgets, accordion, numeric drafts, egui texture upload and the embedded UI catalogs (`i18n`).
- Depends on `rai-engine-core` (embedded fonts) and `rai-engine-vulkan` (GPU upload).

## Rules
- Reuse the widget catalog; do not restyle views ad hoc.
- **Spatial layout (mandatory):** before adding/changing a widget, theme token or layout helper, load skill `egui-spatial-layout-design` (`.opencode/skills/egui-spatial-layout-design/SKILL.md`), §0/§2/§8. Hand-painting (`allocate_exact_size`/painter) lives only in this crate (`widgets/<component>.rs`, internally `theme.rs`/`accordion.rs`); views in editor/launcher compose with the catalog, they never paint or restyle controls ad hoc. New widgets take a width (`*_sized` / `ui.available_width()`), use `theme::*` colors only, and get a row in the `components/mod.rs` doc table.
- Keep UI state in the consuming app (editor/launcher), not in this crate.
- `unsafe` only with documented invariants; never mutate process env at runtime; GPU textures use `GpuBuffer`/`GpuImage` deferred retirement (no direct handle destruction).
- Quality: `cargo check -p rai-engine-ui` / `cargo clippy -p rai-engine-ui --all-targets -- -D warnings`.
