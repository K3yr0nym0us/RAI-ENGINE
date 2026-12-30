//! Console trace of what an AI agent does through MCP.

use serde_json::Value;

const TAG: &str = "[AI-AGENT]";

/// Console line for a tool call, or `None` for read-only inspection, which
/// would bury the actions.
pub(crate) fn console_line(tool: &str, args: &Value, error: Option<&str>) -> Option<String> {
    let what = match tool {
        "engine_command" => format!("Comando: {}", command_names(args)),
        "eval_rhai" => "Script Rhai ejecutado".to_string(),
        "editor_action" => format!(
            "Acción: {}",
            args.get("action").and_then(Value::as_str).unwrap_or("?")
        ),
        "screenshot" => {
            if args.get("camera").and_then(Value::as_str) == Some("agent") {
                "Captura de la cámara del agente".to_string()
            } else {
                "Captura del visor".to_string()
            }
        }
        "agent_camera" => "Cámara del agente".to_string(),
        _ => return None,
    };
    Some(match error {
        Some(error) => format!("{TAG} {what} — falló: {error}"),
        None => format!("{TAG} {what}"),
    })
}

/// Names (and target) of the commands in an `engine_command` call. Other
/// arguments are left out: they can be whole scripts.
fn command_names(args: &Value) -> String {
    let batch = args.get("commands").and_then(Value::as_array);
    let names: Vec<String> = args
        .get("command")
        .into_iter()
        .chain(batch.into_iter().flatten())
        .map(|command| {
            let name = command.get("cmd").and_then(Value::as_str).unwrap_or("?");
            match command.get("id").and_then(Value::as_u64) {
                Some(id) => format!("{name} (id {id})"),
                None => name.to_string(),
            }
        })
        .collect();
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn actions_are_logged_with_their_names_only() {
        let args = json!({ "commands": [
            { "cmd": "set_box_shape", "id": 7, "shape": {} },
            { "cmd": "list_entities" },
        ] });
        assert_eq!(
            console_line("engine_command", &args, None).as_deref(),
            Some("[AI-AGENT] Comando: set_box_shape (id 7), list_entities")
        );
        assert_eq!(
            console_line(
                "editor_action",
                &json!({ "action": "save_project" }),
                Some("x")
            )
            .as_deref(),
            Some("[AI-AGENT] Acción: save_project — falló: x")
        );
    }

    #[test]
    fn inspection_tools_stay_silent() {
        for tool in ["state", "describe_command", "list_entities", "get_entity"] {
            assert_eq!(console_line(tool, &json!({}), None), None);
        }
    }
}
