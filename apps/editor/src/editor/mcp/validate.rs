use serde_json::Value;

use rai_engine_2d::ipc::EngineCommand2dOnly;
use rai_engine_3d::ipc::EngineCommand3dOnly;
use rai_engine_core::ipc::EngineCommandCommon;

pub(crate) fn validate_engine_command(is_3d: bool, command: &Value) -> Result<(), String> {
    let object = command
        .as_object()
        .ok_or_else(|| "engine command must be a JSON object".to_string())?;
    let cmd = object
        .get("cmd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "engine command requires a non-empty \"cmd\" string".to_string())?;

    let common_err = match serde_json::from_value::<EngineCommandCommon>(command.clone()) {
        Ok(_) => return crate::editor::mcp::schema::check_unknown_fields(is_3d, command),
        Err(err) => err,
    };

    let specific_result = if is_3d {
        serde_json::from_value::<EngineCommand3dOnly>(command.clone()).map(|_| ())
    } else {
        serde_json::from_value::<EngineCommand2dOnly>(command.clone()).map(|_| ())
    };

    match specific_result {
        Ok(()) => crate::editor::mcp::schema::check_unknown_fields(is_3d, command),
        Err(specific_err) => {
            let common_msg = common_err.to_string();
            let specific_msg = specific_err.to_string();
            let unknown_common = is_unknown_variant(&common_msg);
            let unknown_specific = is_unknown_variant(&specific_msg);
            if unknown_common
                && unknown_specific
                && crate::editor::mcp::authoring::is_editor_action(cmd)
            {
                return Err(format!("{cmd} is an editor_action, not an engine command"));
            }
            let chosen = if unknown_common {
                // Not a shared command; prefer the active-engine specific error.
                // If both are unknown-variant, the specific error is still useful.
                if unknown_specific {
                    format!(
                        "unknown command for {} engine: {specific_msg}",
                        if is_3d { "3D" } else { "2D" }
                    )
                } else {
                    specific_msg
                }
            } else {
                // Shared command name but invalid/missing fields.
                common_msg
            };
            Err(format!(
                "invalid {} engine command: {chosen}. Use describe_command for fields/example (cmd: \"{cmd}\").",
                if is_3d { "3D" } else { "2D" }
            ))
        }
    }
}

/// Refuses, for agents, the commands that would leave content in the engine
/// that no editor window lists and a save would not keep.
pub(crate) fn reject_hidden_authoring(command: &Value) -> Result<(), String> {
    let cmd = command
        .get("cmd")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let has_scripts = |value: &Value| {
        value
            .get("scripts")
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty())
    };
    let instead = match cmd {
        "sync_player_ui_screens" | "sync_ui_menus" | "sync_ui_overlays" => {
            "editor_action create_screen, update_screen or delete_screen"
        }
        "duplicate_player_ui_screen" => "editor_action duplicate_screen",
        "sync_interaction_tooltips" => {
            "editor_action create_tooltip, update_tooltip or delete_tooltip"
        }
        "export_save_snapshot" => {
            "state sections and filtered list_entities instead of dumping the whole project"
        }
        "set_animation" if has_scripts(command) => "load_script on the entity",
        "apply_entity_restore"
            if command
                .get("animations")
                .and_then(Value::as_array)
                .is_some_and(|list| list.iter().any(has_scripts)) =>
        {
            "load_script on the entity"
        }
        _ => return Ok(()),
    };
    Err(format!(
        "{cmd} would store content the editor cannot show or save; use {instead}"
    ))
}

fn is_unknown_variant(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("unknown variant")
}

#[cfg(test)]
mod tests {
    use super::{reject_hidden_authoring, validate_engine_command};
    use serde_json::json;

    #[test]
    fn agents_cannot_store_content_the_editor_would_not_keep() {
        for command in [
            json!({"cmd":"sync_ui_menus","screens":[]}),
            json!({"cmd":"sync_interaction_tooltips","tooltips":[]}),
            json!({"cmd":"set_animation","id":1,"scripts":[{"name":"a","source":"1"}]}),
            json!({"cmd":"apply_entity_restore","id":1,"animations":[{"scripts":[{}]}]}),
            json!({"cmd":"export_save_snapshot"}),
        ] {
            assert!(reject_hidden_authoring(&command).is_err(), "{command}");
        }
        for command in [
            json!({"cmd":"set_animation","id":1,"scripts":[]}),
            json!({"cmd":"load_script","id":1,"script_id":"scr_a","name":"a","source":"1"}),
            json!({"cmd":"eval_rhai_snippet","source":"1"}),
        ] {
            assert!(reject_hidden_authoring(&command).is_ok(), "{command}");
        }
    }

    #[test]
    fn accepts_common_3d_command() {
        let cmd = json!({"cmd":"set_transform","id":1,"position":[0.0,0.0,0.0]});
        assert!(validate_engine_command(true, &cmd).is_ok());
    }

    #[test]
    fn accepts_2d_command() {
        let cmd = json!({"cmd":"export_save_snapshot"});
        assert!(validate_engine_command(false, &cmd).is_ok());
    }

    #[test]
    fn accepts_3d_only_command() {
        let cmd = json!({"cmd":"clear_scene_content"});
        assert!(validate_engine_command(true, &cmd).is_ok());
    }

    #[test]
    fn spawn_object_accepts_final_configuration_and_rejects_unknown_interactable_fields() {
        let mut cmd = json!({
            "cmd": "spawn_editor_box",
            "shape": "cylinder",
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "color": [1.0, 0.0, 0.0, 0.5],
            "texture_path": "library:metal",
            "physics_enabled": true,
            "physics_type": "dynamic",
            "interactable": {"enabled": true, "key": "F", "tooltip_id": "tip_1"}
        });
        assert!(validate_engine_command(true, &cmd).is_ok());
        cmd["interactable"]["keyy"] = json!("G");
        assert!(
            validate_engine_command(true, &cmd)
                .unwrap_err()
                .contains("interactable.keyy")
        );
    }

    #[test]
    fn accepts_plane_area_and_rejects_misspelled_field() {
        let mut cmd = json!({"cmd":"spawn_plane_area","kind":"wall","position":[0.0,0.0,0.0],"size":[2.0,3.0],"yaw_degrees":45.0});
        assert!(validate_engine_command(true, &cmd).is_ok());
        assert!(validate_engine_command(false, &cmd).is_err());
        cmd["yaw_degres"] = json!(45.0);
        assert!(
            validate_engine_command(true, &cmd)
                .unwrap_err()
                .contains("yaw_degres")
        );
    }

    #[test]
    fn rejects_missing_cmd() {
        let err = validate_engine_command(true, &json!({"id":1})).unwrap_err();
        assert!(err.contains("cmd"));
    }

    #[test]
    fn rejects_non_object() {
        let err = validate_engine_command(false, &json!("nope")).unwrap_err();
        assert!(err.contains("object"));
    }

    #[test]
    fn editor_action_sent_as_engine_command_gets_brief_hint() {
        let err = validate_engine_command(true, &json!({"cmd":"list_tooltips"})).unwrap_err();
        assert_eq!(
            err,
            "list_tooltips is an editor_action, not an engine command"
        );
        let err = validate_engine_command(false, &json!({"cmd":"create_tooltip"})).unwrap_err();
        assert_eq!(
            err,
            "create_tooltip is an editor_action, not an engine command"
        );
    }

    #[test]
    fn rejects_unknown_3d_command_with_useful_message() {
        let err = validate_engine_command(true, &json!({"cmd":"definitely_not_real"})).unwrap_err();
        assert!(err.contains("invalid 3D engine command"));
        assert!(
            err.to_ascii_lowercase().contains("unknown variant") || err.contains("unknown command")
        );
    }

    #[test]
    fn missing_required_common_field_reports_field() {
        let err = validate_engine_command(true, &json!({"cmd":"set_transform"})).unwrap_err();
        assert!(err.contains("invalid 3D engine command"));
        assert!(err.contains("missing field") || err.contains("id"));
    }

    #[test]
    fn three_d_only_command_rejected_on_2d_with_useful_message() {
        let err = validate_engine_command(false, &json!({"cmd":"spawn_editor_box","position":[0.0,0.0,0.0],"rotation":[0.0,0.0,0.0,1.0],"scale":[1.0,1.0,1.0]})).unwrap_err();
        assert!(err.contains("invalid 2D engine command"));
        assert!(
            err.to_ascii_lowercase().contains("unknown variant") || err.contains("unknown command")
        );
    }
}
