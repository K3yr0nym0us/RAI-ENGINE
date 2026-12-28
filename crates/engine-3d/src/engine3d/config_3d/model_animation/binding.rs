use super::*;
use std::collections::{HashMap, HashSet};

/// One clip retargeted from `source_model_id` onto this entity's rig.
#[derive(Clone)]
pub struct RetargetClipBinding {
    pub clip_id: String,
    pub source_model_id: String,
    /// Resolved rig; `None` until `model_assets` has the source asset.
    pub source_asset: Option<Arc<ModelAsset>>,
}

/// Session/persisted retarget configuration of an entity: accumulated
/// per-clip transfers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityRetarget {
    pub clips: Vec<RetargetClipSource>,
}

impl EntityRetarget {
    /// Builds the entity's retarget state from the saved list.
    pub fn from_saved(retarget_clips: &[RetargetClipSource]) -> Self {
        let mut state = Self::default();
        for entry in retarget_clips {
            let source = entry.source_model_id.trim();
            let clip = entry.clip_id.trim();
            if !source.is_empty() && !clip.is_empty() {
                state.upsert_clip(source, clip);
            }
        }
        state
    }

    /// Adds a clip transfer; sending the same clip name again replaces its
    /// source instead of duplicating it, while preserving all other clips.
    pub fn upsert_clip(&mut self, source_model_id: &str, clip: &str) {
        if let Some(existing) = self.clips.iter_mut().find(|entry| entry.clip_id == clip) {
            existing.source_model_id = source_model_id.to_string();
        } else {
            self.clips.push(RetargetClipSource {
                clip_id: clip.to_string(),
                source_model_id: source_model_id.to_string(),
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// Removes one clip transfer (`Some(clip)`) or every transfer (`None`/
    /// empty). Returns the removed source key, if any.
    pub fn remove_transfer(&mut self, clip: Option<&str>) -> Option<String> {
        let clip = clip.map(str::trim).filter(|name| !name.is_empty());
        match clip {
            Some(clip) => {
                let index = self.clips.iter().position(|entry| entry.clip_id == clip)?;
                Some(self.clips.remove(index).source_model_id)
            }
            None => {
                let source = self
                    .clips
                    .first()
                    .map(|entry| entry.source_model_id.clone());
                self.clips.clear();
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
    /// Primera pieza; coincide con `MeshComponent.tex_idx`.
    pub tex_layer: crate::engine3d::texture::TextureLayer,
    /// Accumulated per-clip retarget transfers (`set_retarget_source`
    /// commands and restored saves). Each entry retargets only its named
    /// clip from its own source; later sends add entries (or replace the
    /// source of the same clip name), preserving previous sends.
    pub retarget_clips: Vec<RetargetClipBinding>,
}

impl ModelAnimationBinding {
    /// Whether any retarget is configured.
    pub fn has_retarget(&self) -> bool {
        !self.retarget_clips.is_empty()
    }

    /// Source selection that applies to `clip_id`: the per-clip entry's
    /// resolved asset with its clip restriction, else `(None, None)`.
    pub fn retarget_for_clip<'a>(
        &'a self,
        clip_id: &str,
    ) -> (Option<&'a ModelAsset>, Option<&'a str>) {
        if let Some(entry) = self
            .retarget_clips
            .iter()
            .find(|entry| entry.clip_id == clip_id)
            && let Some(asset) = entry.source_asset.as_deref()
        {
            return (Some(asset), Some(entry.clip_id.as_str()));
        }
        (None, None)
    }

    /// Effective clip for a playback selected as `target_clip` on
    /// `target_asset`, applying the transfer registered for its id.
    pub(super) fn effective_for_clip<'a>(
        &'a self,
        target_asset: &'a ModelAsset,
        target_clip: &'a AnimationClip,
    ) -> EffectiveClip<'a> {
        let (source_asset, retarget_clip) = self.retarget_for_clip(&clip_id(target_clip));
        effective_clip(source_asset, retarget_clip, target_asset, target_clip)
    }

    /// Every resolved `(source asset, clip restriction)` pair for merging
    /// clip lists.
    pub fn retarget_pairs(&self) -> Vec<(&ModelAsset, Option<&str>)> {
        self.retarget_clips
            .iter()
            .filter_map(|entry| {
                let asset = entry.source_asset.as_deref()?;
                Some((asset, Some(entry.clip_id.as_str())))
            })
            .collect()
    }

    pub fn retarget_source_model_ids(&self) -> impl Iterator<Item = &str> {
        self.retarget_clips
            .iter()
            .map(|entry| entry.source_model_id.as_str())
    }

    /// First resolved source rig.
    pub fn primary_source_asset(&self) -> Option<&ModelAsset> {
        self.retarget_clips
            .iter()
            .find_map(|entry| entry.source_asset.as_deref())
    }

    /// Pure persisted/session view of the binding's retarget configuration.
    pub fn retarget_state(&self) -> EntityRetarget {
        EntityRetarget {
            clips: self
                .retarget_clips
                .iter()
                .map(|entry| RetargetClipSource {
                    clip_id: entry.clip_id.clone(),
                    source_model_id: entry.source_model_id.clone(),
                })
                .collect(),
        }
    }

    /// Whether retargeting may drive a playback of `clip_id`: only for a
    /// registered clip name.
    pub fn retarget_applies_to(&self, clip_id: &str) -> bool {
        self.retarget_clips
            .iter()
            .any(|entry| entry.clip_id == clip_id)
    }
}

/// Finished async CPU load of a retarget source asset.
pub struct RetargetSourceLoadResult {
    pub key: String,
    pub asset: Option<Arc<ModelAsset>>,
}

/// Unique non-empty retarget source keys referenced by `state`, in stable
/// order.
pub(super) fn retarget_sources_to_warmup(state: &EntityRetarget) -> Vec<String> {
    let mut keys: Vec<String> = state
        .clips
        .iter()
        .map(|entry| entry.source_model_id.clone())
        .collect();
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
    binding.retarget_clips.clear();
    had
}

/// Validates a requested retarget clip id before mutating any entity state:
/// the clip must exist in the source asset (`clip_not_found` error code).
pub(super) fn validate_retarget_clip(source_asset: &ModelAsset, id: &str) -> Result<(), String> {
    if find_clip_by_id(source_asset, id).is_some() {
        Ok(())
    } else {
        Err("clip_not_found".to_string())
    }
}

/// Drops the root-motion flags and default clip (both keyed by clip id) that
/// do not belong to one of the target's own clips.
pub(super) fn prune_non_target_clip_settings(
    target_asset: &ModelAsset,
    root_motion: &mut HashMap<String, bool>,
    default_clip: &mut Option<String>,
) {
    let target_ids: HashSet<String> = target_asset.clips.iter().map(clip_id).collect();
    root_motion.retain(|id, _| target_ids.contains(id));
    default_clip.take_if(|id| !target_ids.contains(id.as_str()));
}

/// Merged clip name list for cycling: target's own clips in order plus every
/// retarget-allowed source-only clip (homonyms keep their target position).
pub(super) fn merged_model_clip_ids(
    asset: &ModelAsset,
    binding: &ModelAnimationBinding,
) -> Vec<String> {
    let mut ids: Vec<String> = asset.clips.iter().map(clip_id).collect();
    for (source_asset, retarget_clip) in binding.retarget_pairs() {
        if !can_retarget(source_asset, asset) {
            continue;
        }
        for clip in &source_asset.clips {
            let id = clip_id(clip);
            if let Some(sent) = retarget_clip
                && sent != id
            {
                continue;
            }
            if !ids.iter().any(|existing| existing == &id) {
                ids.push(id);
            }
        }
    }
    ids
}
