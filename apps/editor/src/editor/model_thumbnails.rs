//! Thumbnails of the models shown in the model library cards.
//!
//! [`ModelThumbnailCache`] keeps one entry per `model_id`, asks the
//! [`ModelPreviewSource`] for at most one image per frame and stores the RGBA
//! result as an egui texture. [`EnginePreviewSource`] is the real backend: it
//! sends `render_model_thumbnail` to the in-process engine and matches the
//! asynchronous `model_thumbnail` replies, so the cards show the rendered model
//! instead of the generic cube once it is ready.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::editor::assets::AssetEntry;

/// Side of a thumbnail in pixels (small enough to live inside a card).
pub(crate) const THUMBNAIL_SIZE: usize = 64;

/// Maximum number of preview requests the cache issues per frame.
pub(crate) const REQUESTS_PER_FRAME: usize = 1;

/// How many times a preview may be requested for the same model data before
/// giving up and keeping the placeholder icon.
const FAILED_MAX_ATTEMPTS: u32 = 3;

/// Backoff before re-requesting a failed preview (1s, 2s, ...). A transient
/// engine failure (busy GPU, capture during a texture repack) must not leave
/// the card preview-less merely because the model data never changes.
fn failed_retry_delay(attempts: u32) -> Duration {
    Duration::from_secs(1u64 << attempts.saturating_sub(1).min(3))
}

/// Backend that produces model previews.
///
/// The engine-side implementation will send its preview command and report the
/// request as accepted; the finished RGBA arrives later through
/// [`ModelPreviewSource::drain`] and [`ModelThumbnailCache::apply_results`].
pub(crate) trait ModelPreviewSource {
    /// Starts a preview for `model`. Returns `true` when the request was
    /// accepted (the image will arrive through [`Self::drain`]) and `false`
    /// when this model cannot have a preview.
    fn request(&mut self, model: &AssetEntry) -> bool;

    /// Finished previews since the last frame. The engine source will fill it
    /// from its preview events; the default is empty.
    fn drain(&mut self) -> Vec<PreviewResult> {
        Vec::new()
    }
}

/// Image (or failure) produced for a previously requested model.
pub(crate) struct PreviewResult {
    pub model_id: String,
    /// Model data identity at request time; a re-import discards the result.
    pub fingerprint: String,
    pub image: Result<egui::ColorImage, ()>,
}

/// Backend backed by the in-process engine: each request becomes a
/// `render_model_thumbnail` command and the engine answers later with a
/// `model_thumbnail` event.
#[derive(Default)]
struct EnginePreviewSource {
    next_request: u64,
    /// `model_id` → (`request_id`, fingerprint at request time).
    in_flight: HashMap<String, (u64, String)>,
    results: Vec<PreviewResult>,
    /// Commands to flush to the engine after the frame.
    commands: Vec<Value>,
}

impl EnginePreviewSource {
    fn queue(&mut self, model: &AssetEntry) -> bool {
        let Some(model_id) = model.model_id.as_deref() else {
            return false;
        };
        // Same model data already requested: the cache keeps it pending.
        // A changed fingerprint (re-import/state change) supersedes the old
        // request; its late reply is discarded by the request id.
        let current = fingerprint(model);
        if self
            .in_flight
            .get(model_id)
            .is_some_and(|(_, pending)| *pending == current)
        {
            return true;
        }
        self.next_request = self.next_request.wrapping_add(1);
        let request_id = self.next_request;
        self.in_flight
            .insert(model_id.to_string(), (request_id, current));
        self.commands.push(json!({
            "cmd": "render_model_thumbnail",
            "model_id": model_id,
            "size": THUMBNAIL_SIZE,
            "request_id": request_id,
        }));
        true
    }

    /// Matches a `model_thumbnail` event with the request that produced it.
    /// Stale replies (another request id) are dropped.
    fn accept_event(&mut self, event: &Value) {
        let Some(model_id) = event.get("model_id").and_then(Value::as_str) else {
            return;
        };
        let Some(request_id) = event.get("request_id").and_then(Value::as_u64) else {
            return;
        };
        let Some((expected, fingerprint)) = self.in_flight.get(model_id) else {
            return;
        };
        if *expected != request_id {
            return;
        }
        let fingerprint = fingerprint.clone();
        self.in_flight.remove(model_id);
        self.results.push(PreviewResult {
            model_id: model_id.to_string(),
            fingerprint,
            image: decode_thumbnail(event),
        });
    }
}

impl ModelPreviewSource for EnginePreviewSource {
    fn request(&mut self, model: &AssetEntry) -> bool {
        self.queue(model)
    }

    fn drain(&mut self) -> Vec<PreviewResult> {
        std::mem::take(&mut self.results)
    }
}

/// RGBA8 payload of a `model_thumbnail` event; `Err` keeps the card icon.
fn decode_thumbnail(event: &Value) -> Result<egui::ColorImage, ()> {
    if event.get("error").is_some_and(|error| !error.is_null()) {
        return Err(());
    }
    let size = event.get("size").and_then(Value::as_array).ok_or(())?;
    let width = size.first().and_then(Value::as_u64).ok_or(())? as usize;
    let height = size.get(1).and_then(Value::as_u64).ok_or(())? as usize;
    if width == 0 || height == 0 {
        return Err(());
    }
    let rgba: Vec<u8> = event
        .get("rgba")
        .and_then(Value::as_array)
        .ok_or(())?
        .iter()
        .map(|value| value.as_u64().unwrap_or(0) as u8)
        .collect();
    if rgba.len() < width * height * 4 {
        return Err(());
    }
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &rgba[..width * height * 4],
    ))
}

#[derive(Debug, Clone)]
pub(crate) enum ThumbnailState {
    Pending,
    Ready(egui::ColorImage),
    Failed,
}

struct ThumbnailEntry {
    /// Identity of the model data the image was made from; a re-import changes
    /// it and invalidates the cached image.
    fingerprint: String,
    state: ThumbnailState,
    /// Texture uploaded in some egui context, together with that context:
    /// handles are bound to the texture manager that created them, so a
    /// handle from a dead window context must never be painted with another
    /// one (the renderer fails with `Bad texture ID`).
    texture: Option<egui::TextureHandle>,
    /// Context that uploaded [`Self::texture`] (`egui::Context` equality is
    /// inner-`Arc` identity, and holding the clone keeps that identity
    /// unambiguous). `None` whenever there is no texture.
    texture_ctx: Option<egui::Context>,
    /// Requests issued for this model data (bounded retries after failure).
    attempts: u32,
    /// When the current attempt failed; drives the retry backoff.
    failed_at: Option<Instant>,
}

/// Cache of model thumbnails keyed by `model_id`.
#[derive(Default)]
pub(crate) struct ModelThumbnailCache {
    entries: HashMap<String, ThumbnailEntry>,
    budget: usize,
    /// Engine-backed preview backend shared by every modal.
    source: EnginePreviewSource,
}

impl ModelThumbnailCache {
    /// Resets the per-frame request budget.
    pub(crate) fn begin_frame(&mut self) {
        self.budget = REQUESTS_PER_FRAME;
    }

    /// One frame of thumbnail work for the visible models: sync the cache with
    /// the live asset list, request at most one preview and apply finished
    /// ones. Returns the engine commands to send (already deduplicated).
    pub(crate) fn pump<'a>(
        &mut self,
        models: &[AssetEntry],
        visible: impl IntoIterator<Item = &'a AssetEntry>,
    ) -> Vec<Value> {
        self.begin_frame();
        self.sync(models);
        let mut source = std::mem::take(&mut self.source);
        self.request_visible(visible, &mut source);
        self.apply_results(source.drain());
        let commands = std::mem::take(&mut source.commands);
        self.source = source;
        commands
    }

    /// Routes an engine `model_thumbnail` event to the request that asked for it.
    pub(crate) fn handle_engine_event(&mut self, event: &Value) {
        self.source.accept_event(event);
        let results = self.source.drain();
        self.apply_results(results);
    }

    /// Drops cached thumbnails whose model disappeared or changed (a re-import
    /// replaces the asset, so the old image must not survive).
    pub(crate) fn sync(&mut self, models: &[AssetEntry]) {
        let live: HashMap<&str, String> = models
            .iter()
            .filter_map(|model| Some((model.model_id.as_deref()?, fingerprint(model))))
            .collect();
        self.entries.retain(|model_id, entry| {
            live.get(model_id.as_str())
                .is_some_and(|current| *current == entry.fingerprint)
        });
    }

    /// Asks the source for previews of the visible models, respecting the
    /// per-frame budget. Models already cached (pending or ready) are not
    /// requested again; a failed entry is re-requested after a backoff, up
    /// to [`FAILED_MAX_ATTEMPTS`] attempts per model data. Models that are
    /// still importing (or failed to import) are skipped: asking the engine
    /// for their preview would only start the wait long before the model
    /// (and its textures) exist on the GPU.
    pub(crate) fn request_visible<'a>(
        &mut self,
        models: impl IntoIterator<Item = &'a AssetEntry>,
        source: &mut impl ModelPreviewSource,
    ) {
        for model in models {
            if self.budget == 0 {
                break;
            }
            let Some(model_id) = model.model_id.as_deref() else {
                continue;
            };
            if !model.is_selectable() {
                continue;
            }
            let mut attempts = 1;
            if let Some(entry) = self.entries.get(model_id) {
                let retry_due = matches!(entry.state, ThumbnailState::Failed)
                    && entry.attempts < FAILED_MAX_ATTEMPTS
                    && entry.failed_at.is_some_and(|failed_at| {
                        failed_at.elapsed() >= failed_retry_delay(entry.attempts)
                    });
                if !retry_due {
                    continue;
                }
                attempts = entry.attempts + 1;
                self.entries.remove(model_id);
            }
            self.budget -= 1;
            let state = if source.request(model) {
                ThumbnailState::Pending
            } else {
                ThumbnailState::Failed
            };
            let failed_at = matches!(state, ThumbnailState::Failed).then(Instant::now);
            self.insert(model_id, fingerprint(model), state, attempts, failed_at);
        }
    }

    /// Applies the previews finished by the source since the last frame.
    pub(crate) fn apply_results(&mut self, results: impl IntoIterator<Item = PreviewResult>) {
        for result in results {
            match result.image {
                Ok(image) => self.complete(&result.model_id, &result.fingerprint, image),
                Err(()) => self.fail(&result.model_id, &result.fingerprint),
            }
        }
    }

    /// Stores a preview that finished asynchronously. Ignored if the model was
    /// re-imported while the request was in flight.
    pub(crate) fn complete(&mut self, model_id: &str, fingerprint: &str, image: egui::ColorImage) {
        let Some(entry) = self.entries.get_mut(model_id) else {
            return;
        };
        if entry.fingerprint != fingerprint {
            return;
        }
        entry.state = ThumbnailState::Ready(image);
        entry.texture = None;
        entry.texture_ctx = None;
        entry.failed_at = None;
    }

    /// Marks an in-flight request as failed. Same staleness rule as
    /// [`Self::complete`].
    pub(crate) fn fail(&mut self, model_id: &str, fingerprint: &str) {
        let Some(entry) = self.entries.get_mut(model_id) else {
            return;
        };
        if entry.fingerprint != fingerprint {
            return;
        }
        entry.state = ThumbnailState::Failed;
        entry.texture = None;
        entry.texture_ctx = None;
        entry.failed_at = Some(Instant::now());
    }

    pub(crate) fn state(&self, model_id: &str) -> Option<&ThumbnailState> {
        self.entries.get(model_id).map(|entry| &entry.state)
    }

    /// Texture for a ready thumbnail, uploaded once per egui context. Returns
    /// `None` while the preview is pending, failed or unknown.
    ///
    /// A handle cached for a *different* context (a previous native window,
    /// already destroyed) is never reused: the image is re-uploaded into
    /// `ctx` instead. This matters because some close paths do not call
    /// [`Self::clear_textures`] (closing the window with its X button drops
    /// the window without going through the host transition that clears),
    /// and painting a foreign `TextureId` aborts the whole modal frame.
    pub(crate) fn texture(
        &mut self,
        ctx: &egui::Context,
        model_id: &str,
    ) -> Option<egui::TextureHandle> {
        let entry = self.entries.get_mut(model_id)?;
        let ThumbnailState::Ready(image) = &entry.state else {
            return None;
        };
        if entry.texture_ctx.as_ref().is_some_and(|owner| owner != ctx) {
            entry.texture = None;
            entry.texture_ctx = None;
        }
        if entry.texture.is_none() {
            entry.texture = Some(ctx.load_texture(
                format!("model_thumbnail_{model_id}"),
                image.clone(),
                egui::TextureOptions::LINEAR,
            ));
            entry.texture_ctx = Some(ctx.clone());
        }
        entry.texture.clone()
    }

    /// Drops the egui textures. Optional prompt cleanup: [`Self::texture`]
    /// already re-validates the owning context on every call, so a missed
    /// clear no longer breaks reopening the window.
    pub(crate) fn clear_textures(&mut self) {
        for entry in self.entries.values_mut() {
            entry.texture = None;
            entry.texture_ctx = None;
        }
    }

    fn insert(
        &mut self,
        model_id: &str,
        fingerprint: String,
        state: ThumbnailState,
        attempts: u32,
        failed_at: Option<Instant>,
    ) {
        self.entries.insert(
            model_id.to_string(),
            ThumbnailEntry {
                fingerprint,
                state,
                texture: None,
                texture_ctx: None,
                attempts,
                failed_at,
            },
        );
    }
}

/// Identity of the model data: a re-import, a new baked asset or a state
/// change produces a different value and invalidates the cached thumbnail.
fn fingerprint(model: &AssetEntry) -> String {
    format!(
        "{}|{}|{}|{}",
        model.model_id.as_deref().unwrap_or_default(),
        model.path,
        model.asset.as_deref().unwrap_or_default(),
        model.state.as_deref().unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, asset: &str, state: &str) -> AssetEntry {
        AssetEntry {
            id: None,
            name: name.to_string(),
            path: format!("C:/models/{name}.glb"),
            model_id: Some(format!("model_{name}")),
            asset: Some(asset.to_string()),
            category: Some("object".to_string()),
            state: Some(state.to_string()),
            scene_id: None,
        }
    }

    fn image() -> egui::ColorImage {
        egui::ColorImage::filled([2, 2], egui::Color32::RED)
    }

    fn result(model: &AssetEntry, image: Result<egui::ColorImage, ()>) -> PreviewResult {
        PreviewResult {
            model_id: model.model_id.clone().unwrap(),
            fingerprint: fingerprint(model),
            image,
        }
    }

    struct FakeSource {
        calls: usize,
        accepted: bool,
        results: Vec<PreviewResult>,
    }

    impl ModelPreviewSource for FakeSource {
        fn request(&mut self, _model: &AssetEntry) -> bool {
            self.calls += 1;
            self.accepted
        }

        fn drain(&mut self) -> Vec<PreviewResult> {
            std::mem::take(&mut self.results)
        }
    }

    #[test]
    fn requests_at_most_one_preview_per_frame() {
        let models = [
            model("a", "a.raiasset", "ready"),
            model("b", "b.raiasset", "ready"),
        ];
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };

        cache.begin_frame();
        cache.request_visible(models.iter(), &mut source);
        assert_eq!(source.calls, 1);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Pending)
        ));
        assert!(cache.state("model_b").is_none());

        cache.begin_frame();
        cache.request_visible(models.iter(), &mut source);
        assert_eq!(source.calls, 2);
        assert!(cache.state("model_b").is_some());

        // Already requested: no more calls even with budget left.
        cache.begin_frame();
        cache.request_visible(models.iter(), &mut source);
        assert_eq!(source.calls, 2);
    }

    #[test]
    fn pending_preview_completes_only_for_the_same_model_data() {
        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };
        cache.begin_frame();
        cache.request_visible([&model], &mut source);

        // A stale answer (model re-imported meanwhile) is ignored.
        let mut stale = result(&model, Ok(image()));
        stale.fingerprint = "stale".to_string();
        cache.apply_results([stale]);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Pending)
        ));

        cache.apply_results([result(&model, Ok(image()))]);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Ready(_))
        ));
    }

    #[test]
    fn failed_preview_keeps_the_placeholder() {
        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        cache.apply_results([result(&model, Err(()))]);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Failed)
        ));
        assert!(
            cache
                .texture(&egui::Context::default(), "model_a")
                .is_none()
        );
    }

    #[test]
    fn importing_models_are_not_requested_until_selectable() {
        let mut model = model("a", "a.raiasset", "importing");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };

        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 0);
        assert!(cache.state("model_a").is_none());

        model.state = Some("ready".to_string());
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 1);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Pending)
        ));
    }

    #[test]
    fn failed_preview_retries_after_backoff_until_max_attempts() {
        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };

        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        cache.apply_results([result(&model, Err(()))]);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Failed)
        ));

        // Backoff not elapsed yet: no immediate retry.
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 1);

        let backdate_failure = |cache: &mut ModelThumbnailCache| {
            let entry = cache.entries.get_mut("model_a").expect("failed entry");
            entry.failed_at = Instant::now()
                .checked_sub(Duration::from_secs(60))
                .or(Some(Instant::now()));
        };

        backdate_failure(&mut cache);
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 2);

        cache.apply_results([result(&model, Err(()))]);
        backdate_failure(&mut cache);
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 3);

        // Attempts exhausted: the placeholder stays, no more requests.
        cache.apply_results([result(&model, Err(()))]);
        backdate_failure(&mut cache);
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 3);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Failed)
        ));
    }

    #[test]
    fn reimport_or_state_change_invalidates_the_cached_preview() {
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };
        let original = model("a", "a_2048.raiasset", "ready");
        cache.begin_frame();
        cache.request_visible([&original], &mut source);
        cache.apply_results([result(&original, Ok(image()))]);
        assert!(cache.state("model_a").is_some());

        // Same data: survives the sync.
        cache.sync(std::slice::from_ref(&original));
        assert!(cache.state("model_a").is_some());

        // New baked asset: dropped.
        let reimported = model("a", "a_4096.raiasset", "ready");
        cache.sync(std::slice::from_ref(&reimported));
        assert!(cache.state("model_a").is_none());

        // State transition (import in progress): dropped too.
        cache.begin_frame();
        cache.request_visible([&reimported], &mut source);
        let importing = model("a", "a_4096.raiasset", "importing");
        cache.sync(std::slice::from_ref(&importing));
        assert!(cache.state("model_a").is_none());
    }

    #[test]
    fn unavailable_backend_is_not_retried() {
        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: false,
            results: Vec::new(),
        };
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Failed)
        ));

        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        assert_eq!(source.calls, 1);
    }

    #[test]
    fn texture_is_uploaded_once_per_ready_image() {
        let ctx = egui::Context::default();
        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };
        cache.begin_frame();
        cache.request_visible([&model], &mut source);
        cache.apply_results([result(&model, Ok(image()))]);

        let first = cache.texture(&ctx, "model_a").expect("ready texture");
        let second = cache.texture(&ctx, "model_a").expect("cached texture");
        assert_eq!(first.id(), second.id());

        // Closing the native window drops the handles for its context.
        cache.clear_textures();
        assert!(cache.texture(&ctx, "model_a").is_some());
    }

    #[test]
    fn texture_is_reuploaded_when_the_context_changes() {
        // Regression: every native modal window owns a fresh egui context,
        // and some close paths (its X button, QuickBuild) never call
        // `clear_textures`. Reopening the library then reused a texture id
        // from the dead context and the renderer aborted the frame with
        // `Bad texture ID: Managed(2)`, leaving the modal blank.
        let ctx_a = egui::Context::default();
        let ctx_b = egui::Context::default();
        let first = model("a", "a.raiasset", "ready");
        let second = model("b", "b.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let mut source = FakeSource {
            calls: 0,
            accepted: true,
            results: Vec::new(),
        };
        cache.begin_frame();
        cache.request_visible([&first], &mut source);
        cache.begin_frame();
        cache.request_visible([&second], &mut source);
        cache.apply_results([result(&first, Ok(image())), result(&second, Ok(image()))]);

        // First window: font atlas is Managed(0), so the two thumbnails get
        // Managed(1) and Managed(2) in this context.
        let a_first = cache.texture(&ctx_a, "model_a").expect("ready texture");
        let a_second = cache.texture(&ctx_a, "model_b").expect("ready texture");
        assert_ne!(a_first.id(), a_second.id());
        // Same context (cloned handles included): cached, no re-upload.
        assert_eq!(
            cache.texture(&ctx_a.clone(), "model_b").unwrap().id(),
            a_second.id()
        );

        // Reopened window: a fresh context whose manager knows only the
        // font atlas. Painting the stale Managed(2) here is what aborted
        // the modal frame; the thumbnail must be re-uploaded instead.
        let b_second = cache.texture(&ctx_b, "model_b").expect("ready texture");
        {
            let mgr = ctx_b.tex_manager();
            let mgr = mgr.read();
            let meta = mgr
                .meta(b_second.id())
                .expect("thumbnail re-uploaded into the new context");
            assert_eq!(meta.name, "model_thumbnail_model_b");
        }
        assert_eq!(
            cache.texture(&ctx_b, "model_b").unwrap().id(),
            b_second.id()
        );

        // Back in the first context the handle is likewise re-uploaded
        // (a new id there), never the foreign one.
        let a_second_again = cache.texture(&ctx_a, "model_b").expect("ready texture");
        assert_ne!(a_second_again.id(), a_second.id());
        {
            let mgr = ctx_a.tex_manager();
            let mgr = mgr.read();
            assert!(mgr.meta(a_second_again.id()).is_some());
        }
    }

    #[test]
    fn engine_source_requests_once_and_matches_the_reply() {
        use serde_json::json;

        let model = model("a", "a.raiasset", "ready");
        let mut source = EnginePreviewSource::default();
        assert!(source.request(&model));
        assert_eq!(source.commands.len(), 1);
        let command = source.commands[0].clone();
        assert_eq!(command["cmd"], json!("render_model_thumbnail"));
        assert_eq!(command["size"], json!(THUMBNAIL_SIZE));
        let request_id = command["request_id"].as_u64().unwrap();

        // While in flight the same model is not requested twice.
        assert!(source.request(&model));
        assert_eq!(source.commands.len(), 1);

        // A reply for another request id is stale and ignored.
        source.accept_event(&json!({
            "event": "model_thumbnail",
            "model_id": "model_a",
            "request_id": request_id + 1,
            "size": [1, 1],
            "rgba": [1, 2, 3, 4],
        }));
        assert!(source.drain().is_empty());

        // The matching reply carries the fingerprint captured at request time.
        source.accept_event(&json!({
            "event": "model_thumbnail",
            "model_id": "model_a",
            "request_id": request_id,
            "size": [1, 1],
            "rgba": [1, 2, 3, 4],
        }));
        let results = source.drain();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].fingerprint, fingerprint(&model));
        assert!(results[0].image.is_ok());
    }

    #[test]
    fn engine_error_reply_keeps_the_card_icon() {
        use serde_json::json;

        let model = model("a", "a.raiasset", "ready");
        let mut cache = ModelThumbnailCache::default();
        let commands = cache.pump(std::slice::from_ref(&model), [&model]);
        assert_eq!(commands.len(), 1);
        let request_id = commands[0]["request_id"].as_u64().unwrap();
        cache.handle_engine_event(&json!({
            "event": "model_thumbnail",
            "model_id": "model_a",
            "request_id": request_id,
            "size": [0, 0],
            "rgba": [],
            "error": "boom",
        }));
        assert!(matches!(
            cache.state("model_a"),
            Some(ThumbnailState::Failed)
        ));
        assert!(
            cache
                .texture(&egui::Context::default(), "model_a")
                .is_none()
        );
    }
}
