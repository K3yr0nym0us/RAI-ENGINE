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
//! images and `.fbx` models are listed as unsupported.

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::{Value, json};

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
    cancel: Arc<AtomicBool>,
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
pub fn pack_summary(textures: &[ModelTextureInfo]) -> PackSummary {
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
    PackSummary {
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

/// Everything the background worker needs, captured at enqueue time.
struct JobSpec {
    id: u64,
    disk_path: PathBuf,
    image_index: usize,
    model_name: String,
    model_id: Option<String>,
    texture_label: String,
    entry_path: String,
    entry_name: String,
    entry_category: Option<String>,
    dst_width: u32,
    dst_height: u32,
    tile_side: u32,
    sharpen_x100: i32,
    plugin_path: PathBuf,
    cancel: Arc<AtomicBool>,
}

enum WorkerCmd {
    Enqueue(Box<JobSpec>),
    Cancel(u64),
    /// Async texture listing for a selected model (file IO on the worker,
    /// never on the UI thread).
    ListTextures {
        entry_path: String,
        disk_path: PathBuf,
    },
    /// Async pack accept: temp PNG reads + GLB rebuild/write to the
    /// anchored copy on the worker, never on the UI thread. Handled
    /// inline by the worker loop (like listings); it never enters the
    /// upscale job queue, so a queued `Cancel` can never target it.
    AcceptPack {
        pack_id: u64,
        source_glb: PathBuf,
        copy_path: PathBuf,
        items: Vec<(usize, PathBuf)>,
        reimport_entry: (String, String, Option<String>),
        source_entry_path: String,
    },
}

struct PreviewData {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

struct ReviewData {
    job_id: u64,
    model_name: String,
    model_id: Option<String>,
    texture_label: String,
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
    backend: String,
    temp_png: PathBuf,
    glb_path: PathBuf,
    image_index: usize,
    entry_path: String,
    entry_name: String,
    entry_category: Option<String>,
    before: PreviewData,
    after: PreviewData,
    crop_before: PreviewData,
    crop_after: PreviewData,
}

enum WorkerEvent {
    Progress {
        id: u64,
        percent: u32,
    },
    TexturesListed {
        entry_path: String,
        result: Result<Vec<ModelTextureInfo>, String>,
    },
    Finished(Box<ReviewData>),
    Failed {
        id: u64,
        message: String,
    },
    Cancelled {
        id: u64,
    },
    /// The worker finished storing the enhanced copy (temps already
    /// deleted there); `poll` finishes the review and queues the
    /// reimport entry for `EditorApp` to send.
    PackAccepted {
        pack_id: u64,
        copy_path: PathBuf,
        reimport_entry: (String, String, Option<String>),
        source_entry_path: String,
    },
    /// The worker could not store the pack; nothing was written and
    /// the temps survive, so the review stays pending for Reject.
    PackAcceptFailed {
        pack_id: u64,
        message: String,
    },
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
    let cap = vram_budget_cap_mb(total_mb);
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
fn effective_vram_mb(total_mb: u64, budget_mb: u32) -> u64 {
    if budget_mb == 0 {
        total_mb
    } else {
        u64::from(budget_mb).min(u64::from(vram_budget_cap_mb(total_mb)))
    }
}

/// State of the Texture Upscale window and its background queue.
pub struct TextureUpscaleState {
    pub open: bool,
    pub review_open: bool,
    /// Detected VRAM in MiB (0 = unknown -> conservative tiles).
    pub vram_mb: u64,
    /// Explicit VRAM budget in MiB for tile sizing (0 = Auto: use the
    /// detected total). Session-only, never persisted.
    pub vram_budget_mb: u32,
    pub selected_model: Option<String>,
    pub textures: Vec<ModelTextureInfo>,
    pub textures_error: Option<String>,
    /// True while the selected model's listing runs on the worker.
    pub textures_loading: bool,
    /// Per-model listing cache (entry path -> textures or error), filled
    /// by the worker so re-selecting a model is instant and IO-free.
    pub textures_cache: HashMap<String, (Vec<ModelTextureInfo>, Option<String>)>,
    /// Category filter index for the model combo (0 = All).
    pub category_index: usize,
    /// Measured content height for the dynamic window height.
    pub content_height: f32,
    /// Measured content height for the dynamic progress window height.
    pub progress_content_height: f32,
    /// Whether the independent progress modal is shown.
    pub progress_open: bool,
    /// Pack shown by the progress modal (latest generated/active pack).
    pub progress_pack_id: Option<u64>,
    /// Pack for which the progress modal was auto-reopened with the main
    /// window (prevents fighting the user's X close every frame).
    pub progress_auto_pack: Option<u64>,
    pub jobs: Vec<JobRecord>,
    pub packs: Vec<PackRecord>,
    pub reviews: Vec<PackReview>,
    /// egui texture handles for the review window, keyed by
    /// (pack_id, image_index); die with its context (cleared on close,
    /// like the model library).
    pub review_textures: HashMap<(u64, usize), (egui::TextureHandle, egui::TextureHandle)>,
    /// egui handles for the center-crop ("100%") review pair, keyed like
    /// `review_textures`; cleared/retained together with the full handles.
    pub review_crop_textures: HashMap<(u64, usize), (egui::TextureHandle, egui::TextureHandle)>,
    /// Review viewer mode: `false` = full images, `true` = center 100% crop.
    /// Session preference only; intentionally NOT reset per pack (unlike
    /// `review_page`).
    pub review_crop: bool,
    /// Divider position (0..1) of each review split viewer, keyed like
    /// `review_textures`; cleared/retained together with the handles.
    pub review_split: HashMap<(u64, usize), f32>,
    /// Page shown by the paginated review viewer (one texture per page);
    /// reset when a pack enters review and clamped against its length in
    /// the view.
    pub review_page: usize,
    pub backend_name: Option<String>,
    /// Pack failure messages waiting to be logged to the editor console
    /// exactly once by `EditorApp::ui` (this state has no console access).
    pending_console_errors: Vec<String>,
    /// Pack whose accept IO runs on the worker (review stays open with
    /// Accept/Reject disabled) until `poll` drains the outcome.
    pub accepting_pack: Option<u64>,
    /// Completed accepts waiting for `EditorApp::ui` to send the
    /// `load_model_asset` reimport exactly once (copy path, name,
    /// category), mirroring `pending_console_errors`.
    pending_reimports: Vec<(String, String, Option<String>)>,
    /// Accept failure messages waiting to be logged to the editor
    /// console exactly once by `EditorApp::ui`.
    pending_accept_errors: Vec<String>,
    cmd_tx: Option<Sender<WorkerCmd>>,
    event_rx: Option<Receiver<WorkerEvent>>,
    next_job_id: u64,
    next_pack_id: u64,
}

impl Default for TextureUpscaleState {
    fn default() -> Self {
        Self {
            open: false,
            review_open: false,
            vram_mb: 0,
            vram_budget_mb: 0,
            selected_model: None,
            textures: Vec::new(),
            textures_error: None,
            textures_loading: false,
            textures_cache: HashMap::new(),
            category_index: 0,
            content_height: 0.0,
            progress_content_height: 0.0,
            progress_open: false,
            progress_pack_id: None,
            progress_auto_pack: None,
            jobs: Vec::new(),
            packs: Vec::new(),
            reviews: Vec::new(),
            review_textures: HashMap::new(),
            review_crop_textures: HashMap::new(),
            review_crop: false,
            review_split: HashMap::new(),
            review_page: 0,
            backend_name: None,
            pending_console_errors: Vec::new(),
            accepting_pack: None,
            pending_reimports: Vec::new(),
            pending_accept_errors: Vec::new(),
            cmd_tx: None,
            event_rx: None,
            next_job_id: 1,
            next_pack_id: 1,
        }
    }
}

impl TextureUpscaleState {
    /// Tile side budget for the current VRAM detection and explicit budget
    /// (Auto reproduces the detected-total bands exactly).
    #[must_use]
    pub fn tile_side(&self) -> u32 {
        let effective_mb = effective_vram_mb(self.vram_mb, self.vram_budget_mb);
        rai_plugin_api::texture_upscale::tile_side_for_vram_mb(effective_mb)
    }

    /// Selects a model without any file IO on the UI thread: cached
    /// listings apply instantly; uncached ones are requested from the
    /// worker (`TexturesListed` fills the cache and, if still selected,
    /// the visible list).
    pub fn select_model(&mut self, entry_path: &str, extract_dir: Option<&Path>) {
        self.selected_model = Some(entry_path.to_string());
        if let Some((textures, error)) = self.textures_cache.get(entry_path) {
            self.textures = textures.clone();
            self.textures_error = error.clone();
            self.textures_loading = false;
            return;
        }
        self.textures = Vec::new();
        self.textures_error = None;
        self.textures_loading = true;
        self.ensure_worker();
        let disk = resolve_source_path(entry_path, extract_dir);
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::ListTextures {
                entry_path: entry_path.to_string(),
                disk_path: disk,
            });
        }
    }

    /// Pack shown by the progress modal: the tracked pack in any state
    /// (so its terminal phase stays visible there), else the most recent
    /// active one. Failure details go to the editor console instead
    /// (see `take_pending_console_errors`).
    #[must_use]
    pub fn progress_pack(&self) -> Option<&PackRecord> {
        self.progress_pack_id
            .and_then(|id| self.packs.iter().find(|pack| pack.id == id))
            .or_else(|| self.active_pack())
    }

    /// The pack currently generating (queued/running), preferring the
    /// progress modal's pack; falls back to the most recent active pack.
    #[must_use]
    pub fn active_pack(&self) -> Option<&PackRecord> {
        self.progress_pack_id
            .and_then(|id| self.packs.iter().find(|pack| pack.id == id))
            .filter(|pack| matches!(pack.state, PackState::Queued | PackState::Running))
            .or_else(|| {
                self.packs
                    .iter()
                    .rev()
                    .find(|pack| matches!(pack.state, PackState::Queued | PackState::Running))
            })
    }

    /// Applies a category filter change: filters the entries, keeps the
    /// selection when still visible, otherwise selects the first entry of
    /// the new filter (or none). Selection goes through the async cache
    /// path (no synchronous IO).
    pub fn set_category_filter(
        &mut self,
        entries: &[crate::editor::assets::AssetEntry],
        category: Option<crate::editor::ui::model_library_modal::ModelCategory>,
        extract_dir: Option<&Path>,
    ) {
        let filtered = filtered_model_entries(entries, category);
        match ensure_selection_in_filter(self.selected_model.as_deref(), &filtered) {
            Some(path) if self.selected_model.as_deref() != Some(path.as_str()) => {
                self.select_model(&path, extract_dir);
            }
            Some(_) => {}
            None => {
                self.selected_model = None;
                self.textures = Vec::new();
                self.textures_error = None;
                self.textures_loading = false;
            }
        }
    }

    /// Whether a pack for this model entry is queued or running.
    #[must_use]
    pub fn pack_busy_for(&self, entry_path: &str) -> bool {
        self.packs.iter().any(|pack| {
            pack.entry_path == entry_path
                && matches!(pack.state, PackState::Queued | PackState::Running)
        })
    }

    /// Enqueues a whole-pack generation: one sequential sub-job per
    /// upgradable embedded texture (each doubled to its own next tier);
    /// parts already at 4096 are skipped and counted as done from the
    /// start. Returns the pack id, or `None` when nothing is upgradable
    /// or a pack for this model is already in flight.
    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_pack(
        &mut self,
        source_disk_path: PathBuf,
        model_name: String,
        entry_path: String,
        entry_name: String,
        entry_category: Option<String>,
        plugin_path: PathBuf,
        model_id: Option<String>,
    ) -> Option<u64> {
        let summary = pack_summary(&self.textures);
        if summary.upgradable_count == 0 || self.pack_busy_for(&entry_path) {
            return None;
        }
        self.ensure_worker();
        let pack_id = self.next_pack_id;
        self.next_pack_id += 1;
        // Collect the upgradable parts first (owned), then enqueue: the
        // loop borrow of self.textures must end before &mut self calls.
        let parts: Vec<(usize, String, u32, u32, u32, u32)> = self
            .textures
            .iter()
            .filter(|info| info.embedded && info.width > 0)
            .filter_map(|info| {
                let tier = next_tier_for(info)?; // None at 4096: skipped.
                let (dw, dh) = target_dimensions(info.width, info.height, tier);
                Some((
                    info.index,
                    info.label.clone(),
                    info.width,
                    info.height,
                    dw,
                    dh,
                ))
            })
            .collect();
        let mut sub_job_ids = Vec::new();
        for (index, label, _sw, _sh, dw, dh) in parts {
            let sub_id = self.enqueue_one(
                Some(pack_id),
                source_disk_path.clone(),
                index,
                model_name.clone(),
                model_id.clone(),
                label,
                entry_path.clone(),
                entry_name.clone(),
                entry_category.clone(),
                dw,
                dh,
                plugin_path.clone(),
            );
            sub_job_ids.push(sub_id);
        }
        let current_label = sub_job_ids.first().and_then(|first| {
            self.jobs
                .iter()
                .find(|job| job.id == *first)
                .map(|job| job.texture_label.clone())
        });
        self.progress_pack_id = Some(pack_id);
        self.packs.push(PackRecord {
            id: pack_id,
            model_name,
            entry_path,
            total: summary.embedded_count,
            done: summary.already_max_count,
            sub_job_ids,
            current_label,
            current_percent: 0,
            state: PackState::Queued,
            finished: Vec::new(),
        });
        Some(pack_id)
    }

    /// Enqueues one part on the background worker. Returns the job id.
    #[allow(clippy::too_many_arguments)]
    fn enqueue_one(
        &mut self,
        pack_id: Option<u64>,
        source_disk_path: PathBuf,
        image_index: usize,
        model_name: String,
        model_id: Option<String>,
        texture_label: String,
        entry_path: String,
        entry_name: String,
        entry_category: Option<String>,
        dst_width: u32,
        dst_height: u32,
        plugin_path: PathBuf,
    ) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let spec = JobSpec {
            id,
            disk_path: source_disk_path,
            image_index,
            model_name: model_name.clone(),
            model_id,
            texture_label: texture_label.clone(),
            entry_path,
            entry_name,
            entry_category,
            dst_width,
            dst_height,
            tile_side: self.tile_side(),
            sharpen_x100: 35,
            plugin_path,
            cancel: Arc::clone(&cancel),
        };
        self.jobs.push(JobRecord {
            id,
            pack_id,
            texture_label,
            state: JobState::Queued,
            cancel,
        });
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::Enqueue(Box::new(spec)));
        }
        id
    }

    /// Cancels a whole pack: flags every sub-job (queued ones are dropped
    /// by the worker, the running one is killed between phases) and
    /// deletes the temporary PNGs of parts already finished.
    pub fn cancel_pack(&mut self, pack_id: u64) {
        let Some(pack) = self.packs.iter_mut().find(|pack| pack.id == pack_id) else {
            return;
        };
        if !matches!(pack.state, PackState::Queued | PackState::Running) {
            return;
        }
        pack.state = PackState::Cancelled;
        pack.current_label = None;
        pack.current_percent = 0;
        for part in pack.finished.drain(..) {
            let _ = std::fs::remove_file(&part.temp_png);
        }
        let sub_ids = pack.sub_job_ids.clone();
        for sub_id in sub_ids {
            self.cancel_sub_job(sub_id);
        }
        // Cancelling closes the progress modal and returns to the model
        // selection view (`progress_pack_id` is left alone: the cancelled
        // pack no longer counts as active and the next enqueue overwrites it).
        self.progress_open = false;
        self.progress_auto_pack = None;
        self.open = true;
    }

    /// Flags one sub-job cancelled (worker drops/kills it) and records it.
    fn cancel_sub_job(&mut self, id: u64) {
        for job in &mut self.jobs {
            if job.id == id && matches!(job.state, JobState::Queued | JobState::Running { .. }) {
                job.cancel.store(true, Ordering::Relaxed);
                job.state = JobState::Cancelled;
            }
        }
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::Cancel(id));
        }
    }

    /// Fails a pack from a part failure: cancels siblings and deletes the
    /// finished parts' temporaries (the GLB stays untouched).
    fn fail_pack(&mut self, pack_id: u64, message: String) {
        let sub_ids = {
            let Some(pack) = self.packs.iter_mut().find(|pack| pack.id == pack_id) else {
                return;
            };
            if matches!(pack.state, PackState::Cancelled | PackState::Failed(_)) {
                return;
            }
            pack.state = PackState::Failed(message.clone());
            pack.current_label = None;
            pack.current_percent = 0;
            for part in pack.finished.drain(..) {
                let _ = std::fs::remove_file(&part.temp_png);
            }
            pack.sub_job_ids.clone()
        };
        // Queued only past the idempotency guard above, so sibling part
        // failures for the same pack never duplicate the console error.
        self.pending_console_errors.push(message);
        for sub_id in sub_ids {
            self.cancel_sub_job(sub_id);
        }
    }

    /// Takes the queued pack failure messages for the editor console.
    pub fn take_pending_console_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_console_errors)
    }

    /// Takes the completed accepts waiting for their `load_model_asset`
    /// reimport (copy path, name, category) to be sent by `EditorApp`.
    pub fn take_pending_reimports(&mut self) -> Vec<(String, String, Option<String>)> {
        std::mem::take(&mut self.pending_reimports)
    }

    /// Takes the queued accept failure messages for the editor console.
    pub fn take_pending_accept_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_accept_errors)
    }

    /// Drains worker events (called every editor frame and by both
    /// Texture Upscale windows when they render).
    pub fn poll(&mut self) {
        // Drain first, mutate after: holding &self.event_rx across the loop
        // would block &mut self helpers such as fail_pack.
        let events: Vec<WorkerEvent> = match &self.event_rx {
            Some(rx) => rx.try_iter().collect(),
            None => return,
        };
        for event in events {
            match event {
                WorkerEvent::TexturesListed { entry_path, result } => {
                    let (textures, error) = match result {
                        Ok(textures) => (textures, None),
                        Err(message) => (Vec::new(), Some(message)),
                    };
                    self.textures_cache
                        .insert(entry_path.clone(), (textures.clone(), error.clone()));
                    if self.selected_model.as_deref() == Some(entry_path.as_str()) {
                        self.textures = textures;
                        self.textures_error = error;
                        self.textures_loading = false;
                    }
                }
                WorkerEvent::Progress { id, percent } => {
                    let pack_id = self
                        .jobs
                        .iter_mut()
                        .find(|job| job.id == id)
                        .and_then(|job| {
                            if matches!(job.state, JobState::Queued | JobState::Running { .. }) {
                                job.state = JobState::Running { percent };
                            }
                            job.pack_id
                        });
                    let label = self
                        .jobs
                        .iter()
                        .find(|job| job.id == id)
                        .map(|job| job.texture_label.clone());
                    if let (Some(pack_id), Some(label)) = (pack_id, label)
                        && let Some(pack) = self.packs.iter_mut().find(|pack| pack.id == pack_id)
                        && matches!(pack.state, PackState::Queued | PackState::Running)
                    {
                        pack.state = PackState::Running;
                        pack.current_label = Some(label);
                        pack.current_percent = percent;
                    }
                }
                WorkerEvent::Finished(data) => {
                    self.backend_name = Some(data.backend.clone());
                    let pack_id = self
                        .jobs
                        .iter_mut()
                        .find(|job| job.id == data.job_id)
                        .and_then(|job| {
                            job.state = JobState::AwaitingReview;
                            job.pack_id
                        });
                    let Some(pack_id) = pack_id else {
                        // Part without a pack (legacy path): discard temp.
                        let _ = std::fs::remove_file(&data.temp_png);
                        continue;
                    };
                    let pack = self.packs.iter_mut().find(|pack| pack.id == pack_id);
                    let Some(pack) = pack else {
                        let _ = std::fs::remove_file(&data.temp_png);
                        continue;
                    };
                    if matches!(pack.state, PackState::Cancelled | PackState::Failed(_)) {
                        let _ = std::fs::remove_file(&data.temp_png);
                        continue;
                    }
                    pack.done += 1;
                    pack.current_percent = 0;
                    pack.finished.push(FinishedPart {
                        label: data.texture_label.clone(),
                        image_index: data.image_index,
                        src_width: data.src_width,
                        src_height: data.src_height,
                        dst_width: data.dst_width,
                        dst_height: data.dst_height,
                        temp_png: data.temp_png.clone(),
                        before: preview_to_color_image(&data.before),
                        after: preview_to_color_image(&data.after),
                        crop_before: preview_to_color_image(&data.crop_before),
                        crop_after: preview_to_color_image(&data.crop_after),
                    });
                    if pack.done >= pack.total {
                        // Whole pack done: build the pack review (all parts
                        // or nothing). The review is an independent native
                        // window: it opens even with the plugin window closed.
                        let finished: Vec<FinishedPart> = std::mem::take(&mut pack.finished);
                        self.reviews.push(PackReview {
                            pack_id,
                            model_name: data.model_name.clone(),
                            glb_path: data.glb_path.clone(),
                            model_id: data.model_id.clone(),
                            entry_path: data.entry_path.clone(),
                            entry_name: data.entry_name.clone(),
                            entry_category: data.entry_category.clone(),
                            items: finished
                                .into_iter()
                                .map(|part| PackReviewItem {
                                    label: part.label,
                                    image_index: part.image_index,
                                    src_width: part.src_width,
                                    src_height: part.src_height,
                                    dst_width: part.dst_width,
                                    dst_height: part.dst_height,
                                    temp_png: part.temp_png,
                                    before: part.before,
                                    after: part.after,
                                    crop_before: part.crop_before,
                                    crop_after: part.crop_after,
                                })
                                .collect(),
                        });
                        pack.state = PackState::AwaitingReview;
                        pack.current_label = None;
                        self.review_page = 0;
                        // The review window takes over: the progress modal
                        // closes and the main window does not reopen.
                        self.progress_open = false;
                        self.progress_auto_pack = None;
                        self.review_open = true;
                    } else {
                        // Next part in sequence becomes the current one.
                        pack.current_label = pack.sub_job_ids.iter().find_map(|sub_id| {
                            self.jobs
                                .iter()
                                .find(|job| {
                                    job.id == *sub_id && matches!(job.state, JobState::Queued)
                                })
                                .map(|job| job.texture_label.clone())
                        });
                    }
                }
                WorkerEvent::Failed { id, message } => {
                    let pack_id = self
                        .jobs
                        .iter_mut()
                        .find(|job| job.id == id)
                        .and_then(|job| {
                            if !matches!(job.state, JobState::Cancelled) {
                                job.state = JobState::Failed(message.clone());
                            }
                            job.pack_id
                        });
                    if let Some(pack_id) = pack_id {
                        self.fail_pack(pack_id, message);
                    }
                }
                WorkerEvent::Cancelled { id } => {
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                        job.state = JobState::Cancelled;
                    }
                }
                WorkerEvent::PackAccepted {
                    pack_id,
                    copy_path,
                    reimport_entry,
                    source_entry_path,
                } => {
                    // Only the accept this state started may finish; a
                    // stale outcome (no interlock path produces one)
                    // is dropped instead of finishing a foreign review.
                    // `finish_pack_review` is idempotent when the
                    // review was already closed/superseded, so a
                    // mid-accept X close still completes safely and
                    // the reimport below is still queued.
                    if self.accepting_pack == Some(pack_id) {
                        self.accepting_pack = None;
                        // La copia anclada es artefacto de esta sesión: al
                        // cerrar limpio se borra con el resto de la caché
                        // de importados que quemó la sesión.
                        rai_engine_3d::assets::registry::track_session_artifact(&copy_path);
                        // The cached listing still describes the
                        // pre-enhancement source; dropping it makes the
                        // next selection re-list the enhanced copy (and
                        // a later enhance run extracts from that copy,
                        // compounding).
                        self.textures_cache.remove(&source_entry_path);
                        self.textures_cache.remove(&reimport_entry.0);
                        self.finish_pack_review(pack_id, PackState::Accepted);
                        self.pending_reimports.push(reimport_entry);
                    }
                }
                WorkerEvent::PackAcceptFailed { pack_id, message } => {
                    if self.accepting_pack == Some(pack_id) {
                        self.accepting_pack = None;
                        // Review and temps stay untouched (the worker
                        // wrote nothing), so the user can still Reject.
                        self.pending_accept_errors.push(message);
                    }
                }
            }
        }
    }

    /// Drops cached egui handles (the review window context died).
    pub fn clear_review_textures(&mut self) {
        self.review_textures.clear();
        self.review_crop_textures.clear();
        self.review_split.clear();
        self.review_page = 0;
    }

    /// Starts accepting a pack in the background: snapshots the owned
    /// job params and hands every heavy IO (temp PNG reads, GLB parse /
    /// decode / rebuild, sibling-temp write + rename into the model's
    /// anchored enhanced copy, `<model_id>.enhanced.glb` in the
    /// imported-models cache) to the worker, returning immediately so
    /// the UI thread never freezes on a large model. The source `.glb`
    /// is only read, never written. Parts already at 4096 were never
    /// replaced and stay as they were.
    ///
    /// `poll` drains the outcome: on success it finishes the review
    /// and queues the COPY entry in `pending_reimports` for
    /// `EditorApp` to send as `load_model_asset` (this state owns no
    /// engine command channel); on failure nothing was written, the
    /// temps survive for a later Reject, and the error is queued in
    /// `pending_accept_errors`. Only cheap validation fails here: no
    /// pending review, no registered `model_id`, or an accept already
    /// in flight.
    pub fn start_accept_pack(&mut self, pack_id: u64) -> Result<(), String> {
        if self.accepting_pack.is_some() {
            return Err("ya se está aceptando un pack".to_string());
        }
        let Some(index) = self.reviews.iter().position(|r| r.pack_id == pack_id) else {
            return Err("pack review no longer pending".to_string());
        };
        // Owned snapshot first: only paths and strings cross to the
        // worker thread, never file bytes.
        let (glb_path, model_id, entry_path, entry_name, entry_category, items) = {
            let review = &self.reviews[index];
            let Some(model_id) = review.model_id.clone().filter(|id| !id.is_empty()) else {
                return Err(
                    "el modelo no tiene model_id registrado; no se puede aceptar sin anclar la copia"
                        .to_string(),
                );
            };
            (
                review.glb_path.clone(),
                model_id,
                review.entry_path.clone(),
                review.entry_name.clone(),
                review.entry_category.clone(),
                review
                    .items
                    .iter()
                    .map(|item| (item.image_index, item.temp_png.clone()))
                    .collect::<Vec<(usize, PathBuf)>>(),
            )
        };
        let copy_path = rai_engine_3d::assets::registry::enhanced_glb_path_for_id(&model_id);
        let reimport_entry = (
            copy_path.to_string_lossy().into_owned(),
            entry_name,
            entry_category,
        );

        self.ensure_worker();
        self.accepting_pack = Some(pack_id);
        let sent =
            self.cmd_tx
                .as_ref()
                .expect("worker ensured above")
                .send(WorkerCmd::AcceptPack {
                    pack_id,
                    source_glb: glb_path,
                    copy_path,
                    items,
                    reimport_entry,
                    source_entry_path: entry_path,
                });
        match sent {
            Ok(()) => Ok(()),
            Err(_) => {
                self.accepting_pack = None;
                Err("el hilo de mejora de texturas no está disponible".to_string())
            }
        }
    }

    /// Reject pack: delete every temporary PNG; the GLB is not touched.
    /// A no-op while that pack's background accept is in flight: the
    /// worker owns the temps until its outcome lands in `poll`, and
    /// rejecting now would race its cleanup and overwrite the outcome.
    pub fn reject_pack(&mut self, pack_id: u64) {
        if self.accepting_pack == Some(pack_id) {
            return;
        }
        if let Some(index) = self.reviews.iter().position(|r| r.pack_id == pack_id) {
            for item in &self.reviews[index].items {
                let _ = std::fs::remove_file(&item.temp_png);
            }
        }
        self.finish_pack_review(pack_id, PackState::Rejected);
    }

    /// Closes a pack review: forgets it, drops its cached egui handles,
    /// marks the pack and its sub-jobs, and closes the review window when
    /// no pack remains pending.
    fn finish_pack_review(&mut self, pack_id: u64, outcome: PackState) {
        if let Some(index) = self.reviews.iter().position(|r| r.pack_id == pack_id) {
            self.reviews.remove(index);
        }
        self.review_textures.retain(|(id, _), _| *id != pack_id);
        self.review_crop_textures
            .retain(|(id, _), _| *id != pack_id);
        self.review_split.retain(|(id, _), _| *id != pack_id);
        // The next pending pack (if any) becomes the reviewed one: start
        // its pagination at the first texture.
        self.review_page = 0;
        let sub_ids: Vec<u64> = self
            .packs
            .iter()
            .find(|pack| pack.id == pack_id)
            .map(|pack| pack.sub_job_ids.clone())
            .unwrap_or_default();
        if let Some(pack) = self.packs.iter_mut().find(|pack| pack.id == pack_id) {
            pack.state = outcome.clone();
            pack.current_label = None;
        }
        let job_state = match outcome {
            PackState::Accepted => JobState::Accepted,
            _ => JobState::Rejected,
        };
        for job in &mut self.jobs {
            if sub_ids.contains(&job.id) {
                job.state = job_state.clone();
            }
        }
        if self.reviews.is_empty() {
            self.review_open = false;
        }
    }

    fn ensure_worker(&mut self) {
        if self.cmd_tx.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = channel::<WorkerCmd>();
        let (event_tx, event_rx) = channel::<WorkerEvent>();
        std::thread::Builder::new()
            .name("texture-upscale".to_string())
            .spawn(move || run_worker(cmd_rx, event_tx))
            .expect("hilo de texture-upscale");
        self.cmd_tx = Some(cmd_tx);
        self.event_rx = Some(event_rx);
    }
}

fn run_worker(cmd_rx: Receiver<WorkerCmd>, event_tx: Sender<WorkerEvent>) {
    let mut queue: VecDeque<JobSpec> = VecDeque::new();
    loop {
        if queue.is_empty() {
            match cmd_rx.recv() {
                Ok(WorkerCmd::Enqueue(spec)) => queue.push_back(*spec),
                Ok(WorkerCmd::Cancel(id)) => {
                    let _ = event_tx.send(WorkerEvent::Cancelled { id });
                }
                Ok(WorkerCmd::ListTextures {
                    entry_path,
                    disk_path,
                }) => process_listing(entry_path, &disk_path, &event_tx),
                Ok(WorkerCmd::AcceptPack {
                    pack_id,
                    source_glb,
                    copy_path,
                    items,
                    reimport_entry,
                    source_entry_path,
                }) => process_accept(
                    pack_id,
                    &source_glb,
                    &copy_path,
                    &items,
                    reimport_entry,
                    source_entry_path,
                    &event_tx,
                ),
                Err(_) => return,
            }
            continue;
        }
        // Drain pending commands so queued cancellations land promptly.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCmd::Enqueue(spec) => queue.push_back(*spec),
                WorkerCmd::Cancel(id) => {
                    if let Some(pos) = queue.iter().position(|s| s.id == id) {
                        let _ = queue.remove(pos);
                        let _ = event_tx.send(WorkerEvent::Cancelled { id });
                    }
                }
                WorkerCmd::ListTextures {
                    entry_path,
                    disk_path,
                } => process_listing(entry_path, &disk_path, &event_tx),
                WorkerCmd::AcceptPack {
                    pack_id,
                    source_glb,
                    copy_path,
                    items,
                    reimport_entry,
                    source_entry_path,
                } => process_accept(
                    pack_id,
                    &source_glb,
                    &copy_path,
                    &items,
                    reimport_entry,
                    source_entry_path,
                    &event_tx,
                ),
            }
        }
        let Some(spec) = queue.pop_front() else {
            continue;
        };
        run_job(&spec, &event_tx);
    }
}

/// Runs one async texture listing on the worker and reports it back.
fn process_listing(entry_path: String, disk_path: &Path, event_tx: &Sender<WorkerEvent>) {
    let result = list_model_textures(disk_path);
    let _ = event_tx.send(WorkerEvent::TexturesListed { entry_path, result });
}

/// Runs one accept job on the worker: reads every temp PNG, rebuilds
/// the GLB into the anchored copy via [`apply_pack_to_glb`] (source
/// read-only; the whole replaced GLB is built in memory — a streaming
/// rewrite is out of scope) and, only on success, deletes the temps
/// exactly once before reporting. Any failure (unreadable temp,
/// zero-content PNG, unsupported GLB shape, IO) happens before a
/// single byte is written to the copy: source, copy and temps stay
/// untouched so the review can still Reject.
fn process_accept(
    pack_id: u64,
    source_glb: &Path,
    copy_path: &Path,
    items: &[(usize, PathBuf)],
    reimport_entry: (String, String, Option<String>),
    source_entry_path: String,
    event_tx: &Sender<WorkerEvent>,
) {
    let outcome = (|| -> Result<(), String> {
        let mut replacements: Vec<(usize, Vec<u8>)> = Vec::new();
        for (image_index, temp_png) in items {
            let png = std::fs::read(temp_png)
                .map_err(|error| format!("no se pudo leer la textura temporal: {error}"))?;
            replacements.push((*image_index, png));
        }
        let refs: Vec<(usize, &[u8])> = replacements
            .iter()
            .map(|(index, bytes)| (*index, bytes.as_slice()))
            .collect();
        apply_pack_to_glb(source_glb, copy_path, &refs)?;
        for (_, temp_png) in items {
            let _ = std::fs::remove_file(temp_png);
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            let _ = event_tx.send(WorkerEvent::PackAccepted {
                pack_id,
                copy_path: copy_path.to_path_buf(),
                reimport_entry,
                source_entry_path,
            });
        }
        Err(message) => {
            let _ = event_tx.send(WorkerEvent::PackAcceptFailed { pack_id, message });
        }
    }
}

fn run_job(spec: &JobSpec, event_tx: &Sender<WorkerEvent>) {
    let id = spec.id;
    if spec.cancel.load(Ordering::Relaxed) {
        let _ = event_tx.send(WorkerEvent::Cancelled { id });
        return;
    }
    match execute_job(spec, event_tx) {
        Ok(()) => {}
        Err(JobFailure::Cancelled) => {
            let _ = event_tx.send(WorkerEvent::Cancelled { id });
        }
        Err(JobFailure::Failed(message)) => {
            let _ = event_tx.send(WorkerEvent::Failed { id, message });
        }
    }
}

enum JobFailure {
    Cancelled,
    Failed(String),
}

/// Deletes its file on drop unless disarmed. Guards the worker's enhanced
/// temp PNG between creation and handoff: a failed write, a dead event
/// channel or a panic before the `Finished` event is sent must not leave
/// the file behind. Once the event is accepted the receiver owns cleanup
/// (Accept/Reject/fail/cancel paths), so the guard is disarmed.
struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn execute_job(spec: &JobSpec, event_tx: &Sender<WorkerEvent>) -> Result<(), JobFailure> {
    let plugin = rai_plugin_host::LoadedTextureUpscale::load(&spec.plugin_path)
        .map_err(JobFailure::Failed)?;
    let backend = plugin.backend_name();
    let (src_rgba, src_w, src_h) =
        extract_rgba(&spec.disk_path, spec.image_index).map_err(JobFailure::Failed)?;
    let event_sink = event_tx.clone();
    let job_id = spec.id;
    let outcome = plugin.upscale(
        &rai_plugin_host::UpscaleRequest {
            rgba: &src_rgba,
            src_width: src_w,
            src_height: src_h,
            dst_width: spec.dst_width,
            dst_height: spec.dst_height,
            tile_side: spec.tile_side,
            sharpen_x100: spec.sharpen_x100,
        },
        &spec.cancel,
        &move |percent: u32| {
            let _ = event_sink.send(WorkerEvent::Progress {
                id: job_id,
                percent,
            });
        },
    );
    let enhanced = match outcome {
        Ok(enhanced) => enhanced,
        Err(error) => {
            if spec.cancel.load(Ordering::Relaxed) {
                return Err(JobFailure::Cancelled);
            }
            return Err(JobFailure::Failed(error));
        }
    };
    // The bundled x2 model writes the next tier directly; fit only when a
    // backend returns a different size (e.g. an older/other implementation).
    // This resize is only a fit-to-tier step; the enhancement is the model's.
    let pixels = fit_to_tier(
        &enhanced.pixels,
        enhanced.width,
        enhanced.height,
        spec.dst_width,
        spec.dst_height,
    )
    .map_err(JobFailure::Failed)?;
    // Last seam before the temp PNG exists: an all-zero enhanced image must
    // fail the job here, never reach a review (or, worse, an Accept). The
    // plugin guards its own output too; this covers an older plugin binary
    // still installed. `fit_to_tier` preserves zeros (exact-size passthrough
    // and Triangle weights are non-negative), so checking the fitted pixels
    // also catches a zero backend output.
    if pixels_are_all_transparent_black(&pixels) {
        return Err(JobFailure::Failed(format!(
            "la salida mejorada de «{}» es transparente negra en todos los píxeles; el backend no produjo contenido",
            spec.texture_label
        )));
    }
    // Temporary PNG: deleted on Reject, consumed on Accept.
    let temp_dir = std::env::temp_dir().join("rai-texture-upscale");
    std::fs::create_dir_all(&temp_dir).map_err(|error| JobFailure::Failed(error.to_string()))?;
    let temp_png = temp_dir.join(format!("job-{}.png", spec.id));
    let png_bytes =
        encode_png_rgba(&pixels, spec.dst_width, spec.dst_height).map_err(JobFailure::Failed)?;
    // Armed before the write: a failed/partial write (or any early return
    // or panic below) deletes the temp file instead of orphaning it.
    let mut temp_guard = TempFileGuard::new(temp_png.clone());
    std::fs::write(&temp_png, &png_bytes).map_err(|error| JobFailure::Failed(error.to_string()))?;

    // Center 100% crop pair for the review's crop mode, computed here while
    // both the source and the fitted enhanced pixels are still alive.
    let (crop_before, crop_after) = make_crop_pair(
        &src_rgba,
        src_w,
        src_h,
        &pixels,
        spec.dst_width,
        spec.dst_height,
    );

    let sent = event_tx.send(WorkerEvent::Finished(Box::new(ReviewData {
        job_id: spec.id,
        model_name: spec.model_name.clone(),
        model_id: spec.model_id.clone(),
        texture_label: spec.texture_label.clone(),
        src_width: src_w,
        src_height: src_h,
        dst_width: spec.dst_width,
        dst_height: spec.dst_height,
        backend,
        temp_png,
        glb_path: spec.disk_path.clone(),
        image_index: spec.image_index,
        entry_path: spec.entry_path.clone(),
        entry_name: spec.entry_name.clone(),
        entry_category: spec.entry_category.clone(),
        before: make_preview(&src_rgba, src_w, src_h),
        after: make_preview(&pixels, spec.dst_width, spec.dst_height),
        crop_before,
        crop_after,
    })));
    // Accepted by the UI thread: it now owns the temp PNG (deleted on
    // Accept/Reject/fail/cancel). On channel failure the armed guard
    // deletes the file when this function returns.
    if sent.is_ok() {
        temp_guard.disarm();
    }
    Ok(())
}

/// `true` when every byte is zero, i.e. every pixel is transparent black
/// `(0,0,0,0)`. Such an enhanced texture renders black/invisible, so it is
/// rejected as failed backend output instead of being offered for Accept.
#[must_use]
pub fn pixels_are_all_transparent_black(rgba: &[u8]) -> bool {
    rgba.iter().all(|&byte| byte == 0)
}

/// Fits enhanced pixels to the exact requested tier size when the backend
/// returned a different size (no-op when they already match).
fn fit_to_tier(
    pixels: &[u8],
    width: u32,
    height: u32,
    dst_width: u32,
    dst_height: u32,
) -> Result<Vec<u8>, String> {
    if width == dst_width && height == dst_height {
        return Ok(pixels.to_vec());
    }
    let buffer = image::ImageBuffer::from_raw(width, height, pixels.to_vec())
        .ok_or_else(|| "los píxeles mejorados no coinciden con sus dimensiones".to_string())?;
    let resized = image::DynamicImage::ImageRgba8(buffer).resize_exact(
        dst_width,
        dst_height,
        image::imageops::FilterType::Triangle,
    );
    Ok(resized.to_rgba8().into_raw())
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

// ---------------------------------------------------------------------------
// GLB / glTF reading and replacement
// ---------------------------------------------------------------------------

struct GlbFile {
    json: Value,
    bin: Vec<u8>,
}

fn parse_glb(bytes: &[u8]) -> Result<GlbFile, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return Err("el archivo no es un .glb (magic glTF ausente)".to_string());
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().expect("header"));
    if version != 2 {
        return Err(format!(
            "versión GLB {version} no soportada (se esperaba 2)"
        ));
    }
    let (mut json, mut bin) = (None, Vec::new());
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let chunk_len =
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("chunk")) as usize;
        let chunk_type = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .expect("chunk type"),
        );
        let start = offset + 8;
        let end = (start + chunk_len).min(bytes.len());
        match chunk_type {
            0x4E4F_534A => {
                json = Some(
                    serde_json::from_slice::<Value>(&bytes[start..end])
                        .map_err(|error| format!("JSON del GLB inválido: {error}"))?,
                );
            }
            0x004E_4942 => bin = bytes[start..end].to_vec(),
            _ => {}
        }
        offset = start + chunk_len;
    }
    let Some(json) = json else {
        return Err("el GLB no tiene chunk JSON".to_string());
    };
    Ok(GlbFile { json, bin })
}

fn build_glb(json: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(json).expect("serializar JSON del GLB");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin_bytes = bin.to_vec();
    while !bin_bytes.len().is_multiple_of(4) {
        bin_bytes.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin_bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin_bytes);
    out
}

fn image_format_from_mime(mime: &str) -> Option<image::ImageFormat> {
    match mime {
        "image/png" => Some(image::ImageFormat::Png),
        "image/jpeg" => Some(image::ImageFormat::Jpeg),
        "image/webp" => Some(image::ImageFormat::WebP),
        _ => None,
    }
}

fn image_dimensions(bytes: &[u8], mime: Option<&str>) -> Result<(u32, u32), String> {
    let reader = match mime.and_then(image_format_from_mime) {
        Some(format) => image::ImageReader::with_format(Cursor::new(bytes), format),
        None => image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| error.to_string())?,
    };
    reader
        .into_dimensions()
        .map_err(|error| format!("no se pudieron leer las dimensiones de la imagen: {error}"))
}

fn decode_rgba(bytes: &[u8], mime: Option<&str>) -> Result<(Vec<u8>, u32, u32), String> {
    let reader = match mime.and_then(image_format_from_mime) {
        Some(format) => image::ImageReader::with_format(Cursor::new(bytes), format),
        None => image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| error.to_string())?,
    };
    let image = reader
        .decode()
        .map_err(|error| format!("no se pudo decodificar la imagen: {error}"))?;
    let (w, h) = (image.width(), image.height());
    Ok((image.to_rgba8().into_raw(), w, h))
}

fn encode_png_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let buffer = image::ImageBuffer::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "los píxeles no coinciden con las dimensiones".to_string())?;
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| format!("no se pudo codificar el PNG temporal: {error}"))?;
    Ok(out)
}

/// Labels from material slots: image index -> "Material name (base color)".
fn material_labels(json: &Value) -> HashMap<usize, Vec<String>> {
    let mut labels: HashMap<usize, Vec<String>> = HashMap::new();
    let Some(textures) = json.get("textures").and_then(Value::as_array) else {
        return labels;
    };
    let Some(materials) = json.get("materials").and_then(Value::as_array) else {
        return labels;
    };
    let slot_names: &[(&str, &str)] = &[
        ("baseColorTexture", "base color"),
        ("metallicRoughnessTexture", "metallic roughness"),
    ];
    for (mat_idx, material) in materials.iter().enumerate() {
        let mat_name = material
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("Material {}", mat_idx + 1));
        let mut push_slot = |container: &Value, key: &str, slot: &str| {
            let Some(tex_idx) = container
                .get(key)
                .and_then(|t| t.get("index"))
                .and_then(Value::as_u64)
            else {
                return;
            };
            let Some(source) = textures
                .get(tex_idx as usize)
                .and_then(|t| t.get("source"))
                .and_then(Value::as_u64)
            else {
                return;
            };
            labels
                .entry(source as usize)
                .or_default()
                .push(format!("{mat_name} ({slot})"));
        };
        if let Some(pbr) = material.get("pbrMetallicRoughness") {
            for (key, slot) in slot_names {
                push_slot(pbr, key, slot);
            }
        }
        push_slot(material, "normalTexture", "normal");
        push_slot(material, "emissiveTexture", "emissive");
        push_slot(material, "occlusionTexture", "occlusion");
    }
    labels
}

fn texture_label(json: &Value, index: usize, labels: &HashMap<usize, Vec<String>>) -> String {
    if let Some(name) = json
        .get("images")
        .and_then(|images| images.get(index))
        .and_then(|image| image.get("name"))
        .and_then(Value::as_str)
        && !name.is_empty()
    {
        return name.to_string();
    }
    match labels.get(&index) {
        Some(entries) if !entries.is_empty() => entries[0].clone(),
        _ => format!("Texture {}", index + 1),
    }
}

/// Lists the textures of a model source (`.glb` embedded or `.gltf`).
///
/// # Errors
/// Unsupported containers (`.fbx`) and unreadable files return a readable
/// message for the window hint.
pub fn list_model_textures(source_path: &Path) -> Result<Vec<ModelTextureInfo>, String> {
    let extension = source_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = std::fs::read(source_path)
        .map_err(|error| format!("no se pudo leer el modelo: {error}"))?;
    if extension == "glb" {
        let glb = parse_glb(&bytes)?;
        list_from_json(&glb.json, Some(source_path), Some(&glb.bin))
    } else if extension == "gltf" {
        let json: Value =
            serde_json::from_slice(&bytes).map_err(|error| format!("glTF inválido: {error}"))?;
        list_from_json(&json, Some(source_path), None)
    } else {
        Err(format!(
            "Formato «.{extension}» no soportado: solo .glb/.gltf exponen sus texturas a la ventana"
        ))
    }
}

fn list_from_json(
    json: &Value,
    source_path: Option<&Path>,
    bin: Option<&[u8]>,
) -> Result<Vec<ModelTextureInfo>, String> {
    let Some(images) = json.get("images").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let labels = material_labels(json);
    let mut out = Vec::new();
    for (index, image) in images.iter().enumerate() {
        let mime = image.get("mimeType").and_then(Value::as_str).unwrap_or("");
        let (width, height, embedded) = match (image.get("bufferView").and_then(Value::as_u64), bin)
        {
            (Some(view_idx), Some(bin)) => {
                let view = json
                    .get("bufferViews")
                    .and_then(|views| views.get(view_idx as usize))
                    .ok_or_else(|| format!("bufferView {view_idx} inexistente"))?;
                let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let len = view.get("byteLength").and_then(Value::as_u64).unwrap_or(0) as usize;
                let slice = bin
                    .get(offset..offset + len)
                    .ok_or_else(|| "la imagen se sale del buffer BIN".to_string())?;
                let (w, h) = image_dimensions(slice, Some(mime))?;
                (w, h, true)
            }
            _ => match image.get("uri").and_then(Value::as_str) {
                Some(uri) if !uri.starts_with("data:") => {
                    let base = source_path
                        .and_then(Path::parent)
                        .unwrap_or_else(|| Path::new(""));
                    let file_bytes = std::fs::read(base.join(uri))
                        .map_err(|error| format!("no se pudo leer «{uri}»: {error}"))?;
                    let (w, h) = image_dimensions(&file_bytes, None)?;
                    (w, h, false)
                }
                _ => (0, 0, false),
            },
        };
        out.push(ModelTextureInfo {
            index,
            label: texture_label(json, index, &labels),
            width,
            height,
            tier_side: rai_plugin_api::texture_upscale::tier_covering(width.max(height)),
            embedded,
        });
    }
    Ok(out)
}

/// Extracts one image of a model as RGBA8 pixels.
///
/// # Errors
/// Data-URI images and missing views return a readable unsupported error.
pub fn extract_rgba(source_path: &Path, image_index: usize) -> Result<(Vec<u8>, u32, u32), String> {
    let extension = source_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = std::fs::read(source_path)
        .map_err(|error| format!("no se pudo leer el modelo: {error}"))?;
    if extension == "glb" {
        let glb = parse_glb(&bytes)?;
        extract_from_json(&glb.json, Some(source_path), Some(&glb.bin), image_index)
    } else if extension == "gltf" {
        let json: Value =
            serde_json::from_slice(&bytes).map_err(|error| format!("glTF inválido: {error}"))?;
        extract_from_json(&json, Some(source_path), None, image_index)
    } else {
        Err("solo se pueden extraer texturas de .glb/.gltf".to_string())
    }
}

fn extract_from_json(
    json: &Value,
    source_path: Option<&Path>,
    bin: Option<&[u8]>,
    image_index: usize,
) -> Result<(Vec<u8>, u32, u32), String> {
    let image = json
        .get("images")
        .and_then(|images| images.get(image_index))
        .ok_or_else(|| format!("imagen {image_index} inexistente"))?;
    let mime = image.get("mimeType").and_then(Value::as_str);
    if let (Some(view_idx), Some(bin)) = (image.get("bufferView").and_then(Value::as_u64), bin) {
        let view = json
            .get("bufferViews")
            .and_then(|views| views.get(view_idx as usize))
            .ok_or_else(|| format!("bufferView {view_idx} inexistente"))?;
        let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let len = view.get("byteLength").and_then(Value::as_u64).unwrap_or(0) as usize;
        let slice = bin
            .get(offset..offset + len)
            .ok_or_else(|| "la imagen se sale del buffer BIN".to_string())?;
        return decode_rgba(slice, mime);
    }
    match image.get("uri").and_then(Value::as_str) {
        Some(uri) if !uri.starts_with("data:") => {
            let base = source_path
                .and_then(Path::parent)
                .unwrap_or_else(|| Path::new(""));
            let file_bytes = std::fs::read(base.join(uri))
                .map_err(|error| format!("no se pudo leer «{uri}»: {error}"))?;
            decode_rgba(&file_bytes, mime)
        }
        Some(_) => Err("las imágenes data:URI no están soportadas".to_string()),
        None => Err("la imagen no tiene bufferView ni uri".to_string()),
    }
}

/// The append-only rewrite below assumes exactly one BIN-backed buffer and
/// rebuilds the file with a single JSON+BIN pair of chunks, dropping any
/// other chunk. Validate that shape BEFORE any write; multi-buffer or
/// compressed-buffer GLBs are rejected instead of being silently mangled.
///
/// # Errors
/// Zero or multiple buffers, an external (URI) buffer, or a known
/// compressed-buffer extension (`KHR_draco_mesh_compression`,
/// `EXT_meshopt_compression`) in `extensionsUsed`/`extensionsRequired`.
fn validate_single_buffer_glb(json: &Value) -> Result<(), String> {
    let buffers = json
        .get("buffers")
        .and_then(Value::as_array)
        .ok_or_else(|| "el GLB no declara buffers; no se puede reescribir".to_string())?;
    if buffers.len() != 1 {
        return Err(format!(
            "el GLB tiene {} buffers; solo se soporta la reescritura con un único buffer",
            buffers.len()
        ));
    }
    if buffers[0].get("uri").is_some() {
        return Err(
            "el buffer del GLB es externo (uri); solo se soporta el buffer BIN embebido"
                .to_string(),
        );
    }
    for key in ["extensionsUsed", "extensionsRequired"] {
        let names = json
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        for name in names {
            if matches!(
                name,
                "KHR_draco_mesh_compression" | "EXT_meshopt_compression"
            ) {
                return Err(format!(
                    "el GLB usa {name}; no se puede reescribir sin descomprimir el buffer"
                ));
            }
        }
    }
    Ok(())
}

/// Replaces one embedded GLB image with new PNG bytes (append-only BIN:
/// the old bytes stay as dead space, the image view is repointed).
///
/// # Errors
/// Non-GLB input, missing views, a non-embedded image or an unsupported
/// buffer shape are rejected.
pub fn replace_glb_embedded_image(
    glb_bytes: &[u8],
    image_index: usize,
    new_image_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let mut glb = parse_glb(glb_bytes)?;
    validate_single_buffer_glb(&glb.json)?;
    let declared_len = glb
        .json
        .get("buffers")
        .and_then(|buffers| buffers.get(0))
        .and_then(|buffer| buffer.get("byteLength"))
        .and_then(Value::as_u64)
        .unwrap_or(glb.bin.len() as u64) as usize;
    glb.bin.truncate(declared_len.min(glb.bin.len()));
    // Align the appended view to 4 bytes.
    while !glb.bin.len().is_multiple_of(4) {
        glb.bin.push(0);
    }
    let new_offset = glb.bin.len() as u64;
    glb.bin.extend_from_slice(new_image_bytes);

    let views = glb
        .json
        .get_mut("bufferViews")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "el GLB no tiene bufferViews".to_string())?;
    views.push(json!({
        "buffer": 0,
        "byteOffset": new_offset,
        "byteLength": new_image_bytes.len(),
    }));
    let new_view = views.len() - 1;

    let images = glb
        .json
        .get_mut("images")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "el GLB no tiene images".to_string())?;
    let image = images
        .get_mut(image_index)
        .ok_or_else(|| format!("imagen {image_index} inexistente"))?;
    if image.get("bufferView").is_none() {
        return Err(
            "la imagen no está embebida (sin bufferView); no se puede reemplazar".to_string(),
        );
    }
    image["bufferView"] = json!(new_view);
    image["mimeType"] = json!("image/png");
    if let Some(obj) = image.as_object_mut() {
        obj.remove("uri");
    }
    if let Some(buffer) = glb
        .json
        .get_mut("buffers")
        .and_then(|buffers| buffers.get_mut(0))
        .and_then(Value::as_object_mut)
    {
        buffer.insert("byteLength".to_string(), json!(glb.bin.len() as u64));
    }
    Ok(build_glb(&glb.json, &glb.bin))
}

/// Pack accept path: builds the enhanced GLB in memory from
/// `source_glb_path` (read-only — its bytes and mtime never change) and
/// writes it to `enhanced_copy_path` via a sibling temp file + rename.
/// Every replacement is validated (decodable, non-zero content) and the
/// GLB shape is validated (single BIN buffer) BEFORE anything is written,
/// so a failure leaves both files untouched. No backup is written next to
/// the source. When source and copy are the same file (a later enhance run
/// compounding on the copy), the source bytes are fully read first, so the
/// rename-over-copy is still safe.
pub fn apply_pack_to_glb(
    source_glb_path: &Path,
    enhanced_copy_path: &Path,
    replacements: &[(usize, &[u8])],
) -> Result<(), String> {
    let original = std::fs::read(source_glb_path)
        .map_err(|error| format!("no se pudo leer el GLB del modelo: {error}"))?;
    // Shape first, before any per-image work or write.
    validate_single_buffer_glb(&parse_glb(&original)?.json)?;
    let mut replaced = original;
    for (image_index, png_bytes) in replacements {
        // Last-line zero guard at embed time: the worker already rejects
        // all-zero output, but a temp PNG could still come from an older
        // plugin binary or be stale on disk. Decoding here is cheap
        // relative to the bake it protects.
        let (rgba, _, _) = decode_rgba(png_bytes, Some("image/png"))?;
        if pixels_are_all_transparent_black(&rgba) {
            return Err(format!(
                "la textura mejorada de la imagen {image_index} es transparente negra en todos los píxeles; no se escribió nada"
            ));
        }
        replaced = replace_glb_embedded_image(&replaced, *image_index, png_bytes)?;
    }
    if let Some(parent) = enhanced_copy_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!("no se pudo crear la carpeta de la copia mejorada: {error}")
        })?;
    }
    let tmp = enhanced_copy_path.with_file_name(format!(
        "{}.tmp-upscale",
        enhanced_copy_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model.enhanced.glb".to_string())
    ));
    // The sibling temp lives in the copy's own directory (imported cache,
    // never beside the source) so the rename below stays atomic on the
    // same filesystem; a failed write must not leave the partial file.
    if let Err(error) = std::fs::write(&tmp, &replaced) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("no se pudo escribir la copia mejorada: {error}"));
    }
    std::fs::rename(&tmp, enhanced_copy_path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        format!("no se pudo sustituir la copia mejorada: {error}")
    })
}

fn make_preview(rgba: &[u8], width: u32, height: u32) -> PreviewData {
    const MAX_SIDE: u32 = 1024;
    let longest = width.max(height).max(1);
    if longest <= MAX_SIDE {
        return PreviewData {
            rgba: rgba.to_vec(),
            width,
            height,
        };
    }
    let scale = MAX_SIDE as f32 / longest as f32;
    let dw = ((width as f32 * scale) as u32).max(1);
    let dh = ((height as f32 * scale) as u32).max(1);
    // Triangle (bilinear) downscale, not nearest-neighbour: a 4096 -> 1024
    // nearest preview keeps only 1/16 of the pixels, discarding the
    // high-frequency detail the upscale adds and making before/after
    // previews indistinguishable. Triangle averages each output pixel's
    // neighbourhood, so local contrast/detail differences survive. This
    // is preview-only; the enhanced PNGs written to disk are untouched.
    let Some(buffer) = image::ImageBuffer::from_raw(width, height, rgba.to_vec()) else {
        // Malformed buffer (length/dimension mismatch): keep the source
        // pixels instead of panicking like a manual sampler would.
        return PreviewData {
            rgba: rgba.to_vec(),
            width,
            height,
        };
    };
    let resized = image::DynamicImage::ImageRgba8(buffer).resize_exact(
        dw,
        dh,
        image::imageops::FilterType::Triangle,
    );
    PreviewData {
        rgba: resized.to_rgba8().into_raw(),
        width: dw,
        height: dh,
    }
}

/// One crop rect as `(x, y, width, height)`.
type CropRect = (u32, u32, u32, u32);

/// Center-crop rects for the review's 100% mode: a square of side
/// `min(src_w, src_h, 512)` (at least 1) centered in the source, and the
/// matching rect in the destination scaled per-axis by the src->dst ratio
/// (rounded), clamped/shifted so it always stays inside the destination
/// with a non-zero size. Returns `((sx, sy, sw, sh), (dx, dy, dw, dh))`.
fn crop_rects(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (CropRect, CropRect) {
    const MAX_SIDE: u32 = 512;
    let capped_side = src_w.min(src_h).min(MAX_SIDE);
    let side = capped_side.max(1);
    let sx = src_w.saturating_sub(side) / 2;
    let sy = src_h.saturating_sub(side) / 2;
    if src_w == 0 || src_h == 0 {
        return ((sx, sy, side, side), (0, 0, dst_w.max(1), dst_h.max(1)));
    }
    // Per-axis dst size from the scaled source side (rounded to nearest),
    // clamped into the destination; same scaling for the offset.
    let scaled = |value: u32, src_side: u32, dst_side: u32| -> u32 {
        let rounded = (u64::from(value) * u64::from(dst_side) + u64::from(src_side) / 2)
            / u64::from(src_side);
        u32::try_from(rounded).unwrap_or(u32::MAX)
    };
    let dw = scaled(side, src_w, dst_w).clamp(1, dst_w.max(1));
    let dh = scaled(side, src_h, dst_h).clamp(1, dst_h.max(1));
    let dx = scaled(sx, src_w, dst_w).min(dst_w.saturating_sub(dw));
    let dy = scaled(sy, src_h, dst_h).min(dst_h.saturating_sub(dh));
    ((sx, sy, side, side), (dx, dy, dw, dh))
}

/// Builds the center-crop before/after pair for the review's 100% mode:
/// the source crop at native resolution (no resize) and the destination
/// crop resized to the same square side, so both previews always share
/// dimensions. Malformed buffers (dimension/length mismatch) fall back to
/// the regular full-image preview pair.
fn make_crop_pair(
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_rgba: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> (PreviewData, PreviewData) {
    let fallback = || {
        (
            make_preview(src_rgba, src_w, src_h),
            make_preview(dst_rgba, dst_w, dst_h),
        )
    };
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return fallback();
    }
    let (Some(src_buffer), Some(dst_buffer)) = (
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(src_w, src_h, src_rgba.to_vec()),
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(dst_w, dst_h, dst_rgba.to_vec()),
    ) else {
        return fallback();
    };
    let ((sx, sy, side, _), (dx, dy, dw, dh)) = crop_rects(src_w, src_h, dst_w, dst_h);
    let src_crop = image::imageops::crop_imm(&src_buffer, sx, sy, side, side).to_image();
    let before = PreviewData {
        rgba: src_crop.into_raw(),
        width: side,
        height: side,
    };
    let dst_crop = image::imageops::crop_imm(&dst_buffer, dx, dy, dw, dh).to_image();
    let resized = image::DynamicImage::ImageRgba8(dst_crop).resize_exact(
        side,
        side,
        image::imageops::FilterType::Triangle,
    );
    let after = PreviewData {
        rgba: resized.to_rgba8().into_raw(),
        width: side,
        height: side,
    };
    (before, after)
}

fn preview_to_color_image(preview: &PreviewData) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [preview.width as usize, preview.height as usize],
        &preview.rgba,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that override the process-wide startup extract dir.
    static STARTUP_CONFIG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_startup_config_test() -> std::sync::MutexGuard<'static, ()> {
        STARTUP_CONFIG_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn png_of(width: u32, height: u32, px: [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::new();
        for _ in 0..width * height {
            rgba.extend_from_slice(&px);
        }
        encode_png_rgba(&rgba, width, height).expect("png")
    }

    fn fixture_glb(png: &[u8]) -> Vec<u8> {
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": png.len()}],
            "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": png.len()}],
            "images": [{"mimeType": "image/png", "name": "albedo", "bufferView": 0}],
            "materials": [{
                "name": "Hero",
                "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
            }],
            "textures": [{"source": 0}],
        });
        build_glb(&json, png)
    }

    #[test]
    fn glb_fixture_lists_and_extracts_its_texture() {
        let dir = std::env::temp_dir().join(format!("rai_tu_list_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        std::fs::write(&path, fixture_glb(&png_of(2, 2, [255, 0, 0, 255]))).expect("write");

        let infos = list_model_textures(&path).expect("list");
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].label, "albedo");
        assert_eq!((infos[0].width, infos[0].height), (2, 2));
        assert!(infos[0].embedded);

        let (rgba, w, h) = extract_rgba(&path, 0).expect("extract");
        assert_eq!((w, h), (2, 2));
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacing_the_embedded_image_changes_the_listed_texture() {
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        let replaced = replace_glb_embedded_image(&original, 0, &png_of(4, 4, [0, 0, 255, 255]))
            .expect("replace");

        let dir = std::env::temp_dir().join(format!("rai_tu_replace_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        std::fs::write(&path, &replaced).expect("write");
        let infos = list_model_textures(&path).expect("list");
        assert_eq!((infos[0].width, infos[0].height), (4, 4));
        let (rgba, _, _) = extract_rgba(&path, 0).expect("extract");
        assert_eq!(&rgba[0..4], &[0, 0, 255, 255]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_writes_enhanced_copy_and_leaves_source_pristine() {
        let dir = std::env::temp_dir().join(format!("rai_tu_apply_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        let copy = dir.join("model_hero_abc123.enhanced.glb");
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        std::fs::write(&path, &original).expect("write");
        let source_mtime = std::fs::metadata(&path)
            .expect("metadata")
            .modified()
            .expect("mtime");

        let green8 = png_of(8, 8, [0, 255, 0, 255]);
        apply_pack_to_glb(&path, &copy, &[(0, &green8)]).expect("apply");
        // Source bytes and mtime untouched; no backup next to the source.
        assert_eq!(std::fs::read(&path).expect("source"), original);
        assert_eq!(
            std::fs::metadata(&path)
                .expect("metadata")
                .modified()
                .expect("mtime"),
            source_mtime,
            "source mtime must not change on Accept"
        );
        assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());
        assert_no_pack_artifacts(&dir);

        let infos = list_model_textures(&copy).expect("list copy");
        assert_eq!((infos[0].width, infos[0].height), (8, 8));

        // A second enhance run compounds on the COPY (source arg = copy,
        // dest = same copy): the original stays pristine throughout.
        let green16 = png_of(16, 16, [0, 255, 0, 255]);
        apply_pack_to_glb(&copy, &copy, &[(0, &green16)]).expect("apply 2");
        assert_no_pack_artifacts(&dir);
        assert_eq!(std::fs::read(&path).expect("source"), original);
        let infos = list_model_textures(&copy).expect("list copy 2");
        assert_eq!((infos[0].width, infos[0].height), (16, 16));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_transparent_black_guard_detects_only_zero_images() {
        assert!(pixels_are_all_transparent_black(&vec![0u8; 256]));
        assert!(pixels_are_all_transparent_black(&[]));
        let mut alpha_only = vec![0u8; 16];
        alpha_only[3] = 255;
        assert!(!pixels_are_all_transparent_black(&alpha_only));
        let mut rgb_only = vec![0u8; 16];
        rgb_only[1] = 7;
        assert!(!pixels_are_all_transparent_black(&rgb_only));
        let _ = png_of(2, 2, [0, 0, 0, 0]); // zero fixture encodes fine
    }

    #[test]
    fn apply_rejects_zero_png_and_multi_buffer_glb_without_writing() {
        let dir = std::env::temp_dir().join(format!("rai_tu_guard_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        let copy = dir.join("out.enhanced.glb");
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        std::fs::write(&path, &original).expect("write");

        // Zero-content enhanced PNG: nothing written anywhere.
        let zero = png_of(4, 4, [0, 0, 0, 0]);
        let error = apply_pack_to_glb(&path, &copy, &[(0, &zero)]).expect_err("zero must fail");
        assert!(error.contains("transparente negra"), "{error}");
        assert!(!copy.exists(), "no copy may be written for a zero pack");
        assert_eq!(std::fs::read(&path).expect("source"), original);
        assert_no_pack_artifacts(&dir);

        // A pre-existing copy also survives a zero attempt untouched.
        let good = png_of(4, 4, [0, 0, 255, 255]);
        apply_pack_to_glb(&path, &copy, &[(0, &good)]).expect("good apply");
        let good_copy = std::fs::read(&copy).expect("copy");
        let _ = apply_pack_to_glb(&path, &copy, &[(0, &zero)]).expect_err("zero must fail");
        assert_eq!(std::fs::read(&copy).expect("copy"), good_copy);

        // Multi-buffer GLB: rejected before writing.
        let png = png_of(2, 2, [9, 9, 9, 255]);
        let multi = build_glb(
            &json!({
                "asset": {"version": "2.0"},
                "buffers": [{"byteLength": png.len()}, {"byteLength": png.len()}],
                "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": png.len()}],
                "images": [{"mimeType": "image/png", "bufferView": 0}],
                "materials": [{"name": "Hero", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
                "textures": [{"source": 0}],
            }),
            &png,
        );
        let multi_path = dir.join("multi.glb");
        std::fs::write(&multi_path, &multi).expect("write multi");
        let multi_copy = dir.join("multi.enhanced.glb");
        let error = apply_pack_to_glb(&multi_path, &multi_copy, &[(0, &good)])
            .expect_err("multi-buffer must fail");
        assert!(error.contains("buffers"), "{error}");
        assert!(!multi_copy.exists());
        assert_eq!(std::fs::read(&multi_path).expect("multi"), multi);
        assert_no_pack_artifacts(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_dimensions_preserve_aspect_and_cap_at_4k() {
        assert_eq!(target_dimensions(512, 256, 1024), (1024, 512));
        assert_eq!(target_dimensions(300, 300, 512), (512, 512));
        assert_eq!(target_dimensions(4000, 100, 4096), (4096, 102));
        assert_eq!(target_dimensions(64, 64, 8192), (4096, 4096));
    }

    fn tex(index: usize, width: u32, height: u32, embedded: bool) -> ModelTextureInfo {
        ModelTextureInfo {
            index,
            label: format!("t{index}"),
            width,
            height,
            tier_side: rai_plugin_api::texture_upscale::tier_covering(width.max(height)),
            embedded,
        }
    }

    #[test]
    fn pack_summary_reports_general_tier_and_upgradable_parts() {
        // Pack whose best texture is 2048: general tier 2K, next 4096.
        let textures = vec![
            tex(0, 2048, 1024, true),
            tex(1, 512, 512, true),
            tex(2, 300, 300, false), // external: not a pack member
        ];
        let summary = pack_summary(&textures);
        assert_eq!(summary.embedded_count, 2);
        assert_eq!(summary.upgradable_count, 2);
        assert_eq!(summary.already_max_count, 0);
        assert_eq!(summary.general_tier, 2048);
        assert_eq!(tier_label(summary.general_tier), "2K");
        assert_eq!(summary.next_tier, Some(4096));
        assert_eq!(next_tier_for(&textures[0]), Some(4096));
        assert_eq!(next_tier_for(&textures[1]), Some(1024));
    }

    #[test]
    fn pack_at_ceiling_or_without_embedded_cannot_generate() {
        let at_max = vec![tex(0, 4096, 4096, true), tex(1, 2048, 2048, true)];
        let summary = pack_summary(&at_max);
        // The 2048 part is still upgradable; general tier already 4K.
        assert_eq!(summary.general_tier, 4096);
        assert_eq!(summary.next_tier, None);
        assert_eq!(summary.upgradable_count, 1);
        assert_eq!(summary.already_max_count, 1);

        let full = vec![tex(0, 4096, 4096, true)];
        let summary = pack_summary(&full);
        assert!(!pack_button_enabled(&summary, true, false));

        let external_only = vec![tex(0, 1024, 1024, false)];
        let summary = pack_summary(&external_only);
        assert_eq!(summary.embedded_count, 0);
        assert!(!pack_button_enabled(&summary, true, false));

        let upgradable = vec![tex(0, 1024, 512, true)];
        let summary = pack_summary(&upgradable);
        assert!(pack_button_enabled(&summary, true, false));
        assert!(!pack_button_enabled(&summary, true, true)); // busy
        assert!(!pack_button_enabled(&summary, false, false)); // plugin missing
    }

    #[test]
    fn pack_caption_shows_name_and_before_after_dimensions() {
        assert_eq!(
            pack_part_caption("Hero (base color)", 512, 256, 1024, 512),
            "Hero (base color) (512×256 → 1024×512)"
        );
    }

    #[test]
    fn enqueue_pack_composes_one_subjob_per_upgradable_texture() {
        let mut state = TextureUpscaleState {
            textures: vec![
                tex(0, 512, 512, true),
                tex(1, 4096, 4096, true), // skipped, counted done from the start
                tex(2, 256, 128, true),
                tex(3, 1024, 1024, false), // external: never enqueued
            ],
            ..Default::default()
        };
        let pack_id = state
            .enqueue_pack(
                PathBuf::from("model.glb"),
                "Hero".to_string(),
                "model.glb".to_string(),
                "Hero".to_string(),
                None,
                PathBuf::from("missing-plugin.dll"),
                Some("model_hero_abc123".to_string()),
            )
            .expect("pack enqueued");
        let pack = state.packs.iter().find(|p| p.id == pack_id).expect("pack");
        assert_eq!(pack.total, 3); // embedded only
        assert_eq!(pack.done, 1); // the 4096 part is already counted done
        assert_eq!(pack.sub_job_ids.len(), 2);
        assert!(pack.sub_job_ids[0] < pack.sub_job_ids[1]); // sequential order
        assert_eq!(state.jobs.len(), 2);
        // Texture order preserved, external texture never enqueued.
        assert_eq!(state.jobs[0].texture_label, "t0");
        assert_eq!(state.jobs[1].texture_label, "t2");
        assert!(state.jobs.iter().all(|job| job.pack_id == Some(pack_id)));
        // A second pack for the same model is refused while one is in flight.
        assert!(
            state
                .enqueue_pack(
                    PathBuf::from("model.glb"),
                    "Hero".to_string(),
                    "model.glb".to_string(),
                    "Hero".to_string(),
                    None,
                    PathBuf::from("missing-plugin.dll"),
                    Some("model_hero_abc123".to_string()),
                )
                .is_none()
        );
    }

    fn fixture_glb_two(first: &[u8], second: &[u8]) -> Vec<u8> {
        let mut bin = first.to_vec();
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let second_offset = bin.len();
        bin.extend_from_slice(second);
        let json = json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": first.len()},
                {"buffer": 0, "byteOffset": second_offset, "byteLength": second.len()},
            ],
            "images": [
                {"mimeType": "image/png", "name": "albedo", "bufferView": 0},
                {"mimeType": "image/png", "name": "normal", "bufferView": 1},
            ],
            "materials": [{
                "name": "Hero",
                "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}},
                "normalTexture": {"index": 1},
            }],
            "textures": [{"source": 0}, {"source": 1}],
        });
        build_glb(&json, &bin)
    }

    fn review_item(image_index: usize, temp_png: PathBuf) -> PackReviewItem {
        PackReviewItem {
            label: format!("t{image_index}"),
            image_index,
            src_width: 2,
            src_height: 2,
            dst_width: 4,
            dst_height: 4,
            temp_png,
            before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
            crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
        }
    }

    /// No pack artifact may ever remain in `dir`: no `.bak` beside the
    /// source GLB and no `.tmp-upscale` sibling beside the enhanced copy
    /// (a missing dir trivially has none).
    fn assert_no_pack_artifacts(dir: &Path) {
        if !dir.exists() {
            return;
        }
        for entry in std::fs::read_dir(dir).expect("read dir") {
            let name = entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned();
            assert!(
                !name.ends_with(".pre-texture-upscale.bak") && !name.contains(".tmp-upscale"),
                "pack artifact left behind in {dir:?}: {name}"
            );
        }
    }

    /// Drives a background accept to completion the way the editor
    /// frame loop does: poll until the worker outcome lands and
    /// clears `accepting_pack`.
    fn wait_for_accept(state: &mut TextureUpscaleState, pack_id: u64) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while state.accepting_pack == Some(pack_id) && std::time::Instant::now() < deadline {
            state.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        state.poll();
        assert_eq!(
            state.accepting_pack, None,
            "accept must finish before the deadline"
        );
    }

    #[test]
    fn accept_pack_writes_anchored_enhanced_copy_and_never_touches_source() {
        let dir = std::env::temp_dir().join(format!("rai_tu_pack_{}", std::process::id()));
        let extract = dir.join("extract");
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        let original = fixture_glb_two(
            &png_of(2, 2, [255, 0, 0, 255]),
            &png_of(2, 2, [0, 255, 0, 255]),
        );
        std::fs::write(&path, &original).expect("write");
        let source_mtime = std::fs::metadata(&path)
            .expect("metadata")
            .modified()
            .expect("mtime");

        let temp0 = dir.join("job-10.png");
        let temp1 = dir.join("job-11.png");
        std::fs::write(&temp0, png_of(4, 4, [255, 30, 30, 255])).expect("temp0");
        std::fs::write(&temp1, png_of(8, 4, [30, 255, 30, 255])).expect("temp1");

        let mut state = TextureUpscaleState::default();
        // Stale listing cache entry: Accept must invalidate it.
        state.textures_cache.insert(
            path.to_string_lossy().into_owned(),
            (vec![tex(0, 2, 2, true)], None),
        );
        state.packs.push(PackRecord {
            id: 9,
            model_name: "Hero".to_string(),
            entry_path: path.to_string_lossy().into_owned(),
            total: 2,
            done: 2,
            sub_job_ids: vec![10, 11],
            current_label: None,
            current_percent: 0,
            state: PackState::AwaitingReview,
            finished: Vec::new(),
        });
        state.reviews.push(PackReview {
            pack_id: 9,
            model_name: "Hero".to_string(),
            glb_path: path.clone(),
            model_id: Some("model_hero_abc123".to_string()),
            entry_path: path.to_string_lossy().into_owned(),
            entry_name: "Hero".to_string(),
            entry_category: None,
            items: vec![review_item(0, temp0.clone()), review_item(1, temp1.clone())],
        });

        // The anchored copy resolves through the engine imported-models dir.
        let _extract_lock = lock_startup_config_test();
        let _restore_config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: Some(extract.to_string_lossy().into_owned()),
                ..Default::default()
            },
        );
        state
            .start_accept_pack(9)
            .expect("accept starts in the background");
        // Starting returns immediately: the accept is in flight (only
        // `poll` drains outcomes, and it has not run), the source is
        // untouched at this instant, and neither a double-start nor a
        // Reject may interfere while it runs.
        assert_eq!(state.accepting_pack, Some(9));
        assert_eq!(std::fs::read(&path).expect("source"), original);
        assert!(
            state.start_accept_pack(9).is_err(),
            "no double-start while accepting"
        );
        state.reject_pack(9);
        assert_eq!(state.reviews.len(), 1, "reject is a no-op while accepting");
        assert_eq!(
            state.packs.iter().find(|p| p.id == 9).expect("pack").state,
            PackState::AwaitingReview
        );
        // Closing the review mid-accept (native X: handles dropped,
        // decision still pending) must not break completion.
        state.review_open = true;
        state.review_open = false;
        state.clear_review_textures();
        wait_for_accept(&mut state, 9);
        // Exactly one reimport queued for `EditorApp` to send, no error.
        let reimports = state.take_pending_reimports();
        assert_eq!(reimports.len(), 1);
        assert!(state.take_pending_reimports().is_empty());
        assert!(state.take_pending_accept_errors().is_empty());
        let (entry_path, entry_name, entry_category) =
            reimports.into_iter().next().expect("queued reimport");
        assert_eq!(entry_name, "Hero");
        assert_eq!(entry_category, None);

        // Source untouched (bytes + mtime), no `.bak` next to it.
        assert_eq!(std::fs::read(&path).expect("source"), original);
        assert_eq!(
            std::fs::metadata(&path)
                .expect("metadata")
                .modified()
                .expect("mtime"),
            source_mtime
        );
        assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());

        // The returned entry is the anchored copy; it lists/extracts the
        // enhanced images that the re-import will bake into the tiers.
        let copy = PathBuf::from(&entry_path);
        assert_eq!(
            copy,
            extract.join("imported/models/model_hero_abc123.enhanced.glb"),
            "reimport must feed from the anchored enhanced copy"
        );
        assert!(copy.is_file());
        // No tmp sibling beside the copy, no `.bak`/tmp beside the source.
        assert_no_pack_artifacts(&dir);
        assert_no_pack_artifacts(copy.parent().expect("copy parent"));
        let infos = list_model_textures(&copy).expect("list copy");
        assert_eq!(infos.len(), 2);
        assert_eq!((infos[0].width, infos[0].height), (4, 4));
        assert_eq!((infos[1].width, infos[1].height), (8, 4));
        let (rgba0, _, _) = extract_rgba(&copy, 0).expect("extract 0");
        let (rgba1, _, _) = extract_rgba(&copy, 1).expect("extract 1");
        assert_eq!(&rgba0[0..4], &[255, 30, 30, 255]);
        assert_eq!(&rgba1[0..4], &[30, 255, 30, 255]);

        // Temps consumed, listing cache invalidated, pack closed.
        assert!(!temp0.exists() && !temp1.exists());
        assert!(
            !state
                .textures_cache
                .contains_key(&path.to_string_lossy().into_owned())
        );
        assert!(state.reviews.is_empty());
        assert_eq!(
            state.packs.iter().find(|p| p.id == 9).expect("pack").state,
            PackState::Accepted
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_pack_with_zero_png_fails_and_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("rai_tu_zero_{}", std::process::id()));
        let extract = dir.join("extract");
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        std::fs::write(&path, &original).expect("write");
        let temp_png = dir.join("job-20.png");
        std::fs::write(&temp_png, png_of(4, 4, [0, 0, 0, 0])).expect("temp");

        let mut state = TextureUpscaleState::default();
        state.packs.push(PackRecord {
            id: 20,
            model_name: "Hero".to_string(),
            entry_path: path.to_string_lossy().into_owned(),
            total: 1,
            done: 1,
            sub_job_ids: vec![20],
            current_label: None,
            current_percent: 0,
            state: PackState::AwaitingReview,
            finished: Vec::new(),
        });
        state.reviews.push(PackReview {
            pack_id: 20,
            model_name: "Hero".to_string(),
            glb_path: path.clone(),
            model_id: Some("model_hero_zero99".to_string()),
            entry_path: path.to_string_lossy().into_owned(),
            entry_name: "Hero".to_string(),
            entry_category: None,
            items: vec![review_item(0, temp_png.clone())],
        });

        let _extract_lock = lock_startup_config_test();
        let _restore_config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: Some(extract.to_string_lossy().into_owned()),
                ..Default::default()
            },
        );
        state
            .start_accept_pack(20)
            .expect("accept starts in the background");
        // In flight until the worker outcome lands in `poll`.
        assert_eq!(state.accepting_pack, Some(20));
        wait_for_accept(&mut state, 20);
        // Exactly one queued accept error, no reimport.
        let errors = state.take_pending_accept_errors();
        assert_eq!(errors.len(), 1, "exactly one accept error queued");
        assert!(state.take_pending_accept_errors().is_empty());
        assert!(state.take_pending_reimports().is_empty());
        let error = &errors[0];
        assert!(error.contains("transparente negra"), "{error}");
        assert_eq!(std::fs::read(&path).expect("source"), original);
        assert!(
            !extract
                .join("imported/models/model_hero_zero99.enhanced.glb")
                .exists(),
            "no enhanced copy may be written for a zero pack"
        );
        assert_no_pack_artifacts(&dir);
        assert_no_pack_artifacts(&extract.join("imported/models"));
        assert!(
            temp_png.exists(),
            "temp stays for Reject after a failed Accept"
        );
        assert_eq!(state.reviews.len(), 1, "review remains pending");
        assert_eq!(
            state.packs.iter().find(|p| p.id == 20).expect("pack").state,
            PackState::AwaitingReview
        );
        // The preserved review still rejects normally: temp deleted,
        // pack closed as Rejected, GLB untouched.
        state.reject_pack(20);
        assert!(!temp_png.exists(), "reject deletes the preserved temp");
        assert!(state.reviews.is_empty());
        assert_eq!(
            state.packs.iter().find(|p| p.id == 20).expect("pack").state,
            PackState::Rejected
        );
        assert_eq!(std::fs::read(&path).expect("source"), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reject_pack_deletes_temporaries_and_leaves_the_glb_untouched() {
        let dir = std::env::temp_dir().join(format!("rai_tu_reject_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let glb_path = dir.join("model.glb");
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        std::fs::write(&glb_path, &original).expect("write glb");
        let temp_png = dir.join("job-1.png");
        std::fs::write(&temp_png, png_of(4, 4, [0, 0, 255, 255])).expect("write temp");

        let mut state = TextureUpscaleState::default();
        state.packs.push(PackRecord {
            id: 7,
            model_name: "Hero".to_string(),
            entry_path: "model.glb".to_string(),
            total: 1,
            done: 1,
            sub_job_ids: vec![3],
            current_label: None,
            current_percent: 0,
            state: PackState::AwaitingReview,
            finished: Vec::new(),
        });
        state.reviews.push(PackReview {
            pack_id: 7,
            model_name: "Hero".to_string(),
            glb_path: glb_path.clone(),
            model_id: Some("model_hero_abc123".to_string()),
            entry_path: "model.glb".to_string(),
            entry_name: "Hero".to_string(),
            entry_category: None,
            items: vec![PackReviewItem {
                label: "albedo".to_string(),
                image_index: 0,
                src_width: 2,
                src_height: 2,
                dst_width: 4,
                dst_height: 4,
                temp_png: temp_png.clone(),
                before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
                after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
                crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
                crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
            }],
        });

        state.reject_pack(7);
        assert!(!temp_png.exists(), "temporary PNG must be deleted");
        assert_eq!(std::fs::read(&glb_path).expect("glb"), original);
        assert!(state.reviews.is_empty());
        assert_eq!(
            state.packs.iter().find(|p| p.id == 7).expect("pack").state,
            PackState::Rejected
        );
        assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());
        assert_no_pack_artifacts(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn temp_file_guard_deletes_on_drop_and_keeps_when_disarmed() {
        let dir = std::env::temp_dir().join(format!("rai_tu_guardfile_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let guarded = dir.join("job-guarded.png");
        std::fs::write(&guarded, b"png").expect("write guarded");
        {
            let _guard = TempFileGuard::new(guarded.clone());
        }
        assert!(!guarded.exists(), "armed guard must delete on drop");

        let disarmed = dir.join("job-disarmed.png");
        std::fs::write(&disarmed, b"png").expect("write disarmed");
        {
            let mut guard = TempFileGuard::new(disarmed.clone());
            guard.disarm();
        }
        assert!(disarmed.exists(), "disarmed guard must keep the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_and_fail_delete_finished_temporary_pngs() {
        let dir = std::env::temp_dir().join(format!("rai_tu_cancelfail_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let finished_part = |id: u64| {
            let temp_png = dir.join(format!("job-{id}.png"));
            std::fs::write(&temp_png, png_of(4, 4, [0, 255, 0, 255])).expect("temp png");
            let part = FinishedPart {
                label: format!("t{id}"),
                image_index: 0,
                src_width: 2,
                src_height: 2,
                dst_width: 4,
                dst_height: 4,
                temp_png: temp_png.clone(),
                before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
                after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
                crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
                crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
            };
            (part, temp_png)
        };
        let running_pack = |id: u64, part: FinishedPart| PackRecord {
            id,
            model_name: "Hero".to_string(),
            entry_path: "model.glb".to_string(),
            total: 2,
            done: 1,
            sub_job_ids: Vec::new(),
            current_label: None,
            current_percent: 0,
            state: PackState::Running,
            finished: vec![part],
        };

        let mut state = TextureUpscaleState::default();
        let (cancel_part, cancel_temp) = finished_part(31);
        state.packs.push(running_pack(31, cancel_part));
        state.cancel_pack(31);
        assert!(!cancel_temp.exists(), "cancel must delete finished temps");

        let (fail_part, fail_temp) = finished_part(32);
        state.packs.push(running_pack(32, fail_part));
        state.fail_pack(32, "boom".to_string());
        assert!(!fail_temp.exists(), "fail must delete finished temps");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn asset_entry(name: &str, category: Option<&str>) -> crate::editor::assets::AssetEntry {
        crate::editor::assets::AssetEntry {
            name: name.to_string(),
            path: format!("{name}.glb"),
            model_id: Some(format!("model_{name}")),
            asset: None,
            category: category.map(str::to_string),
            state: Some("ready".to_string()),
            scene_id: None,
        }
    }

    #[test]
    fn category_filter_uses_library_normalization_and_reassigns_selection() {
        use crate::editor::ui::model_library_modal::ModelCategory;
        let entries = vec![
            asset_entry("hero", Some("character")),
            asset_entry("tree", Some("environment")),
            asset_entry("rock", None), // library fallback: Object
            asset_entry("sword", Some("weapon")),
        ];
        assert_eq!(
            available_model_categories(&entries),
            vec![
                ModelCategory::Character,
                ModelCategory::Environment,
                ModelCategory::Object,
                ModelCategory::Weapon,
            ]
        );
        // All shows everything; a category shows only its members.
        assert_eq!(filtered_model_entries(&entries, None).len(), 4);
        let objects = filtered_model_entries(&entries, Some(ModelCategory::Object));
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].name, "rock");
        // Selection outside the filter falls back to the first entry.
        assert_eq!(
            ensure_selection_in_filter(Some("hero.glb"), &objects).as_deref(),
            Some("rock.glb")
        );
        assert_eq!(
            ensure_selection_in_filter(Some("rock.glb"), &objects).as_deref(),
            Some("rock.glb")
        );
        assert_eq!(ensure_selection_in_filter(None, &[]), None);

        // State-level: changing category reassigns without sync IO (the
        // reassignment only queues the async listing).
        let mut state = TextureUpscaleState {
            selected_model: Some("hero.glb".to_string()),
            ..Default::default()
        };
        state.set_category_filter(&entries, Some(ModelCategory::Object), None);
        assert_eq!(state.selected_model.as_deref(), Some("rock.glb"));
        assert!(state.textures.is_empty()); // listing happens on the worker
    }

    #[test]
    fn select_model_queues_async_listing_and_caches_the_error() {
        let mut state = TextureUpscaleState::default();
        state.select_model("definitely-missing-model.glb", None);
        // No synchronous file read on the UI thread: selection is set and
        // the listing is in flight (or already failed fast on the worker).
        assert_eq!(
            state.selected_model.as_deref(),
            Some("definitely-missing-model.glb")
        );
        assert!(state.textures.is_empty());
        assert!(state.cmd_tx.is_some(), "listing request queued on worker");
        // Eventual consistency: the worker reports the error and the
        // cache holds it for instant re-selection.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while state.textures_loading && std::time::Instant::now() < deadline {
            state.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        state.poll();
        assert!(!state.textures_loading);
        assert!(state.textures_error.is_some());
        assert!(
            state
                .textures_cache
                .contains_key("definitely-missing-model.glb")
        );
        // Re-selecting hits the cache synchronously (no new listing).
        state.select_model("other.glb", None);
        state.select_model("definitely-missing-model.glb", None);
        assert!(!state.textures_loading);
        assert!(state.textures_error.is_some());
    }

    #[test]
    fn progress_tracking_follows_the_pack_and_cancel_stops_it() {
        let mut state = TextureUpscaleState {
            textures: vec![tex(0, 512, 512, true), tex(1, 256, 256, true)],
            ..Default::default()
        };
        let pack_id = state
            .enqueue_pack(
                PathBuf::from("model.glb"),
                "Hero".to_string(),
                "model.glb".to_string(),
                "Hero".to_string(),
                None,
                PathBuf::from("missing-plugin.dll"),
                Some("model_hero_abc123".to_string()),
            )
            .expect("pack enqueued");
        assert_eq!(state.progress_pack_id, Some(pack_id));
        let shown = state.progress_pack().expect("progress pack");
        assert_eq!(shown.id, pack_id);
        assert_eq!((shown.done, shown.total), (0, 2));
        assert!(state.active_pack().is_some());

        // The view handler (not enqueue) sets these flags; pre-set them so
        // the cancel below proves it closes progress and reopens selection.
        state.progress_open = true;
        state.open = false;
        state.progress_auto_pack = Some(pack_id);

        state.cancel_pack(pack_id);
        let shown = state.progress_pack().expect("pack still shown");
        assert_eq!(shown.state, PackState::Cancelled);
        assert!(state.active_pack().is_none());
        assert!(
            state
                .jobs
                .iter()
                .all(|job| job.state == JobState::Cancelled)
        );
        assert!(!state.progress_open);
        assert!(state.open);
        assert_eq!(state.progress_auto_pack, None);
    }

    #[test]
    fn pack_failure_queues_exactly_one_pending_console_error() {
        let mut state = TextureUpscaleState {
            textures: vec![tex(0, 512, 512, true), tex(1, 256, 256, true)],
            ..Default::default()
        };
        let pack_id = state
            .enqueue_pack(
                PathBuf::from("model.glb"),
                "Hero".to_string(),
                "model.glb".to_string(),
                "Hero".to_string(),
                None,
                PathBuf::from("missing-plugin.dll"),
                Some("model_hero_abc123".to_string()),
            )
            .expect("pack enqueued");

        state.fail_pack(pack_id, "plugin exploded".to_string());
        let drained = state.take_pending_console_errors();
        assert_eq!(drained, vec!["plugin exploded".to_string()]);
        assert!(state.take_pending_console_errors().is_empty());

        // A sibling part failure for the same pack must not queue a
        // duplicate console error (nor overwrite the original message).
        state.fail_pack(pack_id, "sibling failure".to_string());
        assert!(state.take_pending_console_errors().is_empty());
        let pack = state.packs.iter().find(|p| p.id == pack_id).expect("pack");
        assert_eq!(pack.state, PackState::Failed("plugin exploded".to_string()));
    }

    #[test]
    fn vram_budget_cap_is_floor_80_percent_of_total() {
        assert_eq!(vram_budget_cap_mb(8192), 6553);
        assert_eq!(vram_budget_cap_mb(0), 0);
        // 8192 detected: the largest step under the cap is 6144.
        assert_eq!(
            vram_budget_options_mb(8192),
            vec![0, 512, 1024, 2048, 3072, 4096, 6144]
        );
    }

    #[test]
    fn vram_budget_options_unknown_or_tiny_total_is_auto_only() {
        assert_eq!(vram_budget_options_mb(0), vec![0]);
        // floor(512 * 0.8) = 409 < 512, so even the smallest step is out.
        assert_eq!(vram_budget_options_mb(512), vec![0]);
        // Boundary: floor(640 * 0.8) = 512 admits the smallest step.
        assert_eq!(vram_budget_options_mb(640), vec![0, 512]);
    }

    #[test]
    fn vram_budget_labels_use_gb_only_for_whole_gib() {
        assert_eq!(vram_budget_label(512), "512 MB");
        assert_eq!(vram_budget_label(1024), "1 GB");
        assert_eq!(vram_budget_label(3072), "3 GB");
        assert_eq!(vram_budget_label(10240), "10 GB");
        assert_eq!(vram_budget_label(1536), "1536 MB");
    }

    #[test]
    fn auto_budget_preserves_detected_tile_bands() {
        let tile_for = |vram_mb: u64| {
            TextureUpscaleState {
                vram_mb,
                ..Default::default()
            }
            .tile_side()
        };
        assert_eq!(tile_for(4096), 256);
        assert_eq!(tile_for(8192), 512);
        assert_eq!(tile_for(16384), 1024);
        assert_eq!(tile_for(0), 256); // unknown VRAM: conservative tiles
    }

    #[test]
    fn explicit_budget_caps_the_tile_side() {
        let state = TextureUpscaleState {
            vram_mb: 24576,
            vram_budget_mb: 1024,
            ..Default::default()
        };
        assert_eq!(state.tile_side(), 256);
    }

    #[test]
    fn stale_budget_above_the_cap_is_clamped_in_the_tile_calc() {
        // 16384 budget on an 8192 total clamps to floor(80%) = 6553 MiB,
        // which lands in the 512 band (Auto on 8192 also gives 512).
        let state = TextureUpscaleState {
            vram_mb: 8192,
            vram_budget_mb: 16384,
            ..Default::default()
        };
        assert_eq!(state.tile_side(), 512);
        // Any explicit budget on an unknown total clamps to 0 (Auto tiles).
        let unknown = TextureUpscaleState {
            vram_mb: 0,
            vram_budget_mb: 32768,
            ..Default::default()
        };
        assert_eq!(unknown.tile_side(), 256);
    }

    #[test]
    fn preview_never_exceeds_the_side_cap() {
        let big = vec![7u8; (2048 * 1024 * 4) as usize];
        let preview = make_preview(&big, 2048, 1024);
        assert_eq!((preview.width, preview.height), (1024, 512));
        let small = vec![7u8; (10 * 10 * 4) as usize];
        let preview = make_preview(&small, 10, 10);
        assert_eq!((preview.width, preview.height), (10, 10));
    }

    #[test]
    fn preview_downscale_preserves_detail_difference() {
        // Before/after pair differing ONLY in 1px detail (the "after" adds
        // +80 on odd columns). A 2048 -> 1024 nearest-neighbour preview
        // samples only even columns, so both previews would be identical
        // and the review divider would show no difference. The Triangle
        // filter averages each pair, so the detail survives as a mean
        // shift; assert the buffers differ and the after preview is
        // brighter on average.
        let (w, h) = (2048u32, 64u32);
        let mut before = Vec::with_capacity((w * h * 4) as usize);
        let mut after = Vec::with_capacity((w * h * 4) as usize);
        for _y in 0..h {
            for x in 0..w {
                let base = if (x / 128) % 2 == 0 { 100u8 } else { 160u8 };
                before.extend_from_slice(&[base, base, base, 255]);
                let detail = base + u8::from(x % 2 == 1) * 80;
                after.extend_from_slice(&[detail, detail, detail, 255]);
            }
        }
        let before_preview = make_preview(&before, w, h);
        let after_preview = make_preview(&after, w, h);
        assert_eq!(
            (before_preview.width, before_preview.height),
            (1024, 32),
            "downscale dimensions must stay capped as before"
        );
        assert_eq!((after_preview.width, after_preview.height), (1024, 32));
        assert_ne!(
            before_preview.rgba, after_preview.rgba,
            "detail present only in the after source must survive the preview downscale"
        );
        let mean_offset = |rgba: &[u8]| -> f64 {
            // Mean of the red channel over all preview pixels.
            rgba.iter().step_by(4).map(|&v| f64::from(v)).sum::<f64>() / (rgba.len() / 4) as f64
        };
        let gain = mean_offset(&after_preview.rgba) - mean_offset(&before_preview.rgba);
        assert!(
            gain > 10.0,
            "after preview should keep a visible share of the +80 detail (gain {gain})"
        );
    }

    #[test]
    fn crop_rects_centered_square_and_scaled() {
        // 2048x1024 -> 4096x2048: 512 square centered in the source,
        // doubled rect centered in the destination.
        let (src, dst) = crop_rects(2048, 1024, 4096, 2048);
        assert_eq!(src, (768, 256, 512, 512));
        assert_eq!(dst, (1536, 512, 1024, 1024));
    }

    #[test]
    fn crop_rects_clamps_odd_sizes() {
        let ((sx, sy, sw, sh), (dx, dy, dw, dh)) = crop_rects(1025, 513, 2049, 1026);
        assert_eq!((sw, sh), (512, 512), "side must cap at 512");
        assert!(sx + sw <= 1025 && sy + sh <= 513, "src rect in bounds");
        assert!(dw >= 1 && dh >= 1, "dst rect must be non-empty");
        assert!(dx + dw <= 2049 && dy + dh <= 1026, "dst rect in bounds");

        // Smaller than the cap: the side is the smaller source dimension.
        let ((sx, sy, sw, sh), (dx, dy, dw, dh)) = crop_rects(256, 200, 512, 400);
        assert_eq!((sw, sh), (200, 200), "side must be min(src_w, src_h)");
        assert_eq!((sx, sy), (28, 0), "square centered in the source");
        assert!(sx + sw <= 256 && sy + sh <= 200, "src rect in bounds");
        assert!(dw >= 1 && dh >= 1, "dst rect must be non-empty");
        assert!(dx + dw <= 512 && dy + dh <= 400, "dst rect in bounds");
    }

    #[test]
    fn make_crop_pair_dims_equal_and_before_is_native() {
        let (src_w, src_h) = (2048u32, 2048u32);
        let (dst_w, dst_h) = (4096u32, 4096u32);
        let mut src = Vec::with_capacity((src_w * src_h * 4) as usize);
        for y in 0..src_h {
            for x in 0..src_w {
                src.extend_from_slice(&[
                    u8::try_from(x % 256).expect("byte"),
                    u8::try_from(y % 256).expect("byte"),
                    u8::try_from((x + y) % 256).expect("byte"),
                    255,
                ]);
            }
        }
        let dst = vec![128u8; (dst_w * dst_h * 4) as usize];

        let (before, after) = make_crop_pair(&src, src_w, src_h, &dst, dst_w, dst_h);
        assert_eq!((before.width, before.height), (512, 512));
        assert_eq!((after.width, after.height), (512, 512), "dims must match");

        // The before crop is the native source center square, byte for byte.
        let mut expected = Vec::with_capacity(512 * 512 * 4);
        for y in 768..768 + 512 {
            for x in 768..768 + 512 {
                let offset = ((y * src_w + x) * 4) as usize;
                expected.extend_from_slice(&src[offset..offset + 4]);
            }
        }
        assert_eq!(before.rgba, expected, "before crop must be native pixels");
    }

    /// Mean absolute per-channel difference (RGB only) between two previews
    /// of equal size.
    fn mean_abs_diff(a: &PreviewData, b: &PreviewData) -> f64 {
        assert_eq!((a.width, a.height), (b.width, b.height));
        let mut total = 0u64;
        for (pa, pb) in a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0.iter())
        {
            for channel in 0..3 {
                total += u64::from(pa[channel].abs_diff(pb[channel]));
            }
        }
        let pixels = (a.width * a.height) as f64;
        total as f64 / (pixels * 3.0)
    }

    #[test]
    fn crop_pair_preserves_dst_detail_better_than_full_preview() {
        // Root-cause regression for "the split shows almost no difference":
        // the full-image previews downscale 2048->1024 (before) and
        // 4096->1024 (after), so dst-only fine detail is averaged away,
        // while the 100% crop pair keeps the before native and only halves
        // the after crop. Synthetic pair: dst = Triangle x2 upscale of a
        // smooth src + zero-mean +-40 detail (alternating every 2 dst px)
        // inside the center crop region only.
        let (src_w, src_h) = (2048u32, 512u32);
        let (dst_w, dst_h) = (4096u32, 1024u32);
        let base = |x: u32, y: u32| -> u8 { 90 + (((x / 32) + (y / 32)) % 50) as u8 };
        let mut src = Vec::with_capacity((src_w * src_h * 4) as usize);
        for y in 0..src_h {
            for x in 0..src_w {
                let v = base(x, y);
                src.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let src_buffer =
            image::ImageBuffer::from_raw(src_w, src_h, src.clone()).expect("src buffer");
        let dst_buffer = image::DynamicImage::ImageRgba8(src_buffer)
            .resize_exact(dst_w, dst_h, image::imageops::FilterType::Triangle)
            .to_rgba8();
        let mut dst = dst_buffer.into_raw();
        let (_, (dx, dy, dw, dh)) = crop_rects(src_w, src_h, dst_w, dst_h);
        for y in dy..dy + dh {
            for x in dx..dx + dw {
                let delta: i32 = if ((x - dx) / 2) % 2 == 0 { 40 } else { -40 };
                let offset = ((y * dst_w + x) * 4) as usize;
                for channel in 0..3 {
                    let value = i32::from(dst[offset + channel]) + delta;
                    dst[offset + channel] = value.clamp(0, 255) as u8;
                }
            }
        }

        let (crop_before, crop_after) = make_crop_pair(&src, src_w, src_h, &dst, dst_w, dst_h);
        let full_before = make_preview(&src, src_w, src_h);
        let full_after = make_preview(&dst, dst_w, dst_h);
        let crop_mad = mean_abs_diff(&crop_before, &crop_after);
        let full_mad = mean_abs_diff(&full_before, &full_after);
        println!("crop MAD {crop_mad:.3} vs full-preview MAD {full_mad:.3}");
        assert!(
            crop_mad > 10.0,
            "crop pair must keep the dst detail visible (MAD {crop_mad})"
        );
        assert!(
            crop_mad > full_mad,
            "crop MAD {crop_mad} must beat full-preview MAD {full_mad}"
        );
        assert!(
            full_mad < crop_mad * 0.5,
            "full previews should mostly average the detail away \
             (full {full_mad} vs crop {crop_mad})"
        );
        // Root cause in numbers: the +-40 dst detail averages to almost
        // exactly zero in the full-image previews (measured ~0.02).
        assert!(
            full_mad < 1.0,
            "full-preview MAD should be near zero (got {full_mad})"
        );
    }
}
