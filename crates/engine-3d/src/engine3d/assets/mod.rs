//! Pipeline de assets importados (.raiasset) en el motor 3D.

pub mod asset_discovery;
pub mod bake;
pub mod bcn;
pub mod bundled;
pub mod bundled_environment_models;
pub mod image_decode;
pub mod import;
pub mod library_cook;
pub mod load;
pub mod model_asset_blob;
pub mod model_radius;
mod pack_import;
pub mod raptor_bake;
pub mod registry;
#[cfg(test)]
mod scene_stream_bench;
pub mod shape_texture;
pub mod split;
#[cfg(test)]
pub(crate) mod test_log;
pub mod texture_work;
pub mod tier_bake;
pub mod weapon_demo_models;
#[cfg(test)]
mod worldgen_bench;

pub use registry::{ImportedModelEntry, ImportedModelRegistry};
