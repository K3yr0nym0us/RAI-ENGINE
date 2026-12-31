use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use super::preview::preview_to_color_image;
use super::types::effective_vram_mb;
use super::worker::{JobSpec, WorkerCmd, WorkerEvent, run_worker};
use super::{
    FinishedPart, JobRecord, JobState, ModelTextureInfo, PackRecord, PackReview, PackReviewItem,
    PackState, ensure_selection_in_filter, filtered_model_entries, next_tier_for, pack_summary,
    resolve_source_path, target_dimensions,
};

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
    pub(super) pending_console_errors: Vec<String>,
    /// Pack whose accept IO runs on the worker (review stays open with
    /// Accept/Reject disabled) until `poll` drains the outcome.
    pub accepting_pack: Option<u64>,
    /// Completed accepts waiting for `EditorApp::ui` to send the
    /// `load_model_asset` reimport exactly once (copy path, name,
    /// category), mirroring `pending_console_errors`.
    pub(super) pending_reimports: Vec<(String, String, Option<String>)>,
    /// Accept failure messages waiting to be logged to the editor
    /// console exactly once by `EditorApp::ui`.
    pub(super) pending_accept_errors: Vec<String>,
    pub(super) cmd_tx: Option<Sender<WorkerCmd>>,
    pub(super) event_rx: Option<Receiver<WorkerEvent>>,
    pub(super) next_job_id: u64,
    pub(super) next_pack_id: u64,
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

    /// Whether a background pack or a queued accepted-model reimport can still
    /// change the project.
    #[must_use]
    pub fn has_pending_work(&self) -> bool {
        self.active_pack().is_some() || !self.pending_reimports.is_empty()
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
    pub(super) fn fail_pack(&mut self, pack_id: u64, message: String) {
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
                        // Part without a pack: discard temp.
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
