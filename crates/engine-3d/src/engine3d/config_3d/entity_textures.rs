//! Tier global de texturas: selección de variantes GLB por tope de resolución,
//! LOD por distancia y reparto del tope a todos los arrays de texturas.

mod catalog;
mod job;
mod repack;
mod runtime;
mod slots;
#[cfg(test)]
mod tests;

pub use catalog::{
    MaterialTexturesCatalog, bootstrap_entity_model_textures, catalog_gltf_embedded_textures,
};
pub use job::{
    DeferredEntityRefresh, DeferredRelink, TerrainTierQueue, TextureTierRepackJob,
    TextureTierRepackModel, TierApplyTiming,
};
pub use runtime::{apply_graphics_settings_from_world_wire, default_texture_detail_near_m};
pub use slots::MaterialSlot;
pub(crate) use slots::slot_side_debug;
