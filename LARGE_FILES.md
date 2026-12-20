# Refactor de archivos grandes

Criterio: archivos Rust pendientes con **≥ 1000 líneas** (sin JSON ni artefactos de datos).
Objetivo: dividir por responsabilidad en módulos más pequeños, conservando lógica y API pública.

`config_3d/model_animation.rs` ya fue dividido en módulos menores. Quedan los siguientes archivos pendientes:

Sin archivos pendientes ≥ 1500 líneas: los 11 listados fueron divididos en módulos más pequeños.

## Archivos entre 1000 y 1499 líneas (23)

| Archivo | Líneas |
|---|---:|
| `crates/engine-2d/src/engine2d/engine/load_proyect.rs` | 1478 |
| `crates/engine-2d/src/engine2d/config_2d/player_ui/hud.rs` | 1473 |
| `crates/engine-3d/src/engine3d/config_3d/model_asset/skeleton.rs` | 1375 |
| `crates/engine-2d/src/engine2d/vulkan/renderer.rs` | 1370 |
| `crates/engine-3d/src/engine3d/mesh.rs` | 1357 |
| `crates/engine-3d/src/engine3d/config_3d/directional_light.rs` | 1258 |
| `apps/editor/src/editor/ui/sidebar_right/particles.rs` | 1245 |
| `apps/editor/src/editor/worldgen.rs` | 1205 |
| `apps/editor/src/editor/modal_window.rs` | 1193 |
| `apps/editor/src/editor/visual_script.rs` | 1181 |
| `apps/editor/src/editor/world.rs` | 1167 |
| `plugins/worldgen/src/planner.rs` | 1165 |
| `crates/engine-2d/src/engine2d/config_2d.rs` | 1155 |
| `apps/editor/src/editor/app/mod.rs` | 1149 |
| `crates/engine-3d/src/engine3d/assets/bake.rs` | 1126 |
| `apps/editor/src/editor/ui/plugins_modal.rs` | 1066 |
| `crates/engine-3d/tests/humanoid_retarget_accessories.rs` | 1063 |
| `apps/editor/src/editor/save/pack.rs` | 1055 |
| `crates/engine-2d/src/engine2d/host.rs` | 1047 |
| `crates/engine-3d/src/engine3d/ipc/events.rs` | 1046 |
| `crates/engine-3d/src/engine3d/engine/commands/entities.rs` | 1036 |
| `crates/engine-3d/src/engine3d/config_3d/static_model_cache/preload.rs` | 1022 |
| `crates/engine-3d/src/engine3d/assets/registry.rs` | 1014 |
