//! Bake de modelos CPU → `.raiasset` binario.

mod mesh;
mod pool;
mod prepare;
#[cfg(test)]
mod tests;
mod texture;

#[cfg(test)]
pub(crate) use pool::bake_threads;
pub(crate) use pool::install_bake_pool;
pub use prepare::{
    PreparedBake, bake_to_raiasset, build_bake_input, build_bake_input_for_tier,
    current_importer_version,
};

#[cfg(test)]
use mesh::{LOD_MIN_VERTICES, bake_static_lods, optimize_part_gpu_order};
#[cfg(test)]
use texture::{TextureSemantic, texture_to_rtex};
