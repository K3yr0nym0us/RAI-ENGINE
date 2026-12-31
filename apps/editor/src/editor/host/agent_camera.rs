//! Per-agent inspection cameras and queued offscreen screenshots.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::{AgentCamera, EditorWindow};
use crate::editor::mcp::coordination::{self, AgentId, GlobalResource};
use crate::editor::mcp::{UiResult, events};

pub(super) const ANONYMOUS_AGENT_OWNER: &str = "anonymous";

pub(super) struct PendingAgentScreenshot {
    tool: String,
    arguments: Value,
    reply: std::sync::mpsc::SyncSender<Result<UiResult, String>>,
    baseline_seq: u64,
    path: String,
    owner: String,
    camera: AgentCamera,
    width: u32,
    height: u32,
    started: bool,
}

fn camera_owner(agent: Option<&AgentId>) -> String {
    agent
        .map(|agent| agent.as_str().to_string())
        .unwrap_or_else(|| ANONYMOUS_AGENT_OWNER.to_string())
}

fn parse_camera_pose(args: &Value) -> Result<Option<AgentCamera>, String> {
    if args.get("position").is_none() && args.get("target").is_none() {
        return Ok(None);
    }
    let eye = super::mcp::parse_vec3_arg(args.get("position"), "position")?;
    let target = super::mcp::parse_vec3_arg(args.get("target"), "target")?;
    let fov_degrees = args
        .get("fov_degrees")
        .and_then(Value::as_f64)
        .unwrap_or(55.0) as f32;
    AgentCamera::new(eye, target, fov_degrees).map(Some)
}

impl EditorWindow {
    pub(super) fn handle_agent_screenshot_call(
        &mut self,
        tool: String,
        arguments: Value,
        reply: std::sync::mpsc::SyncSender<Result<UiResult, String>>,
    ) {
        match self.enqueue_agent_screenshot(&tool, &arguments, &reply) {
            Ok(pending) => {
                self.pending_agent_screenshots.push_back(pending);
                self.advance_agent_screenshot_queue();
            }
            Err(error) => {
                if let Some(line) =
                    crate::editor::mcp::activity::console_line(&tool, &arguments, Some(&error))
                {
                    self.app.push_log(line, true);
                }
                let _ = reply.send(Err(error));
            }
        }
    }

    fn enqueue_agent_screenshot(
        &mut self,
        tool: &str,
        args: &Value,
        reply: &std::sync::mpsc::SyncSender<Result<UiResult, String>>,
    ) -> Result<PendingAgentScreenshot, String> {
        if !self.app.cli.context.is_3d() {
            return Err("screenshot is only available for 3D projects".into());
        }
        if self.engine.is_none() {
            return Err("engine is not ready yet".into());
        }
        let agent = coordination::parse_agent_id_arg(args)?;
        let owner = camera_owner(agent.as_ref());
        let _ = coordination::parse_scene_id_arg(args, self.app.active_scene_id())?;
        let now_ms = rai_engine_core::platform::now_unix_ms();
        self.app
            .coordination
            .check_resource_as(agent.as_ref(), GlobalResource::AgentCamera, now_ms)
            .map_err(|error| error.to_string())?;
        if let Some(agent) = agent.as_ref() {
            self.app.coordination.renew_holder_leases(agent, now_ms);
        }
        let camera = match parse_camera_pose(args)? {
            Some(camera) => self
                .engine
                .as_mut()
                .ok_or_else(|| "engine is not ready yet".to_string())?
                .set_agent_camera(
                    &owner,
                    camera.eye_array(),
                    camera.target_array(),
                    camera.fov_degrees(),
                    now_ms,
                )?,
            None => self
                .engine
                .as_mut()
                .ok_or_else(|| "engine is not ready yet".to_string())?
                .agent_camera(&owner, now_ms)
                .ok_or_else(|| {
                    format!(
                        "agent camera is not set for '{owner}'; use agent_camera set or pass position and target"
                    )
                })?,
        };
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
        Ok(PendingAgentScreenshot {
            tool: tool.to_string(),
            arguments: args.clone(),
            reply: reply.clone(),
            baseline_seq,
            path: path_str,
            owner,
            camera,
            width,
            height,
            started: false,
        })
    }

    pub(super) fn advance_agent_screenshot_queue(&mut self) {
        loop {
            let Some(front) = self.pending_agent_screenshots.front() else {
                return;
            };
            if front.started {
                return;
            }
            let (owner, path, width, height, camera) = (
                front.owner.clone(),
                front.path.clone(),
                front.width,
                front.height,
                front.camera,
            );
            let now_ms = rai_engine_core::platform::now_unix_ms();
            let result = match self.engine.as_mut() {
                Some(engine) => engine.begin_agent_camera_png(
                    &owner,
                    &path,
                    width,
                    height,
                    now_ms,
                    Some(camera),
                ),
                None => Err("engine is not ready yet".to_string()),
            };
            match result {
                Ok(()) => {
                    if let Some(front) = self.pending_agent_screenshots.front_mut() {
                        front.started = true;
                    }
                    return;
                }
                Err(error) => {
                    let pending = self
                        .pending_agent_screenshots
                        .pop_front()
                        .expect("pending agent screenshot was checked");
                    self.fail_pending_agent_screenshot(pending, error);
                }
            }
        }
    }

    /// Polls the active agent screenshot. Returns `true` while any capture is
    /// still queued or in flight; finished replies are sent as they complete.
    pub(super) fn poll_pending_agent_screenshot(&mut self) -> bool {
        if self.pending_agent_screenshots.is_empty() {
            return false;
        }
        if self
            .pending_agent_screenshots
            .front()
            .is_some_and(|pending| !pending.started)
        {
            self.advance_agent_screenshot_queue();
        }
        let Some(pending_path) = self
            .pending_agent_screenshots
            .front()
            .map(|pending| pending.path.clone())
        else {
            return false;
        };
        let outcome = match self.engine.as_mut() {
            Some(engine) => engine.poll_agent_camera_png(),
            None => Some((pending_path, Err("engine is not ready yet".to_string()))),
        };
        if let Some((out_path, result)) = outcome {
            let pending = self
                .pending_agent_screenshots
                .pop_front()
                .expect("pending agent screenshot was checked");
            self.complete_agent_screenshot(pending, out_path, result);
            self.advance_agent_screenshot_queue();
        }
        !self.pending_agent_screenshots.is_empty()
    }

    fn complete_agent_screenshot(
        &mut self,
        pending: PendingAgentScreenshot,
        out_path: String,
        result: Result<(u32, u32), String>,
    ) {
        let path = if out_path.is_empty() {
            pending.path.clone()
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
                    "agent_id": pending.owner.as_str(),
                    "immediate": true,
                }),
                baseline_seq: pending.baseline_seq,
            }),
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                Err(error)
            }
        };
        self.reply_agent_screenshot(&pending, result);
    }

    fn fail_pending_agent_screenshot(&mut self, pending: PendingAgentScreenshot, error: String) {
        let _ = std::fs::remove_file(&pending.path);
        self.reply_agent_screenshot(&pending, Err(error));
    }

    fn reply_agent_screenshot(
        &mut self,
        pending: &PendingAgentScreenshot,
        result: Result<UiResult, String>,
    ) {
        let error = result.as_ref().err().map(String::as_str);
        if let Some(line) =
            crate::editor::mcp::activity::console_line(&pending.tool, &pending.arguments, error)
        {
            self.app.push_log(line, error.is_some());
        }
        let _ = pending.reply.send(result);
    }

    pub(super) fn clear_agent_camera_for_agent(&mut self, agent: &str) {
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.clear_agent_camera(agent);
        }
    }

    pub(super) fn execute_agent_camera(&mut self, args: &Value) -> Result<UiResult, String> {
        if !self.app.cli.context.is_3d() {
            return Err("agent_camera is only available for 3D projects".into());
        }
        let agent = coordination::parse_agent_id_arg(args)?;
        let owner = camera_owner(agent.as_ref());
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
                let cleared = self
                    .engine
                    .as_mut()
                    .ok_or_else(|| "engine is not ready yet".to_string())?
                    .clear_agent_camera(&owner)?;
                Ok(UiResult {
                    value: json!({
                        "ok": true,
                        "action": "clear",
                        "agent_id": owner,
                        "cleared": cleared,
                    }),
                    baseline_seq,
                })
            }
            "set" => {
                let camera = parse_camera_pose(args)?.ok_or_else(|| {
                    "agent_camera set requires 'position' and 'target'".to_string()
                })?;
                let camera = self
                    .engine
                    .as_mut()
                    .ok_or_else(|| "engine is not ready yet".to_string())?
                    .set_agent_camera(
                        &owner,
                        camera.eye_array(),
                        camera.target_array(),
                        camera.fov_degrees(),
                        now_ms,
                    )?;
                Ok(UiResult {
                    value: json!({
                        "ok": true,
                        "action": "set",
                        "agent_id": owner,
                        "position": camera.eye_array(),
                        "target": camera.target_array(),
                        "fov_degrees": camera.fov_degrees(),
                    }),
                    baseline_seq,
                })
            }
            other => Err(format!(
                "agent_camera.action must be 'set' or 'clear', got '{other}'"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn camera_owner_defaults_to_anonymous_and_keeps_agent_id() {
        assert_eq!(camera_owner(None), "anonymous");
        let bob = AgentId::parse("bob").expect("agent id");
        assert_eq!(camera_owner(Some(&bob)), "bob");
    }

    #[test]
    fn parse_camera_pose_requires_position_and_target_together() {
        assert!(parse_camera_pose(&json!({})).expect("none").is_none());
        let camera = parse_camera_pose(&json!({
            "position": [1.0, 2.0, 3.0],
            "target": [0.0, 0.0, 0.0],
        }))
        .expect("pose")
        .expect("camera");
        assert_eq!(camera.eye_array(), [1.0, 2.0, 3.0]);
        assert!((camera.fov_degrees() - 55.0).abs() < 1e-4);
        assert!(parse_camera_pose(&json!({"position": [1.0, 2.0, 3.0]})).is_err());
        assert!(
            parse_camera_pose(&json!({
                "position": [1.0, 2.0, 3.0],
                "target": [1.0, 2.0, 3.0],
            }))
            .is_err()
        );
    }
}
