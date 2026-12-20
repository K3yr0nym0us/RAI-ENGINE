// �� Primitivas de malla exclusivas del modo 3D ��������������������������������

mod geometry;
mod gltf_load;
mod texture_prep;
mod types;

pub use geometry::{
    GROUND_CHECKER_TILES_PER_UV, GROUND_PLANE_MESH_EXTENT, aabb_y_extent_score,
    create_ground_plane, estimate_forward_xz_from_positions, estimate_mesh_forward_xz,
    forward_xz_from_node_world, normalize_vertices_height_feet_pivot,
    recenter_vertices_to_local_feet, resolve_mesh_forward_xz, transform_aabb_corners_for_play,
    upright_quat_from_vertices_bounds, vertex_local_bounds,
};
pub use gltf_load::{
    load_gltf_cpu_from_file, load_gltf_preview_from_file, load_model_file, preload_model_cpu_bundle,
};
pub use texture_prep::{
    full_res_gltf_material_texture, prepare_cpu_parts_textures_for_gpu, upgrade_gltf_part_textures,
};
pub use types::{
    CpuModelLod, CpuModelMeshPart, LoadedModelMesh, ModelPreloadCpuBundle, ModelPreloadOptions,
};

// Needed so `uniform_normalize_tests` (`use super::*;`) can resolve names that
// lived at file scope in the original single-file module.
#[cfg(test)]
pub(super) use std::collections::HashMap;
#[cfg(test)]
pub(super) use std::sync::Arc;

#[cfg(test)]
pub(super) use crate::engine3d::config_3d::model_asset::{self, MaterialTextureCpu};
#[cfg(test)]
pub(super) use geometry::{uniform_height_centered, uniform_height_feet_pivot};
#[cfg(test)]
pub(super) use texture_prep::{MaterialPbrMaps, gltf_material_pbr_maps};

#[cfg(test)]
#[path = "tests.rs"]
pub mod uniform_normalize_tests;
