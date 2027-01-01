//! Registro de modelos importados por `model_id`.

mod entry;
mod packs;
mod paths;
mod session_artifacts;
#[cfg(test)]
mod tests;

pub use entry::{ImportedModelEntry, ImportedModelRegistry};
pub use packs::{
    MODEL_PACK_RECORD_VERSION, ModelPackPartRecord, ModelPackRecord, build_model_pack_record,
    detect_model_pack, is_pack_sidecar, load_pack_record, pack_part_asset_name, pack_part_infos,
    pack_sidecar_path, persist_pack_installed_assets, persist_pack_installed_assets_in,
    save_pack_record,
};
pub use paths::{
    ENHANCED_GLB_SUFFIX, available_tier_assets, enhanced_glb_file_name, enhanced_glb_path_for_id,
    generate_model_id, imported_models_dir, is_model_variant_key, mirror_source_file,
    missing_upper_tiers, model_id_from_enhanced_glb_path, normalize_source_key, pick_tier_asset,
    raiasset_path_for_id, raiasset_path_for_tier, relative_manifest_path_for,
    relative_raiasset_manifest_path, relative_source_manifest_path, remove_tier_assets_except,
    resolve_manifest_asset_path, resolve_raiasset_on_disk, source_fingerprint, source_models_dir,
    tier_headers_stale, tier_raiasset_file_name, tier_side_from_file_name, variant_source_key,
};
pub use session_artifacts::{
    cleanup_session_artifacts, drain_session_artifacts, track_session_artifact,
};
