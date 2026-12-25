# AGENTS.md — `rai-engine-ui` (`crates/ui/`)

- egui UI shared by editor and launcher: theme/palette, widgets, accordion, numeric drafts, texture upload, embedded UI catalogs (`i18n`). Depends on `rai-engine-core` (fonts) and `rai-engine-vulkan` (upload).
- Reuse the widget catalog; no ad-hoc restyling. UI state stays in the consuming app.
- **Spatial layout (mandatory):** before adding/changing a widget, theme token or layout helper, load skill `egui-spatial-layout-design` (§0/§2/§8).
- Hand-painting (`allocate_exact_size`/painter) is allowed only here (`widgets/<component>.rs`, `theme.rs`, `accordion.rs`). New widgets take a width (`*_sized` / `ui.available_width()`), use `theme::*` colors only, and get a row in the `components/mod.rs` doc table.
