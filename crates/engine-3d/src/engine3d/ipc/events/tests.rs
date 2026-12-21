use serde_json::json;

use super::EngineEvent;
use crate::engine3d::ipc::types::RetargetClipSource;

#[test]
fn locale_changed_event_uses_active_and_formatting_locale_names() {
    let value = serde_json::to_value(EngineEvent::LocaleChanged {
        language: "ar".to_owned(),
        locale: "ar-EG".to_owned(),
        epoch: 9,
    })
    .expect("LocaleChanged debe serializar");

    assert_eq!(
        value,
        json!({
            "event": "locale_changed",
            "activeLanguage": "ar",
            "formattingLocale": "ar-EG",
            "epoch": 9,
        })
    );
}

#[test]
fn retarget_result_event_matches_editor_contract() {
    let remove_all = serde_json::to_value(EngineEvent::AnimationRetargetResult {
        target_id: 9,
        source_model_id: "model_hero".to_owned(),
        clip_name: String::new(),
        success: true,
        reason: None,
    })
    .expect("AnimationRetargetResult serializa");
    assert_eq!(
        remove_all,
        json!({
            "event": "animation_retarget_result",
            "target_id": 9,
            "source_model_id": "model_hero",
            "clip_name": "",
            "success": true,
        })
    );

    let failure = serde_json::to_value(EngineEvent::AnimationRetargetResult {
        target_id: 9,
        source_model_id: "model_hero".to_owned(),
        clip_name: "wave".to_owned(),
        success: false,
        reason: Some("clip_not_found".to_owned()),
    })
    .expect("failure serializa");
    assert_eq!(
        failure,
        json!({
            "event": "animation_retarget_result",
            "target_id": 9,
            "source_model_id": "model_hero",
            "clip_name": "wave",
            "success": false,
            "reason": "clip_not_found",
        })
    );
}

#[test]
fn entity_restored_event_carries_retarget_state() {
    let value = serde_json::to_value(EngineEvent::EntityRestored {
        target_id: 42,
        retarget_source_model_id: Some("model_hero".to_owned()),
        retarget_clip: Some("wave".to_owned()),
        retarget_clips: vec![RetargetClipSource {
            clip: "wave".to_owned(),
            source_model_id: "model_hero".to_owned(),
        }],
        retarget_model_wide_source_model_id: None,
    })
    .expect("EntityRestored serializa");
    assert_eq!(
        value,
        json!({
            "event": "entity_restored",
            "target_id": 42,
            "retarget_source_model_id": "model_hero",
            "retarget_clip": "wave",
            "retarget_clips": [
                { "clip": "wave", "source_model_id": "model_hero" }
            ],
        })
    );
}
