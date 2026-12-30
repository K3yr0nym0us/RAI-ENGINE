use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::EditorWindow;
use crate::editor::mcp::{UiCall, UiResult};

pub(super) struct PendingAgentScreenshot {
    tool: String,
    arguments: Value,
    reply: std::sync::mpsc::SyncSender<Result<UiResult, String>>,
    baseline_seq: u64,
    path: String,
}

fn parse_vec3_arg(value: Option<&Value>, name: &str) -> Result<[f32; 3], String> {
    parse_float_array::<3>(value, name)
}

fn parse_float_array<const N: usize>(
    value: Option<&Value>,
    name: &str,
) -> Result<[f32; N], String> {
    let array = value
        .and_then(Value::as_array)
        .ok_or_else(|| format!("'{name}' must be an array of {N} numbers"))?;
    if array.len() != N {
        return Err(format!("'{name}' must have {N} numbers"));
    }
    let mut out = [0.0_f32; N];
    for (slot, item) in out.iter_mut().zip(array) {
        let number = item
            .as_f64()
            .ok_or_else(|| format!("'{name}' must contain numbers"))?;
        if !number.is_finite() {
            return Err(format!("'{name}' must be finite"));
        }
        *slot = number as f32;
    }
    Ok(out)
}
use crate::editor::mcp::events;
use crate::editor::mcp::state;
use crate::editor::mcp::validate::{reject_hidden_authoring, validate_engine_command};

impl EditorWindow {
    /// Entry point for MCP calls from the server thread. Normal tools answer
    /// immediately; an agent-camera screenshot is parked until its offscreen
    /// capture finishes and answered on a later frame.
    pub(super) fn handle_mcp_call(&mut self, call: UiCall) {
        let UiCall {
            tool,
            arguments,
            reply,
        } = call;
        if tool == "screenshot" && arguments.get("camera").and_then(Value::as_str) == Some("agent")
        {
            if self.pending_agent_screenshot.is_some() {
                let error = "another agent screenshot is still in progress".to_string();
                if let Some(line) =
                    crate::editor::mcp::activity::console_line(&tool, &arguments, Some(&error))
                {
                    self.app.push_log(line, true);
                }
                let _ = reply.send(Err(error));
                self.window.request_redraw();
                return;
            }
            match self.start_agent_screenshot(&arguments) {
                Ok((baseline_seq, path)) => {
                    self.pending_agent_screenshot = Some(PendingAgentScreenshot {
                        tool,
                        arguments,
                        reply,
                        baseline_seq,
                        path,
                    });
                    self.window.request_redraw();
                }
                Err(error) => {
                    if let Some(line) =
                        crate::editor::mcp::activity::console_line(&tool, &arguments, Some(&error))
                    {
                        self.app.push_log(line, true);
                    }
                    let _ = reply.send(Err(error));
                    self.window.request_redraw();
                }
            }
            return;
        }
        let result = self.execute_mcp_call(&tool, &arguments);
        let _ = reply.send(result);
        self.window.request_redraw();
    }

    /// Polls the pending agent screenshot. Returns `true` while it is still in
    /// flight; when finished, sends the MCP reply and returns `false`.
    pub(super) fn poll_pending_agent_screenshot(&mut self) -> bool {
        let Some(pending_path) = self
            .pending_agent_screenshot
            .as_ref()
            .map(|pending| pending.path.clone())
        else {
            return false;
        };
        let outcome = match self.engine.as_mut() {
            Some(engine) => engine.poll_agent_camera_png(),
            None => Some((pending_path, Err("engine is not ready yet".to_string()))),
        };
        let Some((out_path, result)) = outcome else {
            return true;
        };
        let pending = self
            .pending_agent_screenshot
            .take()
            .expect("pending agent screenshot was checked");
        let path = if out_path.is_empty() {
            pending.path
        } else {
            out_path
        };
        let result = match result {
            Ok((width, height)) => Ok(UiResult {
                value: json!({
                    "ok": true,
                    "path": path,
                    "width": width,
                    "height": height,
                    "camera": "agent",
                    "immediate": true,
                }),
                baseline_seq: pending.baseline_seq,
            }),
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                Err(error)
            }
        };
        let error = result.as_ref().err().map(String::as_str);
        if let Some(line) =
            crate::editor::mcp::activity::console_line(&pending.tool, &pending.arguments, error)
        {
            self.app.push_log(line, error.is_some());
        }
        let _ = pending.reply.send(result);
        self.window.request_redraw();
        false
    }

    fn start_agent_screenshot(&mut self, args: &Value) -> Result<(u64, String), String> {
        if !self.app.cli.context.is_3d() {
            return Err("screenshot is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        if args.get("position").is_some() || args.get("target").is_some() {
            let eye = parse_vec3_arg(args.get("position"), "position")?;
            let target = parse_vec3_arg(args.get("target"), "target")?;
            let fov_degrees = args
                .get("fov_degrees")
                .and_then(Value::as_f64)
                .unwrap_or(55.0) as f32;
            self.engine
                .as_mut()
                .ok_or_else(|| "engine is not ready yet".to_string())?
                .set_agent_camera(eye, target, fov_degrees)?;
        }
        let width = args.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
        let height = args.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rai-editor-agent-view-{}-{}.png",
            std::process::id(),
            nanos
        ));
        let path_str = path.to_string_lossy().to_string();
        let baseline_seq = events::current_seq();
        self.engine
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .begin_agent_camera_png(&path_str, width, height)?;
        Ok((baseline_seq, path_str))
    }

    pub(super) fn execute_mcp_call(
        &mut self,
        tool: &str,
        args: &Value,
    ) -> Result<UiResult, String> {
        let result = self.dispatch_mcp_call(tool, args);
        let error = result.as_ref().err().map(String::as_str);
        if let Some(line) = crate::editor::mcp::activity::console_line(tool, args, error) {
            self.app.push_log(line, error.is_some());
        }
        result
    }

    fn dispatch_mcp_call(&mut self, tool: &str, args: &Value) -> Result<UiResult, String> {
        match tool {
            "state" => {
                let sections = state::parse_sections(args.get("sections"));
                let baseline_seq = events::current_seq();
                let value = state::snapshot(&self.app, self.engine.is_some(), sections.as_deref());
                Ok(UiResult {
                    value,
                    baseline_seq,
                })
            }
            "engine_command" => self.execute_engine_command(args),
            "eval_rhai" => self.execute_eval_rhai(args),
            "editor_action" => self.execute_editor_action(args),
            "describe_command" => self.execute_describe_command(args),
            "list_entities" => self.execute_list_entities(),
            "get_entity" => self.execute_get_entity(args),
            "screenshot" => self.execute_screenshot(args),
            "agent_camera" => self.execute_agent_camera(args),
            _ => Err(format!("unknown MCP tool: {tool}")),
        }
    }

    fn execute_engine_command(&mut self, args: &Value) -> Result<UiResult, String> {
        let mut commands: Vec<Value> = Vec::new();
        if let Some(command) = args.get("command") {
            if !command.is_object() {
                return Err("engine_command.command must be a JSON object".into());
            }
            commands.push(command.clone());
        }
        if let Some(items) = args.get("commands") {
            let arr = items
                .as_array()
                .ok_or_else(|| "engine_command.commands must be an array".to_string())?;
            for item in arr {
                if !item.is_object() {
                    return Err("every engine command must be a JSON object".into());
                }
                commands.push(item.clone());
            }
        }
        if commands.is_empty() {
            return Err("engine_command requires 'command' or 'commands'".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }

        let is_3d = self.app.cli.context.is_3d();
        for command in &commands {
            if command.get("cmd").and_then(Value::as_str) == Some("capture_viewport") {
                return Err(
                    "capture_viewport is not allowed via engine_command; use the screenshot MCP tool"
                        .into(),
                );
            }
            validate_engine_command(is_3d, command)?;
            reject_hidden_authoring(command)?;
        }

        let baseline_seq = events::current_seq();
        self.app.accept_agent_commands(&mut commands);
        for command in &commands {
            self.handle_engine_command(command);
        }

        Ok(UiResult {
            value: json!({
                "accepted": commands.len(),
                "commands": commands.iter().map(command_summary).collect::<Vec<_>>(),
            }),
            baseline_seq,
        })
    }

    fn execute_eval_rhai(&mut self, args: &Value) -> Result<UiResult, String> {
        let source = args
            .get("source")
            .and_then(Value::as_str)
            .ok_or_else(|| "eval_rhai requires 'source' string".to_string())?;
        if source.trim().is_empty() {
            return Err("eval_rhai requires a non-empty 'source'".into());
        }
        let command = json!({
            "cmd": "eval_rhai_snippet",
            "source": source,
        });
        self.execute_engine_command(&json!({ "command": command }))
    }

    fn execute_describe_command(&self, args: &Value) -> Result<UiResult, String> {
        let cmd = args
            .get("cmd")
            .and_then(Value::as_str)
            .ok_or_else(|| "describe_command requires 'cmd' string".to_string())?;
        let is_3d = self.app.cli.context.is_3d();
        let value = crate::editor::mcp::command_catalog::describe(cmd, is_3d)?;
        Ok(UiResult {
            value,
            baseline_seq: events::current_seq(),
        })
    }

    fn execute_list_entities(&mut self) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("list_entities is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        let command = json!({"cmd":"list_entities"});
        validate_engine_command(true, &command)?;
        let baseline_seq = events::current_seq();
        self.app.apply_engine_command(&command);
        self.handle_engine_command(&command);
        Ok(UiResult {
            value: json!({"ok": true, "requested": "list_entities"}),
            baseline_seq,
        })
    }

    fn execute_get_entity(&mut self, args: &Value) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("get_entity is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        let id = args
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| "get_entity requires an integer 'id'".to_string())?;
        if id > u32::MAX as u64 {
            return Err(format!("get_entity id {id} is out of range"));
        }
        let command = json!({"cmd":"list_entities"});
        validate_engine_command(true, &command)?;
        let baseline_seq = events::current_seq();
        self.app.apply_engine_command(&command);
        self.handle_engine_command(&command);
        Ok(UiResult {
            value: json!({"ok": true, "requested": "get_entity", "id": id}),
            baseline_seq,
        })
    }

    fn execute_agent_camera(&mut self, args: &Value) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("agent_camera is only available for 3D projects".into());
        }
        let baseline_seq = events::current_seq();
        let action = args.get("action").and_then(Value::as_str).unwrap_or("set");
        match action {
            "clear" => {
                self.engine
                    .as_mut()
                    .ok_or_else(|| "engine is not ready yet".to_string())?
                    .clear_agent_camera()?;
                Ok(UiResult {
                    value: json!({"ok": true, "action": "clear"}),
                    baseline_seq,
                })
            }
            "set" => {
                let eye = parse_vec3_arg(args.get("position"), "position")?;
                let target = parse_vec3_arg(args.get("target"), "target")?;
                let fov_degrees = args
                    .get("fov_degrees")
                    .and_then(Value::as_f64)
                    .unwrap_or(55.0) as f32;
                self.engine
                    .as_mut()
                    .ok_or_else(|| "engine is not ready yet".to_string())?
                    .set_agent_camera(eye, target, fov_degrees)?;
                Ok(UiResult {
                    value: json!({
                        "ok": true,
                        "action": "set",
                        "position": eye,
                        "target": target,
                        "fov_degrees": fov_degrees.clamp(10.0, 120.0),
                    }),
                    baseline_seq,
                })
            }
            other => Err(format!(
                "agent_camera.action must be 'set' or 'clear', got '{other}'"
            )),
        }
    }

    fn execute_screenshot(&mut self, args: &Value) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("screenshot is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        let camera = args
            .get("camera")
            .and_then(Value::as_str)
            .unwrap_or("editor");
        if camera == "agent" {
            return Err("agent camera screenshots are handled asynchronously".into());
        }
        if camera != "editor" {
            return Err("screenshot.camera must be 'editor' or 'agent'".into());
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rai-editor-viewport-{}-{}.png",
            std::process::id(),
            nanos
        ));
        let path_str = path.to_string_lossy().to_string();
        let include_ui = args
            .get("include_ui")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let command = json!({"cmd":"capture_viewport","path": path_str,"include_ui": include_ui});
        // capture_viewport is intentionally rejected for raw engine_command; the
        // screenshot tool is the controlled path (editor-picked temp file).
        let baseline_seq = events::current_seq();
        self.app.apply_engine_command(&command);
        self.handle_engine_command(&command);
        Ok(UiResult {
            value: json!({"ok": true, "path": path_str}),
            baseline_seq,
        })
    }

    fn execute_editor_action(&mut self, args: &Value) -> Result<UiResult, String> {
        let baseline_seq = events::current_seq();
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| "editor_action requires 'action'".to_string())?;
        let action_args = args.get("args").cloned().unwrap_or_else(|| json!({}));

        match action {
            "open_panel" => {
                let key = action_args
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "open_panel requires args.key".to_string())?;
                let command = crate::editor::assistant::CommandKind::open_panel(key)
                    .ok_or_else(|| format!("unknown panel key: {key}"))?;
                command.apply(&mut self.app)?;
                Ok(UiResult {
                    value: json!({ "ok": true, "action": "open_panel", "key": key }),
                    baseline_seq,
                })
            }
            "save_project" => {
                let path = action_args
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let request_id = if let Some(path) = path {
                    self.app.begin_save_as(PathBuf::from(path))?
                } else if self.app.project_dir.is_some() {
                    self.app.begin_save(false).ok_or(crate::editor::app::BUSY)?
                } else {
                    return Err("path is required for the first save".into());
                };
                Ok(UiResult {
                    value: json!({ "ok": true, "action": "save_project", "requestId": request_id }),
                    baseline_seq,
                })
            }
            "simulate_input" => {
                let input = crate::editor::mcp::input::parse(&action_args)?;
                let Some(super::InProcessEngine::Three(engine)) = self.engine.as_mut() else {
                    return Err("simulate_input needs a running 3D engine".into());
                };
                engine.inject_input(input)?;
                Ok(UiResult {
                    value: json!({ "ok": true, "action": "simulate_input" }),
                    baseline_seq,
                })
            }
            _ => {
                if action == "create_blueprint"
                    && action_args
                        .get("entity_ids")
                        .and_then(Value::as_array)
                        .is_some_and(|ids| ids.len() > 1)
                {
                    let value = self.create_blueprint_group_action(&action_args)?;
                    return Ok(UiResult {
                        value,
                        baseline_seq,
                    });
                }
                if action == "place_blueprint" {
                    let value = self.place_blueprint_action(&action_args)?;
                    return Ok(UiResult {
                        value,
                        baseline_seq,
                    });
                }
                let value =
                    crate::editor::mcp::authoring::run(&mut self.app, action, &action_args)?;
                Ok(UiResult {
                    value,
                    baseline_seq,
                })
            }
        }
    }

    fn create_blueprint_group_action(&mut self, args: &Value) -> Result<Value, String> {
        let object = args
            .as_object()
            .ok_or_else(|| "create_blueprint args must be an object".to_string())?;
        if let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "entity_ids" | "name"))
        {
            return Err(format!(
                "unknown argument '{key}' for create_blueprint; expected: entity_ids, name"
            ));
        }
        let list = object
            .get("entity_ids")
            .and_then(Value::as_array)
            .ok_or_else(|| "args.entity_ids must be an array of entity ids".to_string())?;
        let mut ids = Vec::new();
        for item in list {
            let id = item
                .as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| "args.entity_ids must contain entity ids".to_string())?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.len() < 2 {
            return Err("args.entity_ids needs at least two entities".into());
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let editor_ids: Vec<u64> = ids.iter().map(|id| u64::from(*id)).collect();
        let names: Vec<String> = editor_ids
            .iter()
            .map(|id| {
                self.app
                    .project_state
                    .entity_meta_for(*id)
                    .and_then(|meta| meta.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Entity_{id}"))
            })
            .collect();
        let capture = self
            .engine
            .as_ref()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .capture_blueprint_group(&ids)?;
        let blueprint_id = crate::editor::ui::convert_blueprint_modal::convert_group_to_blueprint(
            &mut self.app,
            &editor_ids,
            &names,
            name.as_deref(),
            Some(&capture),
            false,
        );
        Ok(json!({ "ok": true, "id": blueprint_id, "group": true }))
    }

    fn place_blueprint_action(&mut self, args: &Value) -> Result<Value, String> {
        let object = args
            .as_object()
            .ok_or_else(|| "place_blueprint args must be an object".to_string())?;
        if let Some(key) = object
            .keys()
            .find(|key| !matches!(key.as_str(), "id" | "position" | "rotation" | "scale"))
        {
            return Err(format!(
                "unknown argument '{key}' for place_blueprint; expected: id, position, rotation, scale"
            ));
        }
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "args.id (blueprint id) is required".to_string())?
            .to_string();
        let position = parse_float_array::<3>(object.get("position"), "position")?;
        let rotation = object
            .get("rotation")
            .map(|value| parse_float_array::<4>(Some(value), "rotation"))
            .transpose()?;
        let scale = object
            .get("scale")
            .map(|value| parse_float_array::<3>(Some(value), "scale"))
            .transpose()?;
        let blueprint = self
            .app
            .project_state
            .blueprints
            .iter()
            .find(|blueprint| blueprint.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .cloned()
            .or_else(|| self.app.worldgen.find_engine_blueprint(&id).cloned())
            .ok_or_else(|| format!("unknown blueprint id: {id}"))?;
        if crate::editor::blueprint_inheritance::is_group_blueprint(&blueprint)
            && blueprint
                .get("parts")
                .and_then(Value::as_array)
                .is_none_or(|parts| parts.is_empty())
        {
            return Err(
                "blueprint parts are not captured yet; call create_blueprint and wait for the group to finish, then retry"
                    .into(),
            );
        }
        let meta = crate::editor::ui::quick_build_modal::placement_blueprint_meta(&blueprint);
        let ids = self
            .engine
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .spawn_blueprint_instance(&meta, position, rotation, scale)?;
        let editor_ids: Vec<u64> = ids.iter().map(|id| u64::from(*id)).collect();
        crate::editor::blueprint_inheritance::register_blueprint_instance_meta(
            &mut self.app,
            &blueprint,
            &editor_ids,
        );
        Ok(json!({
            "ok": true,
            "blueprint_id": id,
            "ids": ids,
            "root_id": ids.first(),
        }))
    }
}

/// Name and target of a dispatched command; the rest may be whole scripts.
fn command_summary(command: &Value) -> Value {
    let mut summary = command.clone();
    if let Some(fields) = summary.as_object_mut() {
        fields.retain(|key, _| key == "cmd" || key == "id");
    }
    summary
}
