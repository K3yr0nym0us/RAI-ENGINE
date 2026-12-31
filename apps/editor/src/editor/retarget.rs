//! Helpers for persisted retarget metadata in the editor.
//!
//! `entity_meta` is the editor source of truth for retarget sends and is
//! merged into the saved manifest. The engine snapshot carries the same
//! key, so the editor must write it explicitly (including the empty list
//! marker) when a send is removed; otherwise the manifest merger would
//! resurrect stale snapshot values.

use serde_json::{Value, json};

use crate::editor::assets::{AssetEntry, asset_reference_matches};

pub(crate) const RETARGET_CLIPS_KEY: &str = "retarget_clips";

/// Retarget send recorded in `entity_meta`: stable clip id, display name and
/// source model reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RetargetClipEntry {
    pub clip_id: String,
    /// Display-only clip name.
    pub name: String,
    pub source_model_id: String,
}

/// Pending `remove_retarget_source` request waiting for `animation_retarget_result`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingRetargetRemoval {
    pub target_id: u64,
    pub clip_id: Option<String>,
}

impl PendingRetargetRemoval {
    pub(crate) fn matches_event(&self, target_id: Option<u64>, clip_id: &str) -> bool {
        if target_id != Some(self.target_id) {
            return false;
        }
        let expected_clip = self.clip_id.as_deref().unwrap_or("").trim();
        clip_id.trim() == expected_clip
    }
}

/// Builds the IPC command that removes one transferred clip (`Some(clip_id)`)
/// or every retarget send of the target entity (`None`).
pub(crate) fn remove_command(
    target_id: u64,
    source_model_id: &str,
    clip_id: Option<&str>,
) -> Value {
    json!({
        "cmd": "remove_retarget_source",
        "target_id": target_id,
        "source_model_id": source_model_id,
        "clip_id": clip_id,
    })
}

/// Accumulated per-clip sends.
pub(crate) fn entries(meta: &Value) -> Vec<RetargetClipEntry> {
    let mut out: Vec<RetargetClipEntry> = Vec::new();
    if let Some(list) = meta.get(RETARGET_CLIPS_KEY).and_then(Value::as_array) {
        for item in list {
            let Some(clip_id) = item
                .get("clip_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|clip| !clip.is_empty())
            else {
                continue;
            };
            let Some(source) = item
                .get("source_model_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|source| !source.is_empty())
            else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(clip_id)
                .to_string();
            if let Some(existing) = out.iter_mut().find(|entry| entry.clip_id == clip_id) {
                existing.source_model_id = source.to_string();
                existing.name = name;
            } else {
                out.push(RetargetClipEntry {
                    clip_id: clip_id.to_string(),
                    name,
                    source_model_id: source.to_string(),
                });
            }
        }
    }
    out
}

/// Source model reference of a transferred clip, if the entity received it.
pub(crate) fn source_for_clip(meta: &Value, clip_id: &str) -> Option<String> {
    let clip_id = clip_id.trim();
    if clip_id.is_empty() {
        return None;
    }
    entries(meta)
        .into_iter()
        .find(|entry| entry.clip_id == clip_id)
        .map(|entry| entry.source_model_id)
}

fn entries_value(entries: &[RetargetClipEntry]) -> Value {
    entries
        .iter()
        .map(|entry| {
            json!({
                "clip_id": entry.clip_id,
                "name": entry.name,
                "source_model_id": entry.source_model_id,
            })
        })
        .collect()
}

/// Records a successful `set_retarget_source` in `entity_meta`:
/// `retarget_clips` accumulates every sent clip (re-sending a clip replaces
/// its source instead of duplicating it).
pub(crate) fn record_send(meta: &mut Value, source_model_id: &str, clip_id: &str, clip_name: &str) {
    let source_model_id = source_model_id.trim();
    let clip_id = clip_id.trim();
    if source_model_id.is_empty() || clip_id.is_empty() {
        return;
    }
    let name = clip_name.trim();
    let name = if name.is_empty() { clip_id } else { name };
    let mut current = entries(meta);
    let Some(obj) = meta.as_object_mut() else {
        return;
    };
    if let Some(existing) = current.iter_mut().find(|entry| entry.clip_id == clip_id) {
        existing.source_model_id = source_model_id.to_string();
        existing.name = name.to_string();
    } else {
        current.push(RetargetClipEntry {
            clip_id: clip_id.to_string(),
            name: name.to_string(),
            source_model_id: source_model_id.to_string(),
        });
    }
    obj.insert(RETARGET_CLIPS_KEY.to_string(), entries_value(&current));
}

/// Removes a retarget send from `entity_meta`; `clip_id = None` clears every
/// transfer. The empty list is written explicitly so the saved manifest
/// overrides the engine snapshot instead of resurrecting the removed entry.
///
/// Returns `true` when the metadata changed.
pub(crate) fn remove_send(meta: &mut Value, clip_id: Option<&str>) -> bool {
    let mut current = entries(meta);
    let Some(obj) = meta.as_object_mut() else {
        return false;
    };
    match clip_id.map(str::trim).filter(|clip| !clip.is_empty()) {
        Some(clip) => {
            if !current.iter().any(|entry| entry.clip_id == clip) {
                return false;
            }
            current.retain(|entry| entry.clip_id != clip);
        }
        None => current.clear(),
    }
    obj.insert(RETARGET_CLIPS_KEY.to_string(), entries_value(&current));
    true
}

/// Rebuilds the retarget list of `entity_meta` from an engine event (e.g.
/// `entity_restored` after undo), writing it even when empty so the manifest
/// keeps overriding stale engine snapshot values. Returns `true` when the
/// entity has any retarget.
pub(crate) fn restore_saved_state(meta: &mut Value, clips: &[RetargetClipEntry]) -> bool {
    let Some(obj) = meta.as_object_mut() else {
        return false;
    };
    obj.insert(RETARGET_CLIPS_KEY.to_string(), entries_value(clips));
    !clips.is_empty()
}

/// Parses `retarget_clips` from an engine event payload.
pub(crate) fn entries_from_event(event: &Value) -> Vec<RetargetClipEntry> {
    event
        .get("retarget_clips")
        .cloned()
        .map(|list| entries(&json!({ RETARGET_CLIPS_KEY: list })))
        .unwrap_or_default()
}

/// Copies the retarget list of an entity meta (or blueprint) verbatim when
/// present. Used when converting entities to blueprints or creating instances.
pub(crate) fn copy_retarget_keys(source: &Value, target: &mut Value) {
    if let Some(value) = source.get(RETARGET_CLIPS_KEY)
        && let Some(target) = target.as_object_mut()
    {
        target.insert(RETARGET_CLIPS_KEY.to_string(), value.clone());
    }
}

/// Library entry matching a source reference (`model_id`, source path or
/// `.raiasset`), using the same normalized matching as the asset views.
pub(crate) fn find_source_model<'a>(
    models: &'a [AssetEntry],
    source: &str,
) -> Option<&'a AssetEntry> {
    let source = source.trim();
    if source.is_empty() {
        return None;
    }
    models
        .iter()
        .find(|model| asset_reference_matches(source, model))
}

/// Human-readable model name for a retarget source reference.
pub(crate) fn source_display_name(models: &[AssetEntry], source: &str) -> Option<String> {
    find_source_model(models, source).map(|model| model.name.clone())
}

/// `true` when the retarget source reference cannot be resolved in the live
/// model library (or its asset failed to load).
pub(crate) fn source_is_missing(models: &[AssetEntry], source: &str) -> bool {
    match find_source_model(models, source) {
        Some(entry) => entry.state.as_deref() == Some("failed"),
        None => true,
    }
}

/// `true` when two references point to the same library model (or are the same
/// non-empty string). Used to match late retarget results against a draft.
pub(crate) fn same_model_reference(models: &[AssetEntry], a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    match (find_source_model(models, a), find_source_model(models, b)) {
        (Some(left), Some(right)) => std::ptr::eq(left, right),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, name: &str, state: Option<&str>) -> AssetEntry {
        AssetEntry {
            id: None,
            name: name.to_string(),
            path: format!("C:/models/{name}.glb"),
            model_id: Some(id.to_string()),
            asset: None,
            category: Some("character".to_string()),
            state: state.map(str::to_string),
            scene_id: None,
        }
    }

    #[test]
    fn record_send_accumulates_and_replaces_same_clip() {
        let mut meta = json!({});
        record_send(&mut meta, "model_hero", "anim_wave", "wave");
        record_send(&mut meta, "model_hero", "anim_jump", "jump");
        let clips = entries(&meta);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].clip_id, "anim_wave");
        assert_eq!(clips[0].name, "wave");
        assert_eq!(clips[1].clip_id, "anim_jump");

        record_send(&mut meta, "model_other", "anim_wave", "wave renamed");
        let clips = entries(&meta);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].source_model_id, "model_other");
        assert_eq!(clips[0].name, "wave renamed");
        assert_eq!(clips[1].clip_id, "anim_jump");
    }

    #[test]
    fn remove_one_clip_keeps_remaining_sends() {
        let mut meta = json!({});
        record_send(&mut meta, "model_hero", "anim_wave", "wave");
        record_send(&mut meta, "model_hero", "anim_jump", "jump");
        assert!(remove_send(&mut meta, Some("anim_jump")));
        assert_eq!(entries(&meta).len(), 1);
        assert_eq!(source_for_clip(&meta, "anim_jump"), None);

        // Removing a clip that was never sent is a no-op.
        assert!(!remove_send(&mut meta, Some("anim_missing")));
    }

    #[test]
    fn removing_the_last_clip_or_all_writes_the_empty_list() {
        for clip in [Some("anim_wave"), None] {
            let mut meta = json!({});
            record_send(&mut meta, "model_hero", "anim_wave", "wave");
            assert!(remove_send(&mut meta, clip));
            assert_eq!(meta["retarget_clips"], json!([]));
            assert!(entries(&meta).is_empty());
        }
    }

    #[test]
    fn source_lookup_and_same_model_reference() {
        let models = vec![
            model("model_hero", "Hero", Some("ready")),
            model("model_broken", "Broken", Some("failed")),
        ];
        assert_eq!(
            source_display_name(&models, "C:/models/Hero.glb").as_deref(),
            Some("Hero")
        );
        assert!(!source_is_missing(&models, "model_hero"));
        assert!(source_is_missing(&models, "model_missing"));
        assert!(source_is_missing(&models, "model_broken"));
        assert!(same_model_reference(
            &models,
            "model_hero",
            "C:/models/Hero.glb"
        ));
        assert!(!same_model_reference(
            &models,
            "model_hero",
            "model_missing"
        ));
        assert!(!same_model_reference(&models, "", ""));
    }

    #[test]
    fn pending_removal_matches_event_shape() {
        let removal = PendingRetargetRemoval {
            target_id: 7,
            clip_id: Some("anim_wave".to_string()),
        };
        assert!(removal.matches_event(Some(7), "anim_wave"));
        assert!(!removal.matches_event(Some(8), "anim_wave"));
        assert!(!removal.matches_event(Some(7), "anim_jump"));
        let all = PendingRetargetRemoval {
            target_id: 7,
            clip_id: None,
        };
        assert!(all.matches_event(Some(7), ""));
        assert!(!all.matches_event(Some(7), "anim_wave"));
    }

    #[test]
    fn remove_command_matches_ipc_contract() {
        let one = remove_command(7, "model_hero", Some("anim_wave"));
        assert_eq!(one["cmd"], json!("remove_retarget_source"));
        assert_eq!(one["target_id"], json!(7));
        assert_eq!(one["source_model_id"], json!("model_hero"));
        assert_eq!(one["clip_id"], json!("anim_wave"));
        let all = remove_command(7, "", None);
        assert_eq!(all["cmd"], json!("remove_retarget_source"));
        assert_eq!(all["clip_id"], Value::Null);
    }

    #[test]
    fn remove_command_roundtrips_through_engine_parser_and_event() {
        use rai_engine_3d::engine3d::ipc::{
            AnimationCommand, EngineCommand, EngineCommand3dOnly, EngineEvent,
        };

        // Editor payload (single clip and remove-all) must parse in the engine.
        let one = remove_command(7, "model_hero", Some("anim_wave"));
        match serde_json::from_value::<EngineCommand>(one).expect("single remove IPC") {
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::RemoveRetargetSource {
                    target_id,
                    source_model_id,
                    clip_id,
                },
            )) => {
                assert_eq!(target_id, 7);
                assert_eq!(source_model_id.as_deref(), Some("model_hero"));
                assert_eq!(clip_id.as_deref(), Some("anim_wave"));
            }
            other => panic!("expected RemoveRetargetSource, got {other:?}"),
        }
        let all = remove_command(9, "", None);
        match serde_json::from_value::<EngineCommand>(all).expect("remove-all IPC") {
            EngineCommand::Only3d(EngineCommand3dOnly::Animation(
                AnimationCommand::RemoveRetargetSource {
                    target_id,
                    source_model_id,
                    clip_id,
                },
            )) => {
                assert_eq!(target_id, 9);
                assert_eq!(source_model_id.as_deref(), Some(""));
                assert_eq!(clip_id, None);
            }
            other => panic!("expected RemoveRetargetSource, got {other:?}"),
        }
        let event = serde_json::to_value(EngineEvent::AnimationRetargetResult {
            target_id: 7,
            source_model_id: "model_hero".to_string(),
            clip_id: "anim_wave".to_string(),
            success: true,
            reason: None,
        })
        .expect("event");
        assert_eq!(event["event"], json!("animation_retarget_result"));
        assert_eq!(event["clip_id"], json!("anim_wave"));
        let failure = serde_json::to_value(EngineEvent::AnimationRetargetResult {
            target_id: 7,
            source_model_id: "model_hero".to_string(),
            clip_id: "anim_wave".to_string(),
            success: false,
            reason: Some("clip_not_found".to_string()),
        })
        .expect("event");
        assert_eq!(failure["reason"], json!("clip_not_found"));
    }
}
