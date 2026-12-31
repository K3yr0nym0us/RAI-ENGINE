//! Regression tests against a fake OpenCode server (real HTTP over localhost).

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

#[derive(Default)]
struct FakeState {
    next_session: u32,
    next_message: u32,
    sessions: HashSet<String>,
    messages: HashMap<String, Vec<Value>>,
    inbox: HashMap<String, Vec<(String, String, String)>>, // id, text, delivery
    active: HashSet<String>,
    children: HashMap<String, Vec<String>>,
    permissions: HashMap<String, Vec<(String, String, String, Vec<String>)>>, // session, id, action, resources
    interrupted: Vec<String>,
    cancelled_inbox: Vec<String>,
    replied: Vec<(String, String, String)>,
    prompt_texts: Vec<String>,
    clock: i64,
}

impl FakeState {
    fn tick(&mut self) -> i64 {
        self.clock += 1;
        self.clock
    }

    fn create_session(&mut self, parent: Option<&str>) -> String {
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

    fn push_user(&mut self, session: &str, id: &str, text: &str) {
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

    fn push_assistant(&mut self, session: &str, id: &str, text: &str) {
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

    fn push_idle(&mut self, session: &str, outcome: &str) {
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

    fn deliver(&mut self, session: &str, id: &str) -> bool {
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

    fn add_permission(&mut self, session: &str, id: &str, action: &str) {
        self.permissions
            .entry(session.to_string())
            .or_default()
            .push((
                id.to_string(),
                id.to_string(),
                action.to_string(),
                Vec::new(),
            ));
    }

    fn remove_permission(&mut self, session: &str, id: &str) {
        if let Some(items) = self.permissions.get_mut(session) {
            items.retain(|(_, item_id, _, _)| item_id != id);
        }
    }

    fn inbox_texts(&self, session: &str) -> Vec<String> {
        self.inbox
            .get(session)
            .map(|items| items.iter().map(|(_, text, _)| text.clone()).collect())
            .unwrap_or_default()
    }

    fn user_texts(&self, session: &str) -> Vec<String> {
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

struct FakeServer {
    url: String,
    state: Arc<Mutex<FakeState>>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl FakeServer {
    fn start() -> Self {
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

    fn endpoint(&self) -> (String, String) {
        (self.url.clone(), "test".to_string())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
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

struct EndpointReset;

impl EndpointReset {
    fn install(server: &FakeServer) -> (Self, std::sync::MutexGuard<'static, ()>) {
        let lock = FAKE_SERVER_LOCK.lock().expect("fake server lock");
        plugin_runtime::set_test_endpoint(Some(server.endpoint()));
        (Self, lock)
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
            state.next_message += 1;
            let item_id = format!("msg_in_{}", state.next_message);
            state.inbox.entry(id.to_string()).or_default().push((
                item_id.clone(),
                text.clone(),
                delivery.clone(),
            ));
            state.prompt_texts.push(text);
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

fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    condition()
}

fn poll_until(
    state: &mut AssistantState,
    mut condition: impl FnMut(&AssistantState) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(6);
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

fn opencode_state() -> AssistantState {
    let mut state = AssistantState::default();
    state.active = BackendKind::OpenCode;
    state.history_loaded = true;
    state.attach_started = true;
    state
}

fn send_prompt(state: &mut AssistantState, text: &str) {
    state.input = text.to_string();
    state.send_via(BackendKind::OpenCode, Locale::parse("en"));
}

#[test]
fn background_answer_arrives_without_a_new_prompt_and_status_follows_server() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "first");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    {
        let mut fake = server.state();
        fake.deliver("ses_1", "msg_in_1");
        fake.push_assistant("ses_1", "msg_a1", "early answer");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text.contains("early answer"))
    }));
    assert!(poll_until(&mut state, |state| {
        matches!(state.status, ChatStatus::Streaming | ChatStatus::Loading)
    }));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    let before = state.messages.len();

    // Subagent report wakes the main session while the UI is idle.
    {
        let mut fake = server.state();
        fake.push_user(
            "ses_1",
            "msg_bg_user",
            "<background-result kind=\"subagent\">done</background-result>",
        );
        fake.push_assistant("ses_1", "msg_bg", "late background answer");
        fake.active.insert("ses_1".to_string());
    }
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text.contains("late background answer"))
    }));
    assert!(state.messages.len() >= before + 1);
    assert!(poll_until(&mut state, |state| state.status.is_busy()));
    {
        let mut fake = server.state();
        fake.active.remove("ses_1");
        fake.push_idle("ses_1", "succeeded");
    }
    assert!(poll_until(&mut state, |state| state.status == ChatStatus::Idle));
    assert_eq!(
        state.opencode.current_session().map(|session| session.id),
        Some("ses_1".to_string())
    );
}

#[test]
fn stop_interrupts_only_main_and_keeps_working_subagent_permissions() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "build");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    {
        let mut fake = server.state();
        fake.deliver("ses_1", "msg_in_1");
        let child = fake.create_session(Some("ses_1"));
        fake.active.insert(child);
        fake.add_permission("ses_1", "per_main", "rai_engine_screenshot");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .permission_requests
            .iter()
            .any(|request| request.request_id == "per_main")
    }));
    assert!(wait_until(|| !server.state().children.is_empty()));
    let child = server
        .state()
        .children
        .get("ses_1")
        .and_then(|children| children.first())
        .cloned()
        .expect("child session");
    {
        let mut fake = server.state();
        fake.add_permission(&child, "per_child", "rai_engine_agent_camera");
    }
    assert!(poll_until(&mut state, |state| {
        state
            .permission_requests
            .iter()
            .any(|request| request.request_id == "per_child")
    }));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    let fake = server.state();
    assert!(!fake.interrupted.contains(&child));
    assert!(fake.active.contains(&child));
    drop(fake);
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.len() == 1
            && state.permission_requests[0].request_id == "per_child"
    }));
    assert!(state.permission_error.is_none());

    // Replying to the subagent card targets the child session and removes it
    // after the server reports the request resolved.
    plugin_runtime::reply_permission(&child, "per_child", "once").expect("reply ok");
    assert!(poll_until(&mut state, |state| state
        .permission_requests
        .is_empty()));
    assert!(state.permission_error.is_none());
    let replied = server.state().replied.clone();
    assert!(replied.contains(&(child.clone(), "per_child".to_string(), "once".to_string())));
    assert!(replied.contains(&(
        "ses_1".to_string(),
        "per_main".to_string(),
        "reject".to_string()
    )));
}

#[test]
fn stale_permission_disappears_without_stuck_error() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "camera");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    server.state().deliver("ses_1", "msg_in_1");
    server.state().active.insert("ses_1".to_string());
    server
        .state()
        .add_permission("ses_1", "per_gone", "rai_engine_agent_camera");
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.len() == 1
    }));
    state.finish_permission_reply("per_gone", Some("Permission reply failed".to_string()));
    assert!(state.permission_error.is_some());

    // The server dropped the request meanwhile: the card and its error clear.
    server.state().remove_permission("ses_1", "per_gone");
    assert!(poll_until(&mut state, |state| {
        state.permission_requests.is_empty() && state.permission_error.is_none()
    }));
    assert!(state.permission_error_request.is_none());

    // A reply for a vanished request is treated as resolved, not an error.
    assert!(plugin_runtime::reply_permission("ses_1", "per_missing", "once").is_ok());
}

#[test]
fn pending_messages_track_server_receipt_and_cancel_without_losing_order() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    server.state().deliver("ses_1", "msg_in_1");
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "one" && m.delivery == MessageDelivery::Received)
    }));

    send_prompt(&mut state, "two");
    send_prompt(&mut state, "three");
    send_prompt(&mut state, "four");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 3));
    assert_eq!(
        server
            .state()
            .prompt_texts
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["one", "two", "three", "four"]
    );
    let pending: Vec<&str> = state
        .messages
        .iter()
        .filter(|m| m.delivery == MessageDelivery::Pending)
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(pending, ["two", "three", "four"]);
    let three_local = state
        .messages
        .iter()
        .find(|m| m.text == "three")
        .and_then(|m| m.local_id)
        .expect("local id");

    // Deliver "two": only that bubble becomes Received.
    assert!(server.state().deliver("ses_1", "msg_in_2"));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "two" && m.delivery == MessageDelivery::Received)
    }));
    assert!(
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Pending)
    );

    // Cancel "three" while still in the server inbox.
    state.cancel_pending_message(three_local);
    assert!(poll_until(&mut state, |state| {
        !state.messages.iter().any(|m| m.text == "three")
    }));
    assert!(wait_until(|| server
        .state()
        .cancelled_inbox
        .contains(&"msg_in_3".to_string())));
    assert!(
        !server
            .state()
            .inbox_texts("ses_1")
            .iter()
            .any(|t| t == "three")
    );
    assert!(
        !server
            .state()
            .user_texts("ses_1")
            .iter()
            .any(|t| t == "three")
    );

    // Already received messages cannot be cancelled anymore.
    let one_local = state
        .messages
        .iter()
        .find(|m| m.text == "one")
        .and_then(|m| m.local_id)
        .expect("one local id");
    state.cancel_pending_message(one_local);
    assert!(server.state().deliver("ses_1", "msg_in_4"));
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "four" && m.delivery == MessageDelivery::Received)
    }));
    assert!(state.messages.iter().any(|m| m.text == "one"));
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two", "four"]);
}

#[test]
fn stop_keeps_queued_messages_and_delivers_them_in_order() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    server.state().deliver("ses_1", "msg_in_1");
    send_prompt(&mut state, "two");
    send_prompt(&mut state, "three");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 2));

    state.cancel();
    assert!(wait_until(|| server
        .state()
        .interrupted
        .contains(&"ses_1".to_string())));
    // Pending item is promoted (steer) to wake the stopped session; only the
    // oldest order item is delivered.
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "two" && m.delivery == MessageDelivery::Received)
    }));
    assert!(
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Pending)
    );
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two"]);

    // Finish "two": the next queued item is promoted in order.
    server.state().push_assistant("ses_1", "msg_a2", "done two");
    server.state().active.remove("ses_1");
    server.state().push_idle("ses_1", "succeeded");
    assert!(poll_until(&mut state, |state| {
        state
            .messages
            .iter()
            .any(|m| m.text == "three" && m.delivery == MessageDelivery::Received)
    }));
    assert_eq!(server.state().user_texts("ses_1"), ["one", "two", "three"]);
    assert!(server.state().interrupted.contains(&"ses_1".to_string()));
}

#[test]
fn cancelling_first_undelivered_message_clears_loading_state() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "hello");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    let local_id = state
        .messages
        .iter()
        .find(|message| message.text == "hello")
        .and_then(|message| message.local_id)
        .expect("local id");
    state.cancel_pending_message(local_id);
    assert!(poll_until(&mut state, |state| {
        state.messages.is_empty() && state.status == ChatStatus::Idle
    }));
    assert!(server.state().inbox_texts("ses_1").is_empty());
    assert!(server.state().user_texts("ses_1").is_empty());
    assert!(
        server
            .state()
            .cancelled_inbox
            .contains(&"msg_in_1".to_string())
    );
}

#[test]
fn new_chat_cancels_pending_server_inbox_and_starts_a_clean_session() {
    let server = FakeServer::start();
    let (_reset, _lock) = EndpointReset::install(&server);
    let mut state = opencode_state();
    send_prompt(&mut state, "one");
    assert!(wait_until(|| !server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    server.state().deliver("ses_1", "msg_in_1");
    send_prompt(&mut state, "pending");
    assert!(wait_until(|| server.state().inbox_texts("ses_1").len() == 1));

    state.new_chat();
    assert!(state.messages.is_empty());
    assert!(wait_until(|| server
        .state()
        .inbox_texts("ses_1")
        .is_empty()));
    assert!(
        !server
            .state()
            .user_texts("ses_1")
            .iter()
            .any(|t| t == "pending")
    );

    send_prompt(&mut state, "fresh");
    assert!(wait_until(|| server.state().inbox.contains_key("ses_2")));
    assert!(server.state().inbox_texts("ses_1").is_empty());
}
