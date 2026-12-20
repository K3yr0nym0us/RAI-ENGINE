# Refactor de archivos grandes

Criterio: archivos Rust pendientes con **≥ 2000 líneas** (sin JSON ni artefactos de datos).
Objetivo: dividir por responsabilidad en módulos más pequeños, conservando lógica y API pública.

| Archivo | Líneas |
|---|---:|
| `crates/engine-3d/src/engine3d/config_3d/model_animation.rs` | 8527 |

`config_3d/model_animation.rs` (8527) queda pospuesto al final de `engine-3d`.
