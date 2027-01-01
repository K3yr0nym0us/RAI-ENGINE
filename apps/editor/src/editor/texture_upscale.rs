//! Texture Upscale plugin window state: per-model texture PACK summary,
//! background pack queue and before/after pack review.
//!
//! Flow (card #46, pack model): pick an imported 3D model -> a general
//! summary of its texture pack (count + highest tier, e.g. "Textures up
//! to 2K") -> "Generate next tier" enqueues one sub-job per embedded
//! texture (each doubled to its own next tier, parts already at 4096 are
//! skipped and counted as done) -> closing the window never cancels
//! queued/running packs -> when the whole pack finishes, an independent
//! review window shows before/after images per part -> Accept pack
//! (background worker; the UI thread never blocks on it) writes ALL
//! enhanced images into an anchored copy
//! (`<model_id>.enhanced.glb` in the engine's imported-models cache) and
//! re-imports FROM THAT COPY so the engine re-bakes the same model's
//! tiers; the user's source `.glb` is never written. Reject deletes
//! every temporary PNG and leaves every GLB untouched.
//!
//! There is no separate per-model texture list in the current pipeline:
//! textures live embedded in the source GLB and the baked `.raiasset` tiers
//! are produced from it, so replacing the embedded image + re-import is
//! the real insertion path (a loose PNG file would be ignored by the
//! engine). Only embedded-GLB images support Accept; external `.gltf`
//! images and unsupported formats are listed as unsupported.

mod glb;
mod preview;
mod state;
#[cfg(test)]
mod tests;
mod types;
mod worker;

pub use glb::{apply_pack_to_glb, extract_rgba, list_model_textures, replace_glb_embedded_image};
pub use preview::pixels_are_all_transparent_black;
pub use state::TextureUpscaleState;
pub use types::{
    FinishedPart, JobRecord, JobState, ModelTextureInfo, PackRecord, PackReview, PackReviewItem,
    PackState, PackSummary, available_model_categories, ensure_selection_in_filter,
    filtered_model_entries, next_tier_for, pack_button_enabled, pack_part_caption, pack_summary,
    resolve_source_path, target_dimensions, tier_label, vram_budget_cap_mb, vram_budget_label,
    vram_budget_options_mb, vram_mb_from_gpu,
};
