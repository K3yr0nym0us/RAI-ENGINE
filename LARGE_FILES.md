# Refactor de archivos grandes

Criterio: archivos Rust pendientes con **≥ 2000 líneas** (sin JSON ni artefactos de datos).
Objetivo: dividir por responsabilidad en módulos más pequeños, conservando lógica y API pública.

| Archivo | Líneas |
|---|---:|
| `crates/engine-3d/src/engine3d/config_3d/model_animation.rs` | 8527 |
| `apps/editor/src/editor/ui/entity_properties_modal.rs` | 3827 |
| `apps/editor/src/editor/host.rs` | 3584 |
| `apps/editor/src/editor/texture_upscale.rs` | 3358 |
| `apps/editor/src/editor/ui/assistant_chat.rs` | 2836 |
| `apps/editor/src/editor/ui/hud_editor_modal.rs` | 2565 |
| `apps/editor/src/editor/app/events.rs` | 2419 |
| `apps/editor/src/editor/hud_editor.rs` | 2192 |
| `apps/editor/src/editor/save/manifest.rs` | 2123 |

`config_3d/model_animation.rs` (8527) queda pospuesto al final de `engine-3d`.
