use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use super::ModelTextureInfo;
use super::glb::encode_png_rgba;
use super::preview::{
    PreviewData, fit_to_tier, make_crop_pair, make_preview, pixels_are_all_transparent_black,
};
use super::{apply_pack_to_glb, extract_rgba, list_model_textures};

/// Everything the background worker needs, captured at enqueue time.
pub(super) struct JobSpec {
    pub(super) id: u64,
    pub(super) disk_path: PathBuf,
    pub(super) image_index: usize,
    pub(super) model_name: String,
    pub(super) model_id: Option<String>,
    pub(super) texture_label: String,
    pub(super) entry_path: String,
    pub(super) entry_name: String,
    pub(super) entry_category: Option<String>,
    pub(super) dst_width: u32,
    pub(super) dst_height: u32,
    pub(super) tile_side: u32,
    pub(super) sharpen_x100: i32,
    pub(super) plugin_path: PathBuf,
    pub(super) cancel: Arc<AtomicBool>,
}

pub(super) enum WorkerCmd {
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
pub(super) struct ReviewData {
    pub(super) job_id: u64,
    pub(super) model_name: String,
    pub(super) model_id: Option<String>,
    pub(super) texture_label: String,
    pub(super) src_width: u32,
    pub(super) src_height: u32,
    pub(super) dst_width: u32,
    pub(super) dst_height: u32,
    pub(super) backend: String,
    pub(super) temp_png: PathBuf,
    pub(super) glb_path: PathBuf,
    pub(super) image_index: usize,
    pub(super) entry_path: String,
    pub(super) entry_name: String,
    pub(super) entry_category: Option<String>,
    pub(super) before: PreviewData,
    pub(super) after: PreviewData,
    pub(super) crop_before: PreviewData,
    pub(super) crop_after: PreviewData,
}

pub(super) enum WorkerEvent {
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
pub(super) fn run_worker(cmd_rx: Receiver<WorkerCmd>, event_tx: Sender<WorkerEvent>) {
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
pub(super) struct TempFileGuard {
    pub(super) path: PathBuf,
    pub(super) armed: bool,
}

impl TempFileGuard {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    pub(super) fn disarm(&mut self) {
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
