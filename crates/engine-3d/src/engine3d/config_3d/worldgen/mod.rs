//! Consumidor del plugin de generación de terreno en el `State` del engine.
//!
//! División de responsabilidades (contrato del plan):
//! - **La DLL (`rai-worldgen`) produce**: densidad, Marching Cubes, chunks,
//!   splats. No hay ninguna lógica de generación en el engine.
//! - **El engine consume**: subida a GPU con presupuesto por frame (el scan y
//!   el mesh CPU van en el hilo `rai-worldgen`), entidades ECS, eventos de
//!   progreso y limpieza.
//!
//! El flujo es: `world_gen_set_library_path` (ruta de la DLL instalada por el
//! editor) → `world_gen_set_config` (JSON camelCase, sin crear el mundo) →
//! `world_gen_start` → el hilo `rai-worldgen` crea el handle (`wg_world_create`),
//! barre columnas y meshea; `worldgen_tick` drena CPU, sube GPU
//! (`CHUNKS_PER_FRAME`) y coloca scatter (`PLACEMENTS_PER_FRAME`) → eventos
//! `world_gen_*` hacia el editor. Las fotos de terreno las decodifica el hilo
//! `rai-terrain-prep` en paralelo; el tick las sube a GPU en cuanto están
//! listas, sin bloquear nunca el hilo principal al arrancar la generación.

pub mod abi;
pub mod loader;
pub mod types;
pub mod worker;

pub use types::CHUNKS_PER_FRAME;

mod blueprint_ops;
mod bounds;
mod commands;
pub mod ground_blend;
pub(crate) use blueprint_ops::BlueprintPatch;
mod ground_cover;
mod ground_cover_lod;
mod ground_cover_meshes;
mod lifecycle;
mod lod;
mod rescue;
mod scatter_placement;
mod scatter_queue;
mod splat;
mod terrain_prep;
mod tick;
mod upload;

// Reexport interno para que init.rs/engine.rs construyan el campo.
pub use types::WorldgenState as StateWorldgenState;

pub use bounds::dedupe_pending;
pub use lod::finalize_pending;
pub use lod::{TERRAIN_LOD1_MIN_DISTANCE_M, TERRAIN_LOD2_MIN_DISTANCE_M, terrain_lod_for_distance};
pub use terrain_prep::PreparedTerrainTierLayer;
#[cfg(test)]
pub(crate) use terrain_prep::decode_terrain_layers;
pub mod surface;
pub(crate) use terrain_prep::{terrain_detail_fade, terrain_layer_code, terrain_normals_enabled};

#[cfg(test)]
use bounds::{
    chunk_columns_for_bounds, chunk_grid_size, chunk_touches_changed_bounds,
    clip_chunk_to_world_bounds, config_with_bounds, generated_footprint, generation_area,
    generator_world_radius, scene_offset,
};
#[cfg(test)]
use commands::{WgBoundsLite, WgConfigLite, WgResolutionLite};
#[cfg(test)]
use lod::chunk_vertex_aabb;
#[cfg(test)]
use splat::{clamp_chunk_uvs, splat_tile_xy};
#[cfg(test)]
use terrain_prep::{prepare_terrain_layer, terrain_prep_pending, terrain_prep_should_launch};
#[cfg(test)]
pub(super) use types::{GenerationArea, PendingChunk};
#[cfg(test)]
mod cave_walk_tests;
#[cfg(test)]
mod pacing_tests;
#[cfg(test)]
pub mod terrain_material_tests;
#[cfg(test)]
mod tests;
