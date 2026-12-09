//! Thumbnails of the models shown in the model library cards.
//!
//! The engine does not render per-model previews yet (the editor draws the
//! scene straight into the swapchain, with no offscreen model path), so the
//! editor owns the cache and the card layout: [`ModelThumbnailCache`] keeps one
//! entry per `model_id`, asks the [`ModelPreviewSource`] for at most one image
//! per frame and stores the RGBA result as an egui texture. When the engine
//! exposes a preview render, only a new source needs to be plugged in here.

use std::collections::HashMap;

use crate::editor::assets::AssetEntry;

/// Side of a thumbnail in pixels (small enough to live inside a card).
pub(crate) const THUMBNAIL_SIZE: usize = 64;

/// Maximum number of preview requests the cache issues per frame.
pub(crate) const REQUESTS_PER_FRAME: usize = 1;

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

/// No preview backend: keeps the cube icon until the engine can render one.
pub(crate) struct NoPreviewSource;

impl ModelPreviewSource for NoPreviewSource {
    fn request(&mut self, _model: &AssetEntry) -> bool {
        false
    }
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
    /// Texture uploaded in the native window's egui context. Dropped by
    /// [`ModelThumbnailCache::clear_textures`] when that window closes.
    texture: Option<egui::TextureHandle>,
}

/// Cache of model thumbnails keyed by `model_id`.
#[derive(Default)]
pub(crate) struct ModelThumbnailCache {
    entries: HashMap<String, ThumbnailEntry>,
    budget: usize,
}

impl ModelThumbnailCache {
    /// Resets the per-frame request budget.
    pub(crate) fn begin_frame(&mut self) {
        self.budget = REQUESTS_PER_FRAME;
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
    /// per-frame budget. Models already cached (pending, ready or failed) are
    /// not requested again.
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
            if self.entries.contains_key(model_id) {
                continue;
            }
            self.budget -= 1;
            let state = if source.request(model) {
                ThumbnailState::Pending
            } else {
                ThumbnailState::Failed
            };
            self.insert(model_id, fingerprint(model), state);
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
    }

    pub(crate) fn state(&self, model_id: &str) -> Option<&ThumbnailState> {
        self.entries.get(model_id).map(|entry| &entry.state)
    }

    /// Texture for a ready thumbnail, uploaded once per egui context. Returns
    /// `None` while the preview is pending, failed or unknown.
    pub(crate) fn texture(
        &mut self,
        ctx: &egui::Context,
        model_id: &str,
    ) -> Option<egui::TextureHandle> {
        let entry = self.entries.get_mut(model_id)?;
        let ThumbnailState::Ready(image) = &entry.state else {
            return None;
        };
        if entry.texture.is_none() {
            entry.texture = Some(ctx.load_texture(
                format!("model_thumbnail_{model_id}"),
                image.clone(),
                egui::TextureOptions::LINEAR,
            ));
        }
        entry.texture.clone()
    }

    /// Drops the egui textures: handles belong to the native modal window's
    /// context and die with it.
    pub(crate) fn clear_textures(&mut self) {
        for entry in self.entries.values_mut() {
            entry.texture = None;
        }
    }

    fn insert(&mut self, model_id: &str, fingerprint: String, state: ThumbnailState) {
        self.entries.insert(
            model_id.to_string(),
            ThumbnailEntry {
                fingerprint,
                state,
                texture: None,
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
}
