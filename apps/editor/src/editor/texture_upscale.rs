//! Texture Upscale plugin window state: model texture listing, background
//! job queue and before/after review.
//!
//! Flow (card #46): pick an imported 3D model -> its textures grouped by
//! resolution tier -> "Enhance texture" queues a background job -> closing
//! the window never cancels queued/running jobs -> on finish an independent
//! review window compares before/after -> Accept replaces the texture
//! embedded in the model's `.glb` source (keeping a one-time
//! `.pre-texture-upscale.bak` backup) and re-imports the model through the
//! engine's normal `load_model_asset` pipeline, which re-bakes its tiers;
//! Reject deletes the temporary PNG.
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

/// User-facing record of a queued job.
#[derive(Debug, Clone)]
pub struct JobRecord {
    pub id: u64,
    pub model_name: String,
    pub texture_label: String,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub state: JobState,
    cancel: Arc<AtomicBool>,
}

/// A finished job waiting for the Accept/Reject decision.
pub struct ReviewItem {
    pub job_id: u64,
    pub model_name: String,
    pub texture_label: String,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    /// Backend name reported by the plugin (shown verbatim).
    pub backend: String,
    pub temp_png: PathBuf,
    pub glb_path: PathBuf,
    pub image_index: usize,
    pub entry_path: String,
    pub entry_name: String,
    pub entry_category: Option<String>,
    pub before: egui::ColorImage,
    pub after: egui::ColorImage,
}

/// Everything the background worker needs, captured at enqueue time.
struct JobSpec {
    id: u64,
    disk_path: PathBuf,
    image_index: usize,
    model_name: String,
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
    Enqueue(JobSpec),
    Cancel(u64),
}

struct PreviewData {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

struct ReviewData {
    job_id: u64,
    model_name: String,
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
}

enum WorkerEvent {
    Progress { id: u64, percent: u32 },
    Finished(ReviewData),
    Failed { id: u64, message: String },
    Cancelled { id: u64 },
}

/// State of the Texture Upscale window and its background queue.
pub struct TextureUpscaleState {
    pub open: bool,
    pub review_open: bool,
    /// Detected VRAM in MiB (0 = unknown -> conservative tiles).
    pub vram_mb: u64,
    pub selected_model: Option<String>,
    pub textures: Vec<ModelTextureInfo>,
    pub textures_error: Option<String>,
    /// Target tier draft: 0 = auto (next tier above the texture).
    pub target_tier: u32,
    pub jobs: Vec<JobRecord>,
    pub reviews: Vec<ReviewItem>,
    /// egui texture handles for the review window (die with its context;
    /// cleared when the review window closes, like the model library).
    pub review_textures: HashMap<u64, (egui::TextureHandle, egui::TextureHandle)>,
    pub backend_name: Option<String>,
    cmd_tx: Option<Sender<WorkerCmd>>,
    event_rx: Option<Receiver<WorkerEvent>>,
    next_job_id: u64,
}

impl Default for TextureUpscaleState {
    fn default() -> Self {
        Self {
            open: false,
            review_open: false,
            vram_mb: 0,
            selected_model: None,
            textures: Vec::new(),
            textures_error: None,
            target_tier: 0,
            jobs: Vec::new(),
            reviews: Vec::new(),
            review_textures: HashMap::new(),
            backend_name: None,
            cmd_tx: None,
            event_rx: None,
            next_job_id: 1,
        }
    }
}

impl TextureUpscaleState {
    /// Tile side budget for the current VRAM detection.
    #[must_use]
    pub fn tile_side(&self) -> u32 {
        rai_plugin_api::texture_upscale::tile_side_for_vram_mb(self.vram_mb)
    }

    /// Loads the texture list for one model entry path.
    pub fn select_model(&mut self, entry_path: &str, extract_dir: Option<&Path>) {
        self.selected_model = Some(entry_path.to_string());
        self.target_tier = 0;
        let disk = resolve_source_path(entry_path, extract_dir);
        match list_model_textures(&disk) {
            Ok(textures) => {
                self.textures = textures;
                self.textures_error = None;
            }
            Err(error) => {
                self.textures = Vec::new();
                self.textures_error = Some(error);
            }
        }
    }

    /// Enqueues one enhancement on the background worker (starting it on
    /// first use). Returns the job id.
    #[allow(clippy::too_many_arguments)]
    pub fn enqueue(
        &mut self,
        source_disk_path: PathBuf,
        image_index: usize,
        model_name: String,
        texture_label: String,
        entry_path: String,
        entry_name: String,
        entry_category: Option<String>,
        src_width: u32,
        src_height: u32,
        dst_width: u32,
        dst_height: u32,
        plugin_path: PathBuf,
    ) -> u64 {
        self.ensure_worker();
        let id = self.next_job_id;
        self.next_job_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let spec = JobSpec {
            id,
            disk_path: source_disk_path,
            image_index,
            model_name: model_name.clone(),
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
            model_name,
            texture_label,
            src_width,
            src_height,
            dst_width,
            dst_height,
            state: JobState::Queued,
            cancel,
        });
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WorkerCmd::Enqueue(spec));
        }
        id
    }

    /// Cancels a queued or running job. Queued jobs are dropped by the
    /// worker; running jobs stop at the next tile boundary. The UI flips
    /// the record immediately; the worker event confirms it.
    pub fn cancel_job(&mut self, id: u64) {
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

    /// Drains worker events (called every editor frame and by both
    /// Texture Upscale windows when they render).
    pub fn poll(&mut self) {
        let Some(rx) = &self.event_rx else {
            return;
        };
        while let Ok(event) = rx.try_recv() {
            match event {
                WorkerEvent::Progress { id, percent } => {
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id)
                        && matches!(job.state, JobState::Queued | JobState::Running { .. })
                    {
                        job.state = JobState::Running { percent };
                    }
                }
                WorkerEvent::Finished(data) => {
                    self.backend_name = Some(data.backend.clone());
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == data.job_id) {
                        job.state = JobState::AwaitingReview;
                    }
                    self.reviews.push(ReviewItem {
                        job_id: data.job_id,
                        model_name: data.model_name,
                        texture_label: data.texture_label,
                        src_width: data.src_width,
                        src_height: data.src_height,
                        dst_width: data.dst_width,
                        dst_height: data.dst_height,
                        backend: data.backend,
                        temp_png: data.temp_png,
                        glb_path: data.glb_path,
                        image_index: data.image_index,
                        entry_path: data.entry_path,
                        entry_name: data.entry_name,
                        entry_category: data.entry_category,
                        before: preview_to_color_image(&data.before),
                        after: preview_to_color_image(&data.after),
                    });
                    // The review is an independent native window: it opens
                    // even when the main plugin window was closed.
                    self.review_open = true;
                }
                WorkerEvent::Failed { id, message } => {
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id)
                        && !matches!(job.state, JobState::Cancelled)
                    {
                        job.state = JobState::Failed(message);
                    }
                }
                WorkerEvent::Cancelled { id } => {
                    if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                        job.state = JobState::Cancelled;
                    }
                }
            }
        }
    }

    /// Drops cached egui handles (the review window context died).
    pub fn clear_review_textures(&mut self) {
        self.review_textures.clear();
    }

    /// Accept: replace the embedded texture in the model source, drop the
    /// temporary PNG and return the model entry for re-import through the
    /// engine (which re-bakes its tiers). The caller owns `EditorApp`, so
    /// it sends the `load_model_asset` command itself.
    pub fn accept_review(
        &mut self,
        job_id: u64,
    ) -> Result<(String, String, Option<String>), String> {
        let Some(index) = self.reviews.iter().position(|r| r.job_id == job_id) else {
            return Err("review no longer pending".to_string());
        };
        let review = &self.reviews[index];
        let png = std::fs::read(&review.temp_png)
            .map_err(|error| format!("no se pudo leer la textura temporal: {error}"))?;
        apply_review_to_glb(&review.glb_path, review.image_index, &png)?;
        let entry = (
            review.entry_path.clone(),
            review.entry_name.clone(),
            review.entry_category.clone(),
        );
        let _ = std::fs::remove_file(&review.temp_png);
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
            job.state = JobState::Accepted;
        }
        self.reviews.remove(index);
        self.review_textures.remove(&job_id);
        if self.reviews.is_empty() {
            self.review_open = false;
        }
        Ok(entry)
    }

    /// Reject: delete the temporary PNG and forget the review.
    pub fn reject_review(&mut self, job_id: u64) {
        if let Some(index) = self.reviews.iter().position(|r| r.job_id == job_id) {
            let _ = std::fs::remove_file(&self.reviews[index].temp_png);
            self.reviews.remove(index);
        }
        self.review_textures.remove(&job_id);
        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
            job.state = JobState::Rejected;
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
                Ok(WorkerCmd::Enqueue(spec)) => queue.push_back(spec),
                Ok(WorkerCmd::Cancel(id)) => {
                    let _ = event_tx.send(WorkerEvent::Cancelled { id });
                }
                Err(_) => return,
            }
            continue;
        }
        // Drain pending commands so queued cancellations land promptly.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                WorkerCmd::Enqueue(spec) => queue.push_back(spec),
                WorkerCmd::Cancel(id) => {
                    if let Some(pos) = queue.iter().position(|s| s.id == id) {
                        let _ = queue.remove(pos);
                        let _ = event_tx.send(WorkerEvent::Cancelled { id });
                    }
                }
            }
        }
        let Some(spec) = queue.pop_front() else {
            continue;
        };
        run_job(&spec, &event_tx);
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
    // The neural backend may overshoot the requested tier (native x4 for a
    // x2 tier): fit its output to the exact tier size. This resize is only
    // a fit-to-tier step; the enhancement itself is the model's.
    let pixels = fit_to_tier(
        &enhanced.pixels,
        enhanced.width,
        enhanced.height,
        spec.dst_width,
        spec.dst_height,
    )
    .map_err(JobFailure::Failed)?;
    // Temporary PNG: deleted on Reject, consumed on Accept.
    let temp_dir = std::env::temp_dir().join("rai-texture-upscale");
    std::fs::create_dir_all(&temp_dir).map_err(|error| JobFailure::Failed(error.to_string()))?;
    let temp_png = temp_dir.join(format!("job-{}.png", spec.id));
    let png_bytes =
        encode_png_rgba(&pixels, spec.dst_width, spec.dst_height).map_err(JobFailure::Failed)?;
    std::fs::write(&temp_png, &png_bytes).map_err(|error| JobFailure::Failed(error.to_string()))?;

    let _ = event_tx.send(WorkerEvent::Finished(ReviewData {
        job_id: spec.id,
        model_name: spec.model_name.clone(),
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
    }));
    Ok(())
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

/// Effective target tier for a texture: the user's choice when it is above
/// the texture's current tier, else the next tier; `None` at the ceiling.
#[must_use]
pub fn effective_target_tier(info: &ModelTextureInfo, chosen: u32) -> Option<u32> {
    let covering = rai_plugin_api::texture_upscale::tier_covering(info.width.max(info.height));
    if chosen > covering {
        Some(chosen)
    } else if chosen == 0 {
        rai_plugin_api::texture_upscale::next_tier_side(covering)
    } else {
        None
    }
}

/// Textures grouped by covering tier side, ascending.
#[must_use]
pub fn textures_by_tier(textures: &[ModelTextureInfo]) -> Vec<(u32, Vec<&ModelTextureInfo>)> {
    let mut groups: Vec<(u32, Vec<&ModelTextureInfo>)> = Vec::new();
    for info in textures {
        match groups.iter_mut().find(|(side, _)| *side == info.tier_side) {
            Some((_, items)) => items.push(info),
            None => groups.push((info.tier_side, vec![info])),
        }
    }
    groups.sort_by_key(|(side, _)| *side);
    groups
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

/// Replaces one embedded GLB image with new PNG bytes (append-only BIN:
/// the old bytes stay as dead space, the image view is repointed).
///
/// # Errors
/// Non-GLB input, missing views or a non-embedded image are rejected.
pub fn replace_glb_embedded_image(
    glb_bytes: &[u8],
    image_index: usize,
    new_image_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    let mut glb = parse_glb(glb_bytes)?;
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

/// Accept path on disk: one-time backup + atomic replace via sibling tmp.
pub fn apply_review_to_glb(
    glb_path: &Path,
    image_index: usize,
    png_bytes: &[u8],
) -> Result<(), String> {
    let original = std::fs::read(glb_path)
        .map_err(|error| format!("no se pudo leer el GLB del modelo: {error}"))?;
    let replaced = replace_glb_embedded_image(&original, image_index, png_bytes)?;
    let backup = {
        let mut name = glb_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model.glb".to_string());
        name.push_str(".pre-texture-upscale.bak");
        glb_path.with_file_name(name)
    };
    if !backup.exists() {
        std::fs::copy(glb_path, &backup)
            .map_err(|error| format!("no se pudo guardar la copia del GLB original: {error}"))?;
    }
    let tmp = glb_path.with_file_name(format!(
        "{}.tmp-upscale",
        glb_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model.glb".to_string())
    ));
    std::fs::write(&tmp, &replaced)
        .map_err(|error| format!("no se pudo escribir el GLB actualizado: {error}"))?;
    std::fs::rename(&tmp, glb_path).map_err(|error| {
        let _ = std::fs::remove_file(&tmp);
        format!("no se pudo sustituir el GLB del modelo: {error}")
    })
}

fn make_preview(rgba: &[u8], width: u32, height: u32) -> PreviewData {
    const MAX_SIDE: u32 = 384;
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
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let sy = (y * height.max(1) / dh.max(1)).min(height.saturating_sub(1));
        for x in 0..dw {
            let sx = (x * width.max(1) / dw.max(1)).min(width.saturating_sub(1));
            let s = ((sy * width + sx) * 4) as usize;
            let d = ((y * dw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    PreviewData {
        rgba: out,
        width: dw,
        height: dh,
    }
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
    fn apply_keeps_a_one_time_backup_of_the_original_glb() {
        let dir = std::env::temp_dir().join(format!("rai_tu_apply_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("model.glb");
        let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
        std::fs::write(&path, &original).expect("write");

        apply_review_to_glb(&path, 0, &png_of(8, 8, [0, 255, 0, 255])).expect("apply");
        let backup = dir.join("model.glb.pre-texture-upscale.bak");
        assert_eq!(std::fs::read(&backup).expect("backup"), original);

        // A second accept keeps the FIRST backup untouched.
        apply_review_to_glb(&path, 0, &png_of(16, 16, [0, 255, 0, 255])).expect("apply 2");
        assert_eq!(std::fs::read(&backup).expect("backup"), original);
        let infos = list_model_textures(&path).expect("list");
        assert_eq!((infos[0].width, infos[0].height), (16, 16));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_dimensions_preserve_aspect_and_cap_at_4k() {
        assert_eq!(target_dimensions(512, 256, 1024), (1024, 512));
        assert_eq!(target_dimensions(300, 300, 512), (512, 512));
        assert_eq!(target_dimensions(4000, 100, 4096), (4096, 102));
        assert_eq!(target_dimensions(64, 64, 8192), (4096, 4096));
    }

    #[test]
    fn effective_target_tier_obeys_choice_and_ceiling() {
        let info = ModelTextureInfo {
            index: 0,
            label: "t".to_string(),
            width: 600,
            height: 300,
            tier_side: 1024,
            embedded: true,
        };
        assert_eq!(effective_target_tier(&info, 0), Some(2048));
        assert_eq!(effective_target_tier(&info, 4096), Some(4096));
        assert_eq!(effective_target_tier(&info, 1024), None);
        let top = ModelTextureInfo {
            tier_side: 4096,
            width: 4096,
            height: 4096,
            ..info.clone()
        };
        assert_eq!(effective_target_tier(&top, 0), None);
    }

    #[test]
    fn preview_never_exceeds_the_side_cap() {
        let big = vec![7u8; (800 * 400 * 4) as usize];
        let preview = make_preview(&big, 800, 400);
        assert_eq!((preview.width, preview.height), (384, 192));
        let small = vec![7u8; (10 * 10 * 4) as usize];
        let preview = make_preview(&small, 10, 10);
        assert_eq!((preview.width, preview.height), (10, 10));
    }
}
