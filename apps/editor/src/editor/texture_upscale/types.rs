use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// One texture of a model, as listed in the plugin window.
#[derive(Debug, Clone)]
pub struct ModelTextureInfo {
    /// Index into the glTF `images` array.
    pub index: usize,
    /// Display label (image name or owning material/slot).
    pub label: String,
    pub width: u32,
    pub height: u32,
    /// Standard tier side covering this texture (`tier_covering(max)`).
    pub tier_side: u32,
    /// True when the image lives in the GLB binary chunk (Accept path).
    pub embedded: bool,
}

/// Lifecycle of one queued enhancement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running { percent: u32 },
    AwaitingReview,
    Accepted,
    Rejected,
    Failed(String),
    Cancelled,
}

/// User-facing record of one queued part (sub-job) of a pack.
#[derive(Debug, Clone)]
pub struct JobRecord {
    pub id: u64,
    pub pack_id: Option<u64>,
    pub texture_label: String,
    pub state: JobState,
    pub(super) cancel: Arc<AtomicBool>,
}

/// Lifecycle of a whole texture-pack generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackState {
    Queued,
    Running,
    AwaitingReview,
    Accepted,
    Rejected,
    Failed(String),
    Cancelled,
}

/// One finished part held inside a pack until the whole pack completes.
pub struct FinishedPart {
    pub label: String,
    pub image_index: usize,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub temp_png: PathBuf,
    pub before: egui::ColorImage,
    pub after: egui::ColorImage,
    /// Center square crop at native resolution (the "100%" review mode).
    pub crop_before: egui::ColorImage,
    pub crop_after: egui::ColorImage,
}

/// Aggregate record of one "generate next tier" pack job.
pub struct PackRecord {
    pub id: u64,
    pub model_name: String,
    pub entry_path: String,
    /// Embedded textures in the pack (upgradable + already-at-4096).
    pub total: usize,
    /// Completed parts (already-at-4096 skipped parts count from the
    /// start + finished sub-jobs).
    pub done: usize,
    pub sub_job_ids: Vec<u64>,
    pub current_label: Option<String>,
    /// Phase percent of the running part (10 preparing, 50 inference).
    pub current_percent: u32,
    pub state: PackState,
    pub finished: Vec<FinishedPart>,
}

/// One texture of a finished pack in the review window.
pub struct PackReviewItem {
    pub label: String,
    pub image_index: usize,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub temp_png: PathBuf,
    pub before: egui::ColorImage,
    pub after: egui::ColorImage,
    /// Center square crop at native resolution (the "100%" review mode).
    pub crop_before: egui::ColorImage,
    pub crop_after: egui::ColorImage,
}

/// A finished pack waiting for the Accept/Reject decision (all or nothing).
pub struct PackReview {
    pub pack_id: u64,
    pub model_name: String,
    pub glb_path: PathBuf,
    /// Engine `model_id` of the model: anchors the enhanced copy Accept
    /// writes, so the re-import re-bakes this same model.
    pub model_id: Option<String>,
    pub entry_path: String,
    pub entry_name: String,
    pub entry_category: Option<String>,
    pub items: Vec<PackReviewItem>,
}

/// General summary of a model's embedded texture pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PackSummary {
    /// Embedded textures (the pack members).
    pub embedded_count: usize,
    /// Embedded textures below the 4096 ceiling (one sub-job each).
    pub upgradable_count: usize,
    /// Embedded textures already at 4096 (skipped, counted as done).
    pub already_max_count: usize,
    /// General pack tier: highest covering tier among embedded textures
    /// (0 when the pack has no embedded textures).
    pub general_tier: u32,
    /// Next standard tier above the general tier (None at the 4096 ceiling).
    pub next_tier: Option<u32>,
}

/// Computes the pack summary from the model's texture list: the general
/// tier is the highest tier covering any embedded texture (the same
/// `tier_covering(max(w,h))` the per-texture listing used).
#[must_use]
pub fn pack_summary(textures: &[ModelTextureInfo]) -> super::PackSummary {
    let embedded: Vec<&ModelTextureInfo> = textures
        .iter()
        .filter(|info| info.embedded && info.width > 0 && info.height > 0)
        .collect();
    let general_tier = embedded
        .iter()
        .map(|info| info.tier_side)
        .max()
        .unwrap_or(0);
    let upgradable_count = embedded
        .iter()
        .filter(|info| next_tier_for(info).is_some())
        .count();
    super::PackSummary {
        embedded_count: embedded.len(),
        upgradable_count,
        already_max_count: embedded.len() - upgradable_count,
        general_tier,
        next_tier: rai_plugin_api::texture_upscale::next_tier_side(general_tier),
    }
}

/// Short tier label for summaries: 512 → "512", 1024 → "1K", 2048 → "2K",
/// 4096 → "4K"; any other side renders raw.
#[must_use]
pub fn tier_label(side: u32) -> String {
    match side {
        512 => "512".to_string(),
        1024 => "1K".to_string(),
        2048 => "2K".to_string(),
        4096 => "4K".to_string(),
        other => other.to_string(),
    }
}

/// Categories present among the given entries, in library tab order,
/// normalized with the library's own `ModelCategory::of` (models without
/// a valid category fall back to Object, like the model library).
#[must_use]
pub fn available_model_categories(
    entries: &[crate::editor::assets::AssetEntry],
) -> Vec<crate::editor::ui::model_library_modal::ModelCategory> {
    use crate::editor::ui::model_library_modal::ModelCategory;
    const ORDER: [ModelCategory; 7] = [
        ModelCategory::Character,
        ModelCategory::Environment,
        ModelCategory::Object,
        ModelCategory::Weapon,
        ModelCategory::Projectile,
        ModelCategory::Animal,
        ModelCategory::Creature,
    ];
    ORDER
        .into_iter()
        .filter(|category| {
            entries
                .iter()
                .any(|entry| ModelCategory::of(entry) == *category)
        })
        .collect()
}

/// Entries visible under a category filter (`None` = All).
#[must_use]
pub fn filtered_model_entries(
    entries: &[crate::editor::assets::AssetEntry],
    category: Option<crate::editor::ui::model_library_modal::ModelCategory>,
) -> Vec<crate::editor::assets::AssetEntry> {
    use crate::editor::ui::model_library_modal::ModelCategory;
    entries
        .iter()
        .filter(|entry| category.is_none_or(|c| ModelCategory::of(entry) == c))
        .cloned()
        .collect()
}

/// Selection after a filter change: the previous selection when still in
/// the filtered list, else the first entry (or `None` when empty).
#[must_use]
pub fn ensure_selection_in_filter(
    selected: Option<&str>,
    filtered: &[crate::editor::assets::AssetEntry],
) -> Option<String> {
    match selected {
        Some(path) if filtered.iter().any(|entry| entry.path == path) => Some(path.to_string()),
        _ => filtered.first().map(|entry| entry.path.clone()),
    }
}

/// Whether the single "Generate next tier" button is enabled.
#[must_use]
pub const fn pack_button_enabled(
    summary: &PackSummary,
    plugin_ready: bool,
    pack_busy: bool,
) -> bool {
    plugin_ready && !pack_busy && summary.upgradable_count > 0
}

/// Caption of one part in the review window: name + dimensions before→after.
#[must_use]
pub fn pack_part_caption(label: &str, src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> String {
    format!("{label} ({src_w}×{src_h} → {dst_w}×{dst_h})")
}

/// Fixed VRAM budget steps (MiB) offered by the budget select.
const VRAM_BUDGET_STEPS_MB: [u32; 13] = [
    512, 1024, 2048, 3072, 4096, 6144, 8192, 10240, 12288, 16384, 20480, 24576, 32768,
];

/// Largest selectable VRAM budget (MiB) for a detected total: floor(80% of
/// the total detected VRAM). 0 when the total is unknown.
#[must_use]
pub fn vram_budget_cap_mb(total_mb: u64) -> u32 {
    let capped = total_mb.saturating_mul(4) / 5;
    u32::try_from(capped).unwrap_or(u32::MAX)
}

/// Budget options (MiB) for a detected VRAM total: `0` (Auto) first, then the
/// fixed steps that fit under the 80% cap.
#[must_use]
pub fn vram_budget_options_mb(total_mb: u64) -> Vec<u32> {
    let cap = super::vram_budget_cap_mb(total_mb);
    let mut options = vec![0];
    options.extend(VRAM_BUDGET_STEPS_MB.iter().copied().filter(|&mb| mb <= cap));
    options
}

/// Language-neutral label for an explicit budget: whole GiB as `N GB`,
/// anything else as `N MB` (e.g. `512 MB`).
#[must_use]
pub fn vram_budget_label(mb: u32) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

/// VRAM (MiB) that actually sizes tiles: the detected total in Auto, or the
/// explicit budget clamped to the 80% cap (defense in depth against a stale
/// stored budget).
pub(super) fn effective_vram_mb(total_mb: u64, budget_mb: u32) -> u64 {
    if budget_mb == 0 {
        total_mb
    } else {
        u64::from(budget_mb).min(u64::from(super::vram_budget_cap_mb(total_mb)))
    }
}

/// Detected VRAM in MiB from the Vulkan physical device memory heaps
/// (device-local heaps summed). 0 when nothing device-local is reported;
/// callers treat 0 as unknown and stay conservative.
#[must_use]
pub fn vram_mb_from_gpu(gpu: &rai_engine_vulkan::SharedGpu) -> u64 {
    // # Safety: `gpu` owns a live instance and physical device handle.
    let props = unsafe {
        gpu.instance()
            .get_physical_device_memory_properties(gpu.physical_device())
    };
    let mut total: u64 = 0;
    for i in 0..props.memory_heap_count {
        let heap = &props.memory_heaps[i as usize];
        if heap.flags.contains(ash::vk::MemoryHeapFlags::DEVICE_LOCAL) {
            total += heap.size;
        }
    }
    total / (1024 * 1024)
}

/// Resolves a model entry path to a disk path (absolute, or relative to
/// the project extract dir when present).
#[must_use]
pub fn resolve_source_path(entry_path: &str, extract_dir: Option<&Path>) -> PathBuf {
    let path = PathBuf::from(entry_path);
    if path.is_absolute() {
        return path;
    }
    if let Some(dir) = extract_dir
        && !dir.as_os_str().is_empty()
    {
        let candidate = dir.join(&path);
        if candidate.exists() {
            return candidate;
        }
    }
    path
}

/// Target size for a tier side, preserving the source aspect ratio.
#[must_use]
pub fn target_dimensions(src_width: u32, src_height: u32, tier_side: u32) -> (u32, u32) {
    let longest = src_width.max(src_height).max(1);
    let scale = tier_side.min(4096) as f32 / longest as f32;
    let dw = ((src_width as f32 * scale).round() as u32).clamp(1, 4096);
    let dh = ((src_height as f32 * scale).round() as u32).clamp(1, 4096);
    (dw, dh)
}

/// Next tier for one texture: the standard tier above its covering tier,
/// or `None` at the 4096 ceiling (the pack flow doubles every part).
#[must_use]
pub fn next_tier_for(info: &ModelTextureInfo) -> Option<u32> {
    rai_plugin_api::texture_upscale::next_tier_side(info.tier_side)
}
