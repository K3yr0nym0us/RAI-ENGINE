//! Helpers for persisted retarget metadata in the editor.
//!
//! `entity_meta` is the editor source of truth for retarget sends and is
//! merged into the saved manifest. The engine snapshot carries the same
//! keys, so the editor must write them explicitly (including `null` / empty
//! list markers) when a send is removed; otherwise the manifest merger would
//! resurrect stale snapshot values.

use serde_json::{Value, json};

use crate::editor::assets::{AssetEntry, asset_reference_matches};

pub(crate) const RETARGET_SOURCE_KEY: &str = "retarget_source_model_id";
pub(crate) const RETARGET_CLIP_KEY: &str = "retarget_clip";
pub(crate) const RETARGET_CLIPS_KEY: &str = "retarget_clips";
pub(crate) const RETARGET_MODEL_WIDE_KEY: &str = "retarget_model_wide_source_model_id";

/// Retarget send recorded in `entity_meta`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RetargetClipEntry {
    pub clip: String,
    pub source_model_id: String,
}

/// Pending `remove_retarget_source` request waiting for `animation_retarget_result`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingRetargetRemoval {
    pub target_id: u64,
    pub clip_name: Option<String>,
}

impl PendingRetargetRemoval {
    pub(crate) fn matches_event(&self, target_id: Option<u64>, clip_name: &str) -> bool {
        if target_id != Some(self.target_id) {
            return false;
        }
        let expected_clip = self.clip_name.as_deref().unwrap_or("").trim();
        clip_name.trim() == expected_clip
    }
}

/// Builds the IPC command that removes one transferred clip (`Some(clip)`) or
/// every retarget send of the target entity (`None`).
pub(crate) fn remove_command(
    target_id: u64,
    source_model_id: &str,
    clip_name: Option<&str>,
) -> Value {
    json!({
        "cmd": "remove_retarget_source",
        "target_id": target_id,
        "source_model_id": source_model_id,
        "clip_name": clip_name,
    })
}

fn trimmed_str(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Accumulated per-clip sends, seeded from the singular pair for manifests
/// that only carry `retarget_source_model_id` + `retarget_clip`.
pub(crate) fn entries(meta: &Value) -> Vec<RetargetClipEntry> {
    let mut out: Vec<RetargetClipEntry> = Vec::new();
    if let Some(list) = meta.get(RETARGET_CLIPS_KEY).and_then(Value::as_array) {
        for item in list {
            let Some(clip) = item
                .get("clip")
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
            if let Some(existing) = out.iter_mut().find(|entry| entry.clip == clip) {
                existing.source_model_id = source.to_string();
            } else {
                out.push(RetargetClipEntry {
                    clip: clip.to_string(),
                    source_model_id: source.to_string(),
                });
            }
        }
    }
    if out.is_empty()
        && let (Some(clip), Some(source)) = (
            trimmed_str(meta, RETARGET_CLIP_KEY),
            trimmed_str(meta, RETARGET_SOURCE_KEY),
        )
    {
        out.push(RetargetClipEntry {
            clip,
            source_model_id: source,
        });
    }
    out
}

/// Source model reference of a transferred clip, if the entity received it.
pub(crate) fn source_for_clip(meta: &Value, clip_name: &str) -> Option<String> {
    let clip_name = clip_name.trim();
    if clip_name.is_empty() {
        return None;
    }
    entries(meta)
        .into_iter()
        .find(|entry| entry.clip == clip_name)
        .map(|entry| entry.source_model_id)
}

/// Records a successful `set_retarget_source` in `entity_meta`. The singular
/// pair keeps the latest send for compatibility with the persisted schema and
/// `retarget_clips` accumulates every sent clip (re-sending a clip replaces
/// its source instead of duplicating it).
pub(crate) fn record_send(meta: &mut Value, source_model_id: &str, clip_name: &str) {
    let source_model_id = source_model_id.trim();
    if source_model_id.is_empty() {
        return;
    }
    let clip_name = clip_name.trim();
    let mut current = entries(meta);
    let Some(obj) = meta.as_object_mut() else {
        return;
    };
    if clip_name.is_empty() {
        // Legacy model-wide result: no per-clip restriction.
        obj.insert(RETARGET_SOURCE_KEY.to_string(), json!(source_model_id));
        obj.insert(RETARGET_CLIP_KEY.to_string(), Value::Null);
        obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(Vec::new()));
        obj.insert(RETARGET_MODEL_WIDE_KEY.to_string(), json!(source_model_id));
        return;
    }
    if let Some(existing) = current.iter_mut().find(|entry| entry.clip == clip_name) {
        existing.source_model_id = source_model_id.to_string();
    } else {
        current.push(RetargetClipEntry {
            clip: clip_name.to_string(),
            source_model_id: source_model_id.to_string(),
        });
    }
    let entries_value: Vec<Value> = current
        .iter()
        .map(|entry| {
            json!({
                "clip": entry.clip,
                "source_model_id": entry.source_model_id,
            })
        })
        .collect();
    obj.insert(RETARGET_SOURCE_KEY.to_string(), json!(source_model_id));
    obj.insert(RETARGET_CLIP_KEY.to_string(), json!(clip_name));
    obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(entries_value));
}

/// Removes a retarget send from `entity_meta`. `clip_name = None` clears every
/// clipped transfer and the legacy model-wide source. Missing keys are written
/// explicitly (`null` / empty list) so the saved manifest overrides the engine
/// snapshot instead of resurrecting the removed entry.
///
/// Returns `true` when the metadata changed.
pub(crate) fn remove_send(meta: &mut Value, clip_name: Option<&str>) -> bool {
    let current = entries(meta);
    let model_wide = trimmed_str(meta, RETARGET_MODEL_WIDE_KEY);
    let Some(obj) = meta.as_object_mut() else {
        return false;
    };
    let clip_filter = clip_name.map(str::trim).filter(|clip| !clip.is_empty());
    let Some(clip_filter) = clip_filter else {
        obj.insert(RETARGET_SOURCE_KEY.to_string(), Value::Null);
        obj.insert(RETARGET_CLIP_KEY.to_string(), Value::Null);
        obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(Vec::new()));
        obj.insert(RETARGET_MODEL_WIDE_KEY.to_string(), Value::Null);
        return true;
    };
    if !current.iter().any(|entry| entry.clip == clip_filter) {
        return false;
    }
    let remaining: Vec<RetargetClipEntry> = current
        .into_iter()
        .filter(|entry| entry.clip != clip_filter)
        .collect();
    if let Some(last) = remaining.last() {
        let entries_value: Vec<Value> = remaining
            .iter()
            .map(|entry| {
                json!({
                    "clip": entry.clip,
                    "source_model_id": entry.source_model_id,
                })
            })
            .collect();
        obj.insert(RETARGET_SOURCE_KEY.to_string(), json!(last.source_model_id));
        obj.insert(RETARGET_CLIP_KEY.to_string(), json!(last.clip));
        obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(entries_value));
        if let Some(wide) = model_wide {
            obj.insert(RETARGET_MODEL_WIDE_KEY.to_string(), json!(wide));
        }
        return true;
    }
    // No per-clip sends left: fall back to a legacy model-wide source if present.
    match model_wide {
        Some(wide) => {
            obj.insert(RETARGET_SOURCE_KEY.to_string(), json!(wide));
            obj.insert(RETARGET_CLIP_KEY.to_string(), Value::Null);
            obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(Vec::new()));
            obj.insert(RETARGET_MODEL_WIDE_KEY.to_string(), json!(wide));
        }
        None => {
            obj.insert(RETARGET_SOURCE_KEY.to_string(), Value::Null);
            obj.insert(RETARGET_CLIP_KEY.to_string(), Value::Null);
            obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(Vec::new()));
            obj.insert(RETARGET_MODEL_WIDE_KEY.to_string(), Value::Null);
        }
    }
    true
}

/// Rebuilds the retarget keys of `entity_meta` from an engine snapshot/event
/// (e.g. `entity_retarget_restored` after undo). Writes every key explicitly:
/// `null` / empty list when absent so the manifest keeps overriding stale
/// engine snapshot values. Returns `true` when the entity has any retarget.
pub(crate) fn restore_saved_state(
    meta: &mut Value,
    source_model_id: Option<&str>,
    clip_name: Option<&str>,
    clips: &[RetargetClipEntry],
    model_wide_source_model_id: Option<&str>,
) -> bool {
    let Some(obj) = meta.as_object_mut() else {
        return false;
    };
    let trimmed = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let mut current: Vec<RetargetClipEntry> = Vec::new();
    for entry in clips {
        let clip = entry.clip.trim();
        let source = entry.source_model_id.trim();
        if clip.is_empty() || source.is_empty() {
            continue;
        }
        if let Some(existing) = current.iter_mut().find(|item| item.clip == clip) {
            existing.source_model_id = source.to_string();
        } else {
            current.push(RetargetClipEntry {
                clip: clip.to_string(),
                source_model_id: source.to_string(),
            });
        }
    }
    let source = trimmed(source_model_id);
    let clip = trimmed(clip_name);
    if current.is_empty()
        && let (Some(source), Some(clip)) = (source.as_deref(), clip.as_deref())
    {
        current.push(RetargetClipEntry {
            clip: clip.to_string(),
            source_model_id: source.to_string(),
        });
    }
    let wide = trimmed(model_wide_source_model_id);
    let has_retarget = !current.is_empty() || wide.is_some();
    let entries_value: Vec<Value> = current
        .iter()
        .map(|entry| {
            json!({
                "clip": entry.clip,
                "source_model_id": entry.source_model_id,
            })
        })
        .collect();
    let last = current.last();
    let singular_source = last
        .map(|entry| entry.source_model_id.clone())
        .or_else(|| wide.clone());
    let singular_clip = last.map(|entry| entry.clip.clone());
    obj.insert(
        RETARGET_SOURCE_KEY.to_string(),
        singular_source.map(Value::String).unwrap_or(Value::Null),
    );
    obj.insert(
        RETARGET_CLIP_KEY.to_string(),
        singular_clip.map(Value::String).unwrap_or(Value::Null),
    );
    obj.insert(RETARGET_CLIPS_KEY.to_string(), Value::Array(entries_value));
    obj.insert(
        RETARGET_MODEL_WIDE_KEY.to_string(),
        wide.map(Value::String).unwrap_or(Value::Null),
    );
    has_retarget
}

/// Parses `retarget_clips` from an engine event payload.
pub(crate) fn entries_from_event(event: &Value) -> Vec<RetargetClipEntry> {
    event
        .get("retarget_clips")
        .cloned()
        .map(|list| entries(&json!({ RETARGET_CLIPS_KEY: list })))
        .unwrap_or_default()
}

/// Copies the retarget keys of an entity meta (or blueprint) verbatim when
/// present. Used when converting entities to blueprints or creating instances.
pub(crate) fn copy_retarget_keys(source: &Value, target: &mut Value) {
    let Some(source_obj) = source.as_object() else {
        return;
    };
    let Some(target_obj) = target.as_object_mut() else {
        return;
    };
    for key in [
        RETARGET_SOURCE_KEY,
        RETARGET_CLIP_KEY,
        RETARGET_CLIPS_KEY,
        RETARGET_MODEL_WIDE_KEY,
    ] {
        if let Some(value) = source_obj.get(key) {
            target_obj.insert(key.to_string(), value.clone());
        }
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
        record_send(&mut meta, "model_hero", "wave");
        record_send(&mut meta, "model_hero", "jump");
        assert_eq!(meta["retarget_source_model_id"], json!("model_hero"));
        assert_eq!(meta["retarget_clip"], json!("jump"));
        let clips = entries(&meta);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].clip, "wave");
        assert_eq!(clips[1].clip, "jump");

        record_send(&mut meta, "model_other", "wave");
        let clips = entries(&meta);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].source_model_id, "model_other");
        assert_eq!(clips[1].clip, "jump");
    }

    #[test]
    fn record_send_seeds_previous_singular_save() {
        let mut meta = json!({
            "retarget_source_model_id": "model_old",
            "retarget_clip": "run",
        });
        record_send(&mut meta, "model_hero", "wave");
        let clips = entries(&meta);
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].clip, "run");
        assert_eq!(clips[1].clip, "wave");
        assert_eq!(source_for_clip(&meta, "run").as_deref(), Some("model_old"));
    }

    #[test]
    fn remove_one_clip_keeps_remaining_sends() {
        let mut meta = json!({});
        record_send(&mut meta, "model_hero", "wave");
        record_send(&mut meta, "model_hero", "jump");
        assert!(remove_send(&mut meta, Some("jump")));
        assert_eq!(meta["retarget_source_model_id"], json!("model_hero"));
        assert_eq!(meta["retarget_clip"], json!("wave"));
        assert_eq!(entries(&meta).len(), 1);
        assert_eq!(source_for_clip(&meta, "jump"), None);

        // Removing a clip that was never sent is a no-op.
        assert!(!remove_send(&mut meta, Some("missing")));
    }

    #[test]
    fn remove_last_clip_clears_singular_and_markers() {
        let mut meta = json!({});
        record_send(&mut meta, "model_hero", "wave");
        assert!(remove_send(&mut meta, Some("wave")));
        assert!(meta["retarget_source_model_id"].is_null());
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(meta["retarget_clips"], json!([]));
        assert!(meta["retarget_model_wide_source_model_id"].is_null());
        assert!(entries(&meta).is_empty());
    }

    #[test]
    fn remove_last_clip_keeps_model_wide_source() {
        let mut meta = json!({
            "retarget_clips": [{ "clip": "wave", "source_model_id": "model_hero" }],
            "retarget_source_model_id": "model_hero",
            "retarget_clip": "wave",
            "retarget_model_wide_source_model_id": "model_legacy",
        });
        assert!(remove_send(&mut meta, Some("wave")));
        assert_eq!(meta["retarget_source_model_id"], json!("model_legacy"));
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(
            meta["retarget_model_wide_source_model_id"],
            json!("model_legacy")
        );
        assert_eq!(meta["retarget_clips"], json!([]));
    }

    #[test]
    fn remove_all_clears_every_retarget_key_explicitly() {
        let mut meta = json!({});
        record_send(&mut meta, "model_hero", "wave");
        meta["retarget_model_wide_source_model_id"] = json!("model_legacy");
        assert!(remove_send(&mut meta, None));
        assert!(meta["retarget_source_model_id"].is_null());
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(meta["retarget_clips"], json!([]));
        assert!(meta["retarget_model_wide_source_model_id"].is_null());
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
            clip_name: Some("wave".to_string()),
        };
        assert!(removal.matches_event(Some(7), "wave"));
        assert!(!removal.matches_event(Some(8), "wave"));
        assert!(!removal.matches_event(Some(7), "jump"));
        let all = PendingRetargetRemoval {
            target_id: 7,
            clip_name: None,
        };
        assert!(all.matches_event(Some(7), ""));
        assert!(!all.matches_event(Some(7), "wave"));
    }

    #[test]
    fn remove_command_matches_ipc_contract() {
        let one = remove_command(7, "model_hero", Some("wave"));
        assert_eq!(one["cmd"], json!("remove_retarget_source"));
        assert_eq!(one["target_id"], json!(7));
        assert_eq!(one["source_model_id"], json!("model_hero"));
        assert_eq!(one["clip_name"], json!("wave"));
        let all = remove_command(7, "", None);
        assert_eq!(all["cmd"], json!("remove_retarget_source"));
        assert_eq!(all["clip_name"], Value::Null);
    }

    #[test]
    fn remove_command_roundtrips_through_engine_parser_and_event() {
        use rai_engine_3d::engine3d::ipc::{EngineCommand, EngineCommand3dOnly, EngineEvent};

        // Editor payload (single clip and remove-all) must parse in the engine.
        let one = remove_command(7, "model_hero", Some("wave"));
        match serde_json::from_value::<EngineCommand>(one).expect("single remove IPC") {
            EngineCommand::Only3d(EngineCommand3dOnly::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_name,
            }) => {
                assert_eq!(target_id, 7);
                assert_eq!(source_model_id.as_deref(), Some("model_hero"));
                assert_eq!(clip_name.as_deref(), Some("wave"));
            }
            other => panic!("expected RemoveRetargetSource, got {other:?}"),
        }
        let all = remove_command(9, "", None);
        let parsed_all = match serde_json::from_value::<EngineCommand>(all).expect("remove-all IPC")
        {
            EngineCommand::Only3d(EngineCommand3dOnly::RemoveRetargetSource {
                target_id,
                source_model_id,
                clip_name,
            }) => {
                assert_eq!(target_id, 9);
                assert_eq!(source_model_id.as_deref(), Some(""));
                assert_eq!(clip_name, None);
                (target_id, clip_name)
            }
            other => panic!("expected RemoveRetargetSource, got {other:?}"),
        };
        // Engine result for removing all: clip_name arrives as empty string.
        let event = EngineEvent::AnimationRetargetResult {
            target_id: parsed_all.0,
            source_model_id: "model_hero".to_string(),
            clip_name: parsed_all.1.unwrap_or_default(),
            success: true,
            reason: None,
        };
        let event_json = serde_json::to_value(&event).expect("event serializes");
        assert_eq!(event_json["event"], json!("animation_retarget_result"));
        assert_eq!(event_json["clip_name"], json!(""));
        assert_eq!(event_json["success"], json!(true));
        assert!(event_json.get("reason").is_none());
        // Matches the pending removal registered by the editor for clip_name None.
        let pending = PendingRetargetRemoval {
            target_id: 9,
            clip_name: None,
        };
        assert!(
            pending.matches_event(
                event_json.get("target_id").and_then(Value::as_u64),
                event_json
                    .get("clip_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
        );
    }

    #[test]
    fn set_retarget_source_payload_parses_with_clip_and_failure_reason() {
        use rai_engine_3d::engine3d::ipc::{EngineCommand, EngineCommand3dOnly, EngineEvent};

        let command = json!({
            "cmd": "set_retarget_source",
            "target_id": 12,
            "source_model_id": "model_hero",
            "clip_name": "Wave",
            "clip_root_motion": false,
        });
        match serde_json::from_value::<EngineCommand>(command).expect("send IPC") {
            EngineCommand::Only3d(EngineCommand3dOnly::SetRetargetSource {
                target_id,
                source_model_id,
                clip_name,
                clip_root_motion,
            }) => {
                assert_eq!(target_id, 12);
                assert_eq!(source_model_id, "model_hero");
                assert_eq!(clip_name.as_deref(), Some("Wave"));
                assert_eq!(clip_root_motion, Some(false));
            }
            other => panic!("expected SetRetargetSource, got {other:?}"),
        }
        let failure = serde_json::to_value(EngineEvent::AnimationRetargetResult {
            target_id: 12,
            source_model_id: "model_hero".to_string(),
            clip_name: "Wave".to_string(),
            success: false,
            reason: Some("clip_not_found".to_string()),
        })
        .expect("failure event serializes");
        assert_eq!(failure["event"], json!("animation_retarget_result"));
        assert_eq!(failure["success"], json!(false));
        assert_eq!(failure["reason"], json!("clip_not_found"));
    }

    #[test]
    fn restore_saved_state_rebuilds_entries_and_clears_stale_keys() {
        let mut meta = json!({ "name": "Target" });
        record_send(&mut meta, "model_hero", "wave");
        let clips = vec![RetargetClipEntry {
            clip: "jump".to_string(),
            source_model_id: "model_other".to_string(),
        }];
        assert!(restore_saved_state(
            &mut meta,
            Some("model_other"),
            Some("jump"),
            &clips,
            Some("model_wide"),
        ));
        assert_eq!(meta["retarget_source_model_id"], json!("model_other"));
        assert_eq!(meta["retarget_clip"], json!("jump"));
        assert_eq!(entries(&meta), clips);
        assert_eq!(
            meta["retarget_model_wide_source_model_id"],
            json!("model_wide")
        );

        // No retarget state after restore: explicit null/empty markers win
        // over any stale snapshot value on save.
        assert!(!restore_saved_state(&mut meta, None, None, &[], None));
        assert!(meta["retarget_source_model_id"].is_null());
        assert!(meta["retarget_clip"].is_null());
        assert_eq!(meta["retarget_clips"], json!([]));
        assert!(meta["retarget_model_wide_source_model_id"].is_null());
    }
}
