# Refactor de archivos grandes

Criterio del listado principal: archivos Rust con **≥ 2000 líneas** (sin JSON ni artefactos de datos).
Escaneo inicial: 2026-12-20. Objetivo: dividir por responsabilidad en módulos más pequeños, conservando lógica y API pública.

## Listado principal (Rust ≥ 2000 líneas)

| Archivo | Líneas | Estado |
|---|---:|---|
| `crates/engine-3d/src/engine3d/config_3d/model_animation.rs` | 8527 | Pendiente |
| `apps/editor/src/editor/ui/entity_properties_modal.rs` | 3827 | Pendiente |
| `apps/editor/src/editor/host.rs` | 3584 | Pendiente |
| `apps/editor/src/editor/texture_upscale.rs` | 3358 | Pendiente |
| `crates/engine-3d/src/engine3d/config_3d/worldgen/mod.rs` | 3291 | Pendiente |
| `apps/editor/src/editor/ui/assistant_chat.rs` | 2836 | Pendiente |
| `crates/engine-3d/src/engine3d/water.rs` | 2723 | Pendiente |
| `apps/editor/src/editor/ui/hud_editor_modal.rs` | 2565 | Pendiente |
| `apps/editor/src/editor/app/events.rs` | 2419 | Pendiente |
| `crates/engine-3d/src/engine3d/texture.rs` | 2403 | Pendiente |
| `crates/core/src/scripting/script_engine.rs` | 2266 | Hecho (w1) |
| `apps/editor/src/editor/hud_editor.rs` | 2192 | Pendiente |
| `apps/editor/src/editor/save/manifest.rs` | 2123 | Pendiente |
| `crates/core/src/player_ui/config.rs` | 2102 | Hecho (w2) |
| `crates/vulkan/src/gpu/memory.rs` | 2040 | Hecho (w11) |
| `crates/engine-3d/src/engine3d/host.rs` | 2019 | Pendiente |
| `crates/engine-3d/src/engine3d/config_3d/entity_textures.rs` | 2002 | Pendiente |

