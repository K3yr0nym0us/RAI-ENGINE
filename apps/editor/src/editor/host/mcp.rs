use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::EditorWindow;
use crate::editor::mcp::coordination::{self, GlobalResource};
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
        let agent = coordination::parse_agent_id_arg(args)?;
        let _ = coordination::parse_scene_id_arg(args, self.app.active_scene_id())?;
        let now_ms = rai_engine_core::platform::now_unix_ms();
        self.app
            .coordination
            .check_resource_as(agent.as_ref(), GlobalResource::AgentCamera, now_ms)
            .map_err(|error| error.to_string())?;
        if let Some(agent) = agent.as_ref() {
            self.app.coordination.renew_holder_leases(agent, now_ms);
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
        let result = match crate::editor::mcp::idempotency::request_key(tool, args) {
            Ok(Some(key)) => {
                if let Some(cached) = self.mcp_request_cache.get(&key) {
                    return cached;
                }
                let result = self.dispatch_mcp_call(tool, args);
                self.mcp_request_cache.insert(key, result.clone());
                result
            }
            Ok(None) => self.dispatch_mcp_call(tool, args),
            Err(error) => Err(error),
        };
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
            "list_particle_emitters" => self.execute_list_particle_emitters(),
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

        let agent = coordination::parse_agent_id_arg(args)?;
        let scene_id = coordination::parse_scene_id_arg(args, self.app.active_scene_id())?;
        let expected = coordination::parse_expected_versions_arg(args)?;
        let alive_ids = self.alive_entity_ids();
        let now_ms = rai_engine_core::platform::now_unix_ms();
        self.app.coordination.check_commands(
            agent.as_ref(),
            scene_id,
            &commands,
            &expected,
            &alive_ids,
            now_ms,
        )?;
        if let Some(agent) = agent.as_ref() {
            self.app.coordination.renew_holder_leases(agent, now_ms);
        }

        let baseline_seq = events::current_seq();
        self.app.accept_agent_commands(&mut commands);
        let mut created_all: Vec<u32> = Vec::new();
        let mut version_ids: Vec<u64> = Vec::new();
        let mut summaries: Vec<Value> = Vec::with_capacity(commands.len());
        for command in &commands {
            let effect = coordination::command_effect(command);
            version_ids.extend(effect.touched_ids(&alive_ids));
            let before = self
                .engine
                .as_ref()
                .map(|engine| engine.entity_ids())
                .unwrap_or_default();
            self.handle_engine_command(command);
            let after = self
                .engine
                .as_ref()
                .map(|engine| engine.entity_ids())
                .unwrap_or_default();
            let created = created_ids(&before, &after);
            let mut summary = command_summary(command);
            if !created.is_empty()
                && let Some(object) = summary.as_object_mut()
            {
                object.insert("createdIds".into(), json!(&created));
            }
            let created_u64: Vec<u64> = created.iter().map(|&id| u64::from(id)).collect();
            if !created_u64.is_empty() {
                self.app.coordination.bump_entities(scene_id, &created_u64);
            }
            created_all.extend(created);
            summaries.push(summary);
        }
        let versions = self.version_map(scene_id, &version_ids);

        Ok(UiResult {
            value: json!({
                "accepted": commands.len(),
                "commands": summaries,
                "createdIds": created_all,
                "versions": versions,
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
        let mut forwarded = serde_json::Map::new();
        forwarded.insert("command".into(), command);
        for key in ["agent_id", "scene_id", "expected_versions"] {
            if let Some(value) = args.get(key) {
                forwarded.insert(key.into(), value.clone());
            }
        }
        self.execute_engine_command(&Value::Object(forwarded))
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

    fn execute_list_particle_emitters(&mut self) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("list_particle_emitters is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        let command = json!({"cmd":"list_particle_emitters"});
        validate_engine_command(true, &command)?;
        let baseline_seq = events::current_seq();
        self.app.apply_engine_command(&command);
        self.handle_engine_command(&command);
        Ok(UiResult {
            value: json!({"ok": true, "requested": "list_particle_emitters"}),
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
        let agent = coordination::parse_agent_id_arg(args)?;
        let _ = coordination::parse_scene_id_arg(args, self.app.active_scene_id())?;
        let now_ms = rai_engine_core::platform::now_unix_ms();
        self.app
            .coordination
            .check_resource_as(agent.as_ref(), GlobalResource::AgentCamera, now_ms)
            .map_err(|error| error.to_string())?;
        if let Some(agent) = agent.as_ref() {
            self.app.coordination.renew_holder_leases(agent, now_ms);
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
        if action == "lease" {
            let active_scene_id = self.app.active_scene_id();
            let value = coordination::apply_lease_action(
                &mut self.app.coordination,
                args,
                &action_args,
                active_scene_id,
                rai_engine_core::platform::now_unix_ms(),
            )?;
            return Ok(UiResult {
                value,
                baseline_seq,
            });
        }
        let scene_id = coordination::parse_scene_id_arg(args, self.app.active_scene_id())?;
        let agent = coordination::parse_agent_id_arg(args)?;
        let expected = coordination::parse_expected_versions_arg(args)?;
        let effect = coordination::editor_action_effect(action, &action_args);
        let alive_ids = self.alive_entity_ids();
        let now_ms = rai_engine_core::platform::now_unix_ms();
        self.app.coordination.check_effect(
            agent.as_ref(),
            scene_id,
            &effect,
            &expected,
            &alive_ids,
            now_ms,
        )?;
        if let Some(agent) = agent.as_ref() {
            self.app.coordination.renew_holder_leases(agent, now_ms);
        }
        let mut value = self.dispatch_editor_action(action, &action_args)?;
        let mut bump_ids = effect.touched_ids(&alive_ids);
        if action == "place_blueprint"
            && let Some(ids) = value.get("ids").and_then(Value::as_array)
        {
            for id in ids.iter().filter_map(Value::as_u64) {
                if !bump_ids.contains(&id) {
                    bump_ids.push(id);
                }
            }
        }
        if !bump_ids.is_empty() {
            self.app.coordination.bump_entities(scene_id, &bump_ids);
            let reported = effect.touched_ids(&alive_ids);
            if !reported.is_empty() {
                let versions = self.version_map(scene_id, &reported);
                if let Some(object) = value.as_object_mut() {
                    object.insert("versions".into(), versions);
                }
            }
        }
        Ok(UiResult {
            value,
            baseline_seq,
        })
    }

    fn dispatch_editor_action(
        &mut self,
        action: &str,
        action_args: &Value,
    ) -> Result<Value, String> {
        match action {
            "open_panel" => {
                let key = action_args
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "open_panel requires args.key".to_string())?;
                let command = crate::editor::assistant::CommandKind::open_panel(key)
                    .ok_or_else(|| format!("unknown panel key: {key}"))?;
                command.apply(&mut self.app)?;
                Ok(json!({ "ok": true, "action": "open_panel", "key": key }))
            }
            "save_project" => {
                let path = action_args
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
                match self.app.request_agent_save(path)? {
                    crate::editor::app::SaveStart::Started(request_id) => {
                        Ok(json!({ "ok": true, "action": "save_project", "requestId": request_id }))
                    }
                    crate::editor::app::SaveStart::Queued => {
                        Ok(json!({ "ok": true, "action": "save_project", "queued": true }))
                    }
                }
            }
            "simulate_input" => {
                let input = crate::editor::mcp::input::parse(action_args)?;
                let Some(super::InProcessEngine::Three(engine)) = self.engine.as_mut() else {
                    return Err("simulate_input needs a running 3D engine".into());
                };
                engine.inject_input(input)?;
                Ok(json!({ "ok": true, "action": "simulate_input" }))
            }
            _ => {
                if action == "create_blueprint"
                    && action_args
                        .get("entity_ids")
                        .and_then(Value::as_array)
                        .is_some_and(|ids| ids.len() > 1)
                {
                    return self.create_blueprint_group_action(action_args);
                }
                if action == "place_blueprint" {
                    return self.place_blueprint_action(action_args);
                }
                crate::editor::mcp::authoring::run(&mut self.app, action, action_args)
            }
        }
    }

    fn alive_entity_ids(&self) -> Vec<u64> {
        self.engine
            .as_ref()
            .map(|engine| {
                engine
                    .entity_ids()
                    .into_iter()
                    .map(u64::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    fn version_map(&self, scene_id: u64, ids: &[u64]) -> Value {
        let mut versions = serde_json::Map::new();
        for &id in ids {
            versions.insert(
                id.to_string(),
                json!(self.app.coordination.version(scene_id, id)),
            );
        }
        Value::Object(versions)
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
        if let Some(key) = object.keys().find(|key| {
            !matches!(
                key.as_str(),
                "id" | "position"
                    | "rotation"
                    | "scale"
                    | "name"
                    | "collision"
                    | "physics_enabled"
                    | "physics_type"
                    | "interactable"
            )
        }) {
            return Err(format!(
                "unknown argument '{key}' for place_blueprint; expected: id, position, rotation, scale, name, collision, physics_enabled, physics_type, interactable"
            ));
        }
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "args.id (blueprint id) is required".to_string())?
            .to_string();
        let position = match object.get("position") {
            Some(_) => parse_float_array::<3>(object.get("position"), "position")?,
            None => [0.0_f32; 3],
        };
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
        let mut command = json!({
            "cmd": "spawn_blueprint_instance",
            "blueprint": meta.clone(),
            "position": position,
        });
        if let Some(rotation) = rotation {
            command["rotation"] = json!(rotation);
        }
        if let Some(scale) = scale {
            command["scale"] = json!(scale);
        }
        for key in [
            "name",
            "collision",
            "physics_enabled",
            "physics_type",
            "interactable",
        ] {
            if let Some(value) = object.get(key) {
                command[key] = value.clone();
            }
        }
        validate_engine_command(true, &command)?;
        let ids = self
            .engine
            .as_mut()
            .ok_or_else(|| "engine is not ready yet".to_string())?
            .spawn_blueprint_instance(&meta, position, rotation, scale)?;
        self.apply_blueprint_instance_overrides(&ids, &command);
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

    fn apply_blueprint_instance_overrides(&mut self, ids: &[u32], command: &Value) {
        let Some(&root) = ids.first() else {
            return;
        };
        if let Some(name) = command
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            self.handle_engine_command(&json!({
                "cmd": "set_entity_name",
                "id": root,
                "name": name,
                "force": true,
            }));
        }
        let collision = command.get("collision").and_then(Value::as_bool);
        let physics_enabled = command.get("physics_enabled").and_then(Value::as_bool);
        let physics_type = command.get("physics_type").and_then(Value::as_str);
        let wants_physics = physics_enabled.unwrap_or(physics_type.is_some());
        for &id in ids {
            if let Some(collision) = collision {
                self.handle_engine_command(&json!({
                    "cmd": "set_entity_colision",
                    "id": id,
                    "colision": collision,
                }));
            }
            if wants_physics || physics_enabled == Some(false) {
                self.handle_engine_command(&json!({
                    "cmd": "set_physics",
                    "id": id,
                    "enabled": wants_physics,
                    "body_type": physics_type.unwrap_or("static"),
                }));
            }
        }
        if let Some(config) = command.get("interactable").and_then(Value::as_object) {
            let mut interactable = json!({"cmd": "set_interactable", "id": root});
            if let Some(object) = interactable.as_object_mut() {
                for (key, value) in config {
                    object.insert(key.clone(), value.clone());
                }
            }
            self.handle_engine_command(&interactable);
        }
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

/// Ids alive after a command that were not alive before it.
fn created_ids(before: &[u32], after: &[u32]) -> Vec<u32> {
    after
        .iter()
        .copied()
        .filter(|id| !before.contains(id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::created_ids;

    #[test]
    fn created_ids_are_the_new_alive_ids_in_order() {
        assert_eq!(created_ids(&[1, 2], &[1, 2, 4, 3]), vec![4, 3]);
        assert!(created_ids(&[1], &[1]).is_empty());
        assert_eq!(created_ids(&[], &[9]), vec![9]);
    }
}
