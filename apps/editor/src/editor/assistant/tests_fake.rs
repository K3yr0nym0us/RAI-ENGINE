//! Fake OpenCode HTTP server and shared helpers for assistant tests.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::editor::cli::Locale;
use crate::editor::plugin_runtime;

static FAKE_SERVER_LOCK: Mutex<()> = Mutex::new(());

type FakePermission = (String, String, String, Vec<String>);

#[derive(Default)]
pub(super) struct FakeState {
    pub(super) next_session: u32,
    pub(super) next_message: u32,
    pub(super) sessions: HashSet<String>,
    pub(super) messages: HashMap<String, Vec<Value>>,
    pub(super) inbox: HashMap<String, Vec<(String, String, String)>>, // id, text, delivery
    pub(super) active: HashSet<String>,
    pub(super) children: HashMap<String, Vec<String>>,
    /// session, id, action, resources
    pub(super) permissions: HashMap<String, Vec<FakePermission>>,
    pub(super) interrupted: Vec<String>,
    pub(super) cancelled_inbox: Vec<String>,
    pub(super) replied: Vec<(String, String, String)>,
    pub(super) prompt_texts: Vec<String>,
    pub(super) clock: i64,
}

impl FakeState {
    pub(super) fn tick(&mut self) -> i64 {
        self.clock += 1;
        self.clock
    }

    pub(super) fn create_session(&mut self, parent: Option<&str>) -> String {
        self.next_session += 1;
        let id = format!("ses_{}", self.next_session);
        self.sessions.insert(id.clone());
        if let Some(parent) = parent {
            self.children
                .entry(parent.to_string())
                .or_default()
                .push(id.clone());
        }
        id
    }

    pub(super) fn push_user(&mut self, session: &str, id: &str, text: &str) {
        let created = self.tick();
        self.messages
            .entry(session.to_string())
            .or_default()
            .insert(
                0,
                json!({
                    "id": id,
                    "type": "user",
                    "time": { "created": created },
                    "text": text,
                }),
            );
    }

    pub(super) fn push_assistant(&mut self, session: &str, id: &str, text: &str) {
        let created = self.tick();
        self.messages
            .entry(session.to_string())
            .or_default()
            .insert(
                0,
                json!({
                    "id": id,
                    "type": "assistant",
                    "time": { "created": created },
                    "finish": "stop",
                    "content": [{ "type": "text", "text": text }],
                }),
            );
    }

    pub(super) fn append_assistant_text(&mut self, session: &str, id: &str, suffix: &str) {
        let Some(message) = self.messages.get_mut(session).and_then(|items| {
            items
                .iter_mut()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
        }) else {
            return;
        };
        if let Some(part) = message
            .get_mut("content")
            .and_then(|content| content.as_array_mut())
            .and_then(|parts| {
                parts
                    .iter_mut()
                    .find(|part| part.get("type").and_then(Value::as_str) == Some("text"))
            })
        {
            let current = part.get("text").and_then(Value::as_str).unwrap_or("");
            let next = format!("{current}{suffix}");
            part["text"] = Value::String(next);
        }
    }

    pub(super) fn push_idle(&mut self, session: &str, outcome: &str) {
        self.next_message += 1;
        let id = format!("msg_idle_{}", self.next_message);
        let created = self.tick();
        self.messages
            .entry(session.to_string())
            .or_default()
            .insert(
                0,
                json!({
                    "id": id,
                    "type": "idle",
                    "time": { "created": created },
                    "outcome": outcome,
                }),
            );
    }

    pub(super) fn deliver(&mut self, session: &str, id: &str) -> bool {
        let Some(items) = self.inbox.get_mut(session) else {
            return false;
        };
        let Some(index) = items.iter().position(|(item_id, _, _)| item_id == id) else {
            return false;
        };
        let (id, text, _) = items.remove(index);
        self.push_user(session, &id, &text);
        self.active.insert(session.to_string());
        true
    }

    pub(super) fn add_permission(&mut self, session: &str, id: &str, action: &str) {
        self.permissions
            .entry(session.to_string())
            .or_default()
            .push((
                session.to_string(),
                id.to_string(),
                action.to_string(),
                Vec::new(),
            ));
    }

    pub(super) fn remove_permission(&mut self, session: &str, id: &str) {
        if let Some(items) = self.permissions.get_mut(session) {
            items.retain(|(_, item_id, _, _)| item_id != id);
        }
    }

    pub(super) fn inbox_texts(&self, session: &str) -> Vec<String> {
        self.inbox
            .get(session)
            .map(|items| items.iter().map(|(_, text, _)| text.clone()).collect())
            .unwrap_or_default()
    }

    pub(super) fn user_texts(&self, session: &str) -> Vec<String> {
        let mut messages: Vec<&Value> = self
            .messages
            .get(session)
            .map(|items| items.iter().collect())
            .unwrap_or_default();
        messages.sort_by_key(|message| {
            message
                .get("time")
                .and_then(|time| time.get("created"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        });
        messages
            .into_iter()
            .filter(|message| message.get("type").and_then(Value::as_str) == Some("user"))
            .filter_map(|message| message.get("text").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }
}

pub(super) struct FakeServer {
    url: String,
    state: Arc<Mutex<FakeState>>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl FakeServer {
    pub(super) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let state = Arc::new(Mutex::new(FakeState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => handle_connection(stream, &thread_state),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            state,
            stop,
            handle: Some(handle),
        }
    }

    pub(super) fn endpoint(&self) -> (String, String) {
        (self.url.clone(), "test".to_string())
    }

    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().expect("fake state")
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.url.trim_start_matches("http://"));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(super) struct EndpointReset {
    /// Held until after `Drop::drop` clears the endpoint, so the next test
    /// cannot install its server while this one is still resetting it.
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl EndpointReset {
    pub(super) fn install(server: &FakeServer) -> Self {
        let lock = FAKE_SERVER_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        plugin_runtime::set_test_endpoint(Some(server.endpoint()));
        Self { _lock: lock }
    }
}

impl Drop for EndpointReset {
    fn drop(&mut self) {
        plugin_runtime::set_test_endpoint(None);
    }
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String, Value)> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 1024];
    let header_end;
    loop {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(index) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = index + 4;
            break;
        }
    }
    let header = String::from_utf8_lossy(&data[..header_end]).to_string();
    let mut lines = header.lines();
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let length = lines
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while data.len() < header_end + length {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
    }
    let body = &data[header_end..data.len().min(header_end + length)];
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    };
    Some((method, target, value))
}

fn respond(stream: &mut TcpStream, status: u16, body: Option<Value>) {
    let body_text = body.map(|value| value.to_string()).unwrap_or_default();
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_text}",
        body_text.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn handle_connection(mut stream: TcpStream, state: &Arc<Mutex<FakeState>>) {
    let Some((method, target, body)) = read_request(&mut stream) else {
        return;
    };
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let mut state = state.lock().expect("fake state");
    match (method.as_str(), segments.as_slice()) {
        ("POST", ["api", "session"]) => {
            let id = state.create_session(body.get("parentID").and_then(Value::as_str));
            respond(
                &mut stream,
                200,
                Some(json!({ "data": { "id": id, "parentID": Value::Null } })),
            );
        }
        ("GET", ["api", "session", "active"]) => {
            let data: serde_json::Map<String, Value> = state
                .active
                .iter()
                .map(|id| (id.clone(), json!({ "type": "running" })))
                .collect();
            respond(
                &mut stream,
                200,
                Some(json!({ "data": Value::Object(data) })),
            );
        }
        ("GET", ["api", "session"]) if query.contains("parentID=") => {
            let parent = query
                .split('&')
                .find_map(|part| part.strip_prefix("parentID="))
                .unwrap_or("");
            let children: Vec<Value> = state
                .children
                .get(parent)
                .map(|ids| ids.iter().map(|id| json!({ "id": id })).collect())
                .unwrap_or_default();
            respond(&mut stream, 200, Some(json!({ "data": children })));
        }
        ("GET", ["api", "session", id]) => {
            if state.sessions.contains(*id) {
                respond(
                    &mut stream,
                    200,
                    Some(json!({ "data": { "id": id, "parentID": Value::Null } })),
                );
            } else {
                respond(&mut stream, 404, Some(json!({ "error": "not found" })));
            }
        }
        ("GET", ["api", "session", id, "message"]) => {
            let messages = state.messages.get(*id).cloned().unwrap_or_default();
            respond(&mut stream, 200, Some(json!({ "data": messages })));
        }
        ("GET", ["api", "session", id, "inbox"]) => {
            let items: Vec<Value> = state
                .inbox
                .get(*id)
                .map(|items| {
                    items
                        .iter()
                        .map(|(item_id, text, delivery)| {
                            json!({
                                "id": item_id,
                                "sessionID": id,
                                "type": "user",
                                "time": { "created": 0 },
                                "payload": { "text": text },
                                "delivery": delivery,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            respond(&mut stream, 200, Some(json!({ "data": items })));
        }
        ("POST", ["api", "session", id, "prompt"]) => {
            let text = body
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let delivery = body
                .get("delivery")
                .and_then(Value::as_str)
                .unwrap_or("steer")
                .to_string();
            let resume = body.get("resume").and_then(Value::as_bool) != Some(false);
            state.next_message += 1;
            let item_id = format!("msg_in_{}", state.next_message);
            state.inbox.entry(id.to_string()).or_default().push((
                item_id.clone(),
                text.clone(),
                delivery.clone(),
            ));
            state.prompt_texts.push(text);
            // v2.7.0: resume (default) rings the doorbell; an idle drain
            // promotes steers first, otherwise the oldest queued prompt.
            if resume && !state.active.contains(*id) {
                let delivered = state.inbox.get_mut(*id).and_then(|items| {
                    let index = items
                        .iter()
                        .position(|(_, _, delivery)| delivery == "steer")
                        .or_else(|| (!items.is_empty()).then_some(0))?;
                    Some(items.remove(index))
                });
                if let Some((pending_id, pending_text, _)) = delivered {
                    state.push_user(id, &pending_id, &pending_text);
                    state.active.insert(id.to_string());
                }
            }
            respond(
                &mut stream,
                200,
                Some(json!({
                    "data": {
                        "id": item_id,
                        "sessionID": id,
                        "type": "user",
                        "time": { "created": 0 },
                        "payload": { "text": "" },
                        "delivery": delivery,
                    }
                })),
            );
        }
        ("DELETE", ["api", "session", id, "inbox", item]) => {
            if let Some(items) = state.inbox.get_mut(*id)
                && let Some(index) = items
                    .iter()
                    .position(|(item_id, _, _)| item_id.as_str() == *item)
            {
                items.remove(index);
                state.cancelled_inbox.push(item.to_string());
            }
            respond(&mut stream, 204, None);
        }
        ("PATCH", ["api", "session", id, "inbox", item]) => {
            let _steer = body.get("delivery").and_then(Value::as_str) == Some("steer");
            let mut delivered = false;
            if let Some(items) = state.inbox.get_mut(*id)
                && let Some(entry) = items
                    .iter_mut()
                    .find(|(item_id, _, _)| item_id.as_str() == *item)
            {
                entry.2 = "steer".to_string();
                delivered = true;
            }
            if delivered {
                state.deliver(id, item);
                respond(&mut stream, 204, None);
            } else {
                respond(&mut stream, 409, Some(json!({ "error": "unavailable" })));
            }
        }
        ("GET", ["api", "session", id, "permission"]) => {
            let requests: Vec<Value> = state
                .permissions
                .get(*id)
                .map(|items| {
                    items
                        .iter()
                        .map(|(session_id, request_id, action, resources)| {
                            json!({
                                "id": request_id,
                                "sessionID": session_id,
                                "action": action,
                                "resources": resources,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            respond(&mut stream, 200, Some(json!({ "data": requests })));
        }
        ("POST", ["api", "session", id, "permission", request, "reply"]) => {
            let decision = body
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or("once")
                .to_string();
            let mut found = false;
            if let Some(items) = state.permissions.get_mut(*id)
                && let Some(index) = items
                    .iter()
                    .position(|(_, item_id, _, _)| item_id.as_str() == *request)
            {
                items.remove(index);
                found = true;
            }
            if found {
                state
                    .replied
                    .push((id.to_string(), request.to_string(), decision));
                respond(&mut stream, 204, None);
            } else {
                respond(
                    &mut stream,
                    404,
                    Some(json!({ "error": "permission not found" })),
                );
            }
        }
        ("POST", ["api", "session", id, "interrupt"]) => {
            state.interrupted.push(id.to_string());
            let was_active = state.active.remove(*id);
            if was_active {
                state.push_idle(id, "interrupted");
            }
            respond(&mut stream, 200, Some(json!({ "interrupted": was_active })));
        }
        ("GET", ["api", "model"]) => {
            respond(
                &mut stream,
                200,
                Some(json!({
                    "data": [{
                        "providerID": "opencode",
                        "id": "fake",
                        "name": "Fake",
                        "type": "chat",
                        "enabled": true,
                        "capabilities": { "tools": true },
                        "cost": { "input": 0 },
                    }]
                })),
            );
        }
        _ => respond(&mut stream, 404, Some(json!({ "error": "unsupported" }))),
    }
}

pub(super) fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    condition()
}

pub(super) fn poll_until(
    state: &mut AssistantState,
    mut condition: impl FnMut(&AssistantState) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        state.poll();
        if condition(state) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    state.poll();
    condition(state)
}

pub(super) fn opencode_state() -> AssistantState {
    AssistantState {
        active: BackendKind::OpenCode,
        history_loaded: true,
        attach_started: true,
        ..AssistantState::default()
    }
}

pub(super) fn send_prompt(state: &mut AssistantState, text: &str) {
    state.input = text.to_string();
    state.send_via(BackendKind::OpenCode, Locale::parse("en"));
}
