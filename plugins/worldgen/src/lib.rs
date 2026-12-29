//! `rai_worldgen` — generación procedural de mundos 3D para RAI-ENGINE.
//!
//! Crate independiente del motor (lógica pura, sin Vulkan/egui/winit):
//!
//! - [`config`]: esquema de configuración con límites de dimensiones, resolución,
//!   features activables y cantidades máximas por elemento.
//! - [`seed`]: seeds deterministas por dominio y RNG determinista.
//! - [`noise`]: ruido procedural determinista (ver `THIRD_PARTY_NOTICES.md`).
//! - `field` (F2+): heightfield + SDF + carving (terreno, agua, cuevas).
//! - `mesher` (F2+): Marching Cubes con normales por gradiente.
//! - `chunks` (F2+): pipeline de chunks con Y-layer pruning.
//! - [`biomes`] / [`splat`]: regiones por porcentaje, nieve en cumbres, splat RGBA.
//! - [`plugin_ffi`]: fachada C ABI (`rai_worldgen.dll`, ABI v3).
//!
//! Contrato de determinismo: toda la generación es función pura de
//! `(seed, config)`. No hay estado global, relojes ni entropía externa.
//! Solo se permiten operaciones de punto flotante de orden fijo (sin
//! reducciones paralelas no deterministas).

pub mod biomes;
pub mod chunks;
pub mod config;
pub mod field;
pub mod mesher;
pub mod noise;
mod parallel;
pub mod planner;
pub mod plugin_ffi;
pub mod scale;
pub mod scatter;
pub mod seed;
pub mod splat;
pub mod water;
