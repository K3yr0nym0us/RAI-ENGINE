# AGENTS.md — `rai-engine-ui` (`crates/ui/`)

## Role
- egui UI shared by editor and launcher: theme/palette, widgets, accordion, numeric drafts, egui texture upload and the embedded UI catalogs (`i18n`).
- Depends on `rai-engine-core` (embedded fonts) and `rai-engine-vulkan` (GPU upload).

## Rules
- Reuse the widget catalog; do not restyle views ad hoc.
- Keep UI state in the consuming app (editor/launcher), not in this crate.
- Quality: `cargo check -p rai-engine-ui` / `cargo clippy -p rai-engine-ui --all-targets -- -D warnings`.
