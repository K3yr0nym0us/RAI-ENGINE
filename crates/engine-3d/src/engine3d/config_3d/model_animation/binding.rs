use super::*;

/// Model-wide legacy retarget binding (old saves / internal callers that
/// send no clip): retargets every clip of `source_model_id`.
#[derive(Clone)]
pub struct RetargetModelWideBinding {
    pub source_model_id: String,
    /// Resolved rig; `None` until `model_assets` has the source asset.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// One clip retargeted from `source_model_id` onto this entity's rig.
#[derive(Clone)]
pub struct RetargetClipBinding {
    pub clip: String,
    pub source_model_id: String,
    /// Resolved rig; `None` until `model_assets` has the source asset.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// Session/persisted retarget configuration of an entity: accumulated
/// per-clip transfers plus an optional legacy model-wide source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityRetarget {
    pub model_wide: Option<String>,
    pub clips: Vec<RetargetClipSource>,
}

impl EntityRetarget {
    /// Builds the entity's retarget state from saved fields. The
    /// accumulated list wins when present; otherwise falls back to the
    /// legacy single pair (`retarget_clip = null` = model-wide).
    pub fn from_saved(
        source_key: Option<&str>,
        retarget_clip: Option<&str>,
        retarget_clips: &[RetargetClipSource],
        model_wide_source: Option<&str>,
    ) -> Self {
        let mut state = Self::default();
        for entry in retarget_clips {
            let source = entry.source_model_id.trim();
            let clip = entry.clip.trim();
            if !source.is_empty() && !clip.is_empty() {
                state.upsert_clip(source, clip);
            }
        }
        if let Some(key) = model_wide_source
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            state.model_wide = Some(key.to_string());
        }
        if let Some(key) = source_key.map(str::trim).filter(|key| !key.is_empty()) {
            match retarget_clip.map(str::trim).filter(|clip| !clip.is_empty()) {
                Some(clip) => {
                    if state.clips.is_empty() {
                        state.upsert_clip(key, clip);
                    }
                }
                // `retarget_clip = null` is the legacy model-wide source;
                // it composes with an accumulated per-clip list (old
                // model-wide save that later received a clip send).
                None => state.model_wide = Some(key.to_string()),
            }
        }
        state
    }

    /// Adds a clip transfer; sending the same clip name again replaces its
    /// source instead of duplicating it, while preserving all other clips.
    pub fn upsert_clip(&mut self, source_model_id: &str, clip: &str) {
        if let Some(existing) = self.clips.iter_mut().find(|entry| entry.clip == clip) {
            existing.source_model_id = source_model_id.to_string();
        } else {
            self.clips.push(RetargetClipSource {
                clip: clip.to_string(),
                source_model_id: source_model_id.to_string(),
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.model_wide.is_none() && self.clips.is_empty()
    }

    /// Removes one clip transfer (`Some(clip)`) or every transfer (`None`/
    /// empty). Returns the removed source key, if any.
    pub fn remove_transfer(&mut self, clip: Option<&str>) -> Option<String> {
        let clip = clip.map(str::trim).filter(|name| !name.is_empty());
        match clip {
            Some(clip) => {
                let index = self.clips.iter().position(|entry| entry.clip == clip)?;
                Some(self.clips.remove(index).source_model_id)
            }
            None => {
                let source = self
                    .clips
                    .first()
                    .map(|entry| entry.source_model_id.clone())
                    .or_else(|| self.model_wide.clone());
                self.clips.clear();
                self.model_wide = None;
                source
            }
        }
    }
}

#[derive(Clone)]
pub struct ModelAnimationBinding {
    pub asset_path: String,
    /// Índices en `skinned_gpu_meshes` (una entrada por pieza del asset).
    pub part_gpu_indices: Vec<usize>,
    /// Capa de textura por pieza (alineada con `part_gpu_indices` / `asset.parts`).
    pub part_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_mr_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_ao_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_emissive_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    pub part_normal_tex_layers: Vec<crate::engine3d::texture::TextureLayer>,
    /// Primera pieza; compat con `MeshComponent.tex_idx`.
    pub tex_layer: crate::engine3d::texture::TextureLayer,
    /// Durable model-wide retarget source (legacy `retarget_clip = null`):
    /// retargets every clip of that source. `None` is the exact legacy path.
    pub retarget_model_wide: Option<RetargetModelWideBinding>,
    /// Accumulated per-clip retarget transfers (`set_retarget_source`
    /// commands and restored saves). Each entry retargets only its named
    /// clip from its own source; later sends add entries (or replace the
    /// source of the same clip name), preserving previous sends.
    pub retarget_clips: Vec<RetargetClipBinding>,
}

impl ModelAnimationBinding {
    /// Whether any retarget (per-clip or legacy model-wide) is configured.
    pub fn has_retarget(&self) -> bool {
        self.retarget_model_wide.is_some() || !self.retarget_clips.is_empty()
    }

    /// Source selection that applies to `clip_name`: the per-clip entry's
    /// resolved asset with its clip restriction (`Some(clip_name)`), else the
    /// legacy model-wide asset with no restriction, else `(None, None)`.
    pub fn retarget_for_clip<'a>(
        &'a self,
        clip_name: &str,
    ) -> (Option<&'a ModelAsset>, Option<&'a str>) {
        if let Some(entry) = self
            .retarget_clips
            .iter()
            .find(|entry| entry.clip == clip_name)
            && let Some(asset) = entry.source_asset.as_deref()
        {
            return (Some(asset), Some(entry.clip.as_str()));
        }
        // An unresolved per-clip entry (source asset not in memory yet) must
        // not mask a resolved model-wide fallback source.
        if let Some(wide) = &self.retarget_model_wide {
            return (wide.source_asset.as_deref(), None);
        }
        (None, None)
    }

    /// Every resolved `(source asset, clip restriction)` pair for merging
    /// clip lists: model-wide first (unrestricted), then each per-clip entry.
    pub fn retarget_pairs(&self) -> Vec<(&ModelAsset, Option<&str>)> {
        let mut pairs = Vec::new();
        if let Some(wide) = &self.retarget_model_wide
            && let Some(asset) = wide.source_asset.as_deref()
        {
            pairs.push((asset, None));
        }
        for entry in &self.retarget_clips {
            if let Some(asset) = entry.source_asset.as_deref() {
                pairs.push((asset, Some(entry.clip.as_str())));
            }
        }
        pairs
    }

    pub fn retarget_source_model_ids(&self) -> impl Iterator<Item = &str> {
        self.retarget_model_wide
            .iter()
            .map(|wide| wide.source_model_id.as_str())
            .chain(
                self.retarget_clips
                    .iter()
                    .map(|entry| entry.source_model_id.as_str()),
            )
    }

    /// First resolved source rig (model-wide, else first per-clip entry).
    pub fn primary_source_asset(&self) -> Option<&ModelAsset> {
        self.retarget_model_wide
            .as_ref()
            .and_then(|wide| wide.source_asset.as_deref())
            .or_else(|| {
                self.retarget_clips
                    .iter()
                    .find_map(|entry| entry.source_asset.as_deref())
            })
    }

    /// Pure persisted/session view of the binding's retarget configuration.
    pub fn retarget_state(&self) -> EntityRetarget {
        EntityRetarget {
            model_wide: self
                .retarget_model_wide
                .as_ref()
                .map(|wide| wide.source_model_id.clone()),
            clips: self
                .retarget_clips
                .iter()
                .map(|entry| RetargetClipSource {
                    clip: entry.clip.clone(),
                    source_model_id: entry.source_model_id.clone(),
                })
                .collect(),
        }
    }

    /// Whether retargeting may drive a playback of `clip_name`: always for
    /// model-wide bindings, otherwise only for a registered clip name.
    pub fn retarget_applies_to(&self, clip_name: &str) -> bool {
        self.retarget_model_wide.is_some()
            || self
                .retarget_clips
                .iter()
                .any(|entry| entry.clip == clip_name)
    }
}

/// Finished async CPU load of a retarget source asset.
pub struct RetargetSourceLoadResult {
    pub key: String,
    pub asset: Option<Arc<ModelAsset>>,
}

/// Unique non-empty retarget source keys referenced by `state`, in stable
/// order (model-wide first, then per-clip sends).
pub(super) fn retarget_sources_to_warmup(state: &EntityRetarget) -> Vec<String> {
    let mut keys: Vec<String> = state.model_wide.iter().cloned().collect();
    keys.extend(
        state
            .clips
            .iter()
            .map(|entry| entry.source_model_id.clone()),
    );
    keys.retain(|key| !key.trim().is_empty());
    keys.sort();
    keys.dedup();
    keys
}

/// Spawns the CPU-only worker that loads a retarget source `.raiasset` and
/// reports it through the engine channel (never blocks the engine thread).
pub(super) fn spawn_retarget_source_load(
    tx: std::sync::mpsc::Sender<RetargetSourceLoadResult>,
    key: String,
    path: std::path::PathBuf,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("retarget-source-load".into())
        .spawn(move || {
            let asset = load_retarget_source_asset(&path);
            let _ = tx.send(RetargetSourceLoadResult { key, asset });
        })
}

/// Loads just the skinned `ModelAsset` from an imported `.raiasset` (CPU
/// only, used by the async retarget-source warm-up worker).
pub(super) fn load_retarget_source_asset(path: &Path) -> Option<Arc<ModelAsset>> {
    crate::engine3d::assets::load::load_raiasset_cpu(path)
        .ok()
        .and_then(|loaded| loaded.anim_asset)
}

/// Clears retarget configuration from a live binding; returns whether it had
/// any retarget configured (used to decide whether clip metadata changed).
pub(super) fn reset_binding_retarget(binding: &mut ModelAnimationBinding) -> bool {
    let had = binding.has_retarget();
    binding.retarget_model_wide = None;
    binding.retarget_clips.clear();
    had
}

/// Validates a requested retarget clip name before mutating any entity state:
/// `None`/empty is model-wide; otherwise the clip must exist in the source
/// asset (`clip_not_found` error code).
pub(super) fn validate_retarget_clip(
    source_asset: &ModelAsset,
    clip: Option<&str>,
) -> Result<(), String> {
    let Some(clip) = clip.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(());
    };
    if source_asset.clips.iter().any(|c| c.name == clip) {
        Ok(())
    } else {
        Err("clip_not_found".to_string())
    }
}

/// Merged clip name list for cycling: target's own clips in order plus every
/// retarget-allowed source-only clip (homonyms keep their target position).
pub(super) fn merged_model_clip_names(
    asset: &ModelAsset,
    binding: &ModelAnimationBinding,
) -> Vec<String> {
    let mut names: Vec<String> = asset.clips.iter().map(|c| c.name.clone()).collect();
    for (source_asset, retarget_clip) in binding.retarget_pairs() {
        if !can_retarget(source_asset, asset) {
            continue;
        }
        for clip in &source_asset.clips {
            if let Some(sent) = retarget_clip
                && sent != clip.name
            {
                continue;
            }
            if !names.iter().any(|name| name == &clip.name) {
                names.push(clip.name.clone());
            }
        }
    }
    names
}
