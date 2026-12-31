use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::editor::plugin_runtime::{self, ProjectScope};

use super::super::persistence::{self, PersistedSession};
use super::super::{AssistantPermission, ChatMessage, MAX_MESSAGES, Role, parse_reply};

/// Server-side conversation reused across turns.
#[derive(Debug, Clone)]
pub(crate) struct ChatSession {
    pub(crate) id: String,
    pub(crate) agent: String,
    pub(crate) model: String,
}

/// Reuses the session while the agent and model stay the same.
///
/// A new session is created otherwise: switching model mid-conversation would
/// need `POST /api/session/{id}/model`, which is not part of the documented
/// flow yet (gap reported, context is lost instead of silently misconfigured).
///
/// A cancelled turn never publishes a session: the cancel flag is checked again
/// while the slot is locked, so the store cannot happen after `cancel()` cleared
/// it (the id may still receive the worker's interrupt).
#[cfg(test)]
pub(crate) fn acquire_session(
    slot: &Mutex<Option<ChatSession>>,
    cancel: &AtomicBool,
    agent: &str,
    provider: &str,
    model_id: &str,
    model_ref: &str,
) -> Result<ChatSession, String> {
    acquire_session_with_project(
        slot, cancel, agent, provider, model_id, model_ref, None, None,
    )
}

pub(crate) fn acquire_session_with_project(
    slot: &Mutex<Option<ChatSession>>,
    cancel: &AtomicBool,
    agent: &str,
    provider: &str,
    model_id: &str,
    model_ref: &str,
    project_key: Option<&str>,
    workspace: Option<std::path::PathBuf>,
) -> Result<ChatSession, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Chat cancelled".to_string());
    }
    let existing = slot.lock().expect("assistant session").clone();
    if let Some(existing) = existing
        && session_matches(&existing, agent, model_ref)
    {
        return Ok(existing);
    }

    let workspace = workspace.unwrap_or_else(plugin_runtime::assistant_workspace_dir);
    let mut payload = json!({
        "location": { "directory": workspace.to_string_lossy() },
        "agent": agent,
        "model": { "providerID": provider, "id": model_id },
    });
    if let Some(key) = project_key {
        payload["metadata"] = json!({ "raiProject": key });
    }
    let response = plugin_runtime::assistant_api("/api/session", "POST", Some(payload))?;
    let id = response
        .get("data")
        .and_then(|data| data.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| "Failed to create assistant session".to_string())?
        .to_string();
    let session = ChatSession {
        id,
        agent: agent.to_string(),
        model: model_ref.to_string(),
    };
    let mut slot = slot.lock().expect("assistant session");
    if cancel.load(Ordering::Relaxed) {
        return Err("Chat cancelled".to_string());
    }
    *slot = Some(session.clone());
    Ok(session)
}

/// A stored session is only reusable for the same agent and model.
pub(crate) fn session_matches(session: &ChatSession, agent: &str, model_ref: &str) -> bool {
    session.agent == agent && session.model == model_ref
}

pub(crate) fn safe_session_id(id: &str) -> bool {
    let mut chars = id.chars();
    let leading_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    leading_ok
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Whether a session id still exists as a root session on the server.
pub(crate) fn session_info_valid(response: &Value, expected_id: &str) -> bool {
    let Some(data) = response.get("data") else {
        return false;
    };
    data.get("id").and_then(Value::as_str) == Some(expected_id)
        && data.get("parentID").is_none_or(Value::is_null)
}

pub(crate) fn session_exists_valid(session: &ChatSession) -> bool {
    if !safe_session_id(&session.id) {
        return false;
    }
    let Ok(response) =
        plugin_runtime::assistant_api(&format!("/api/session/{}", session.id), "GET", None)
    else {
        return false;
    };
    session_info_valid(&response, &session.id)
}

/// Best-effort interrupt; failures are ignored because the turn is ending.
pub(crate) fn interrupt_session(session_id: &str) {
    if !safe_session_id(session_id) {
        return;
    }
    let _ = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/interrupt"),
        "POST",
        Some(json!({})),
    );
}

/// Interrupts a session and every descendant subagent session, deepest
/// first, so nothing keeps acting after its project is no longer open.
pub(crate) fn interrupt_session_tree(root: &str) {
    if !safe_session_id(root) {
        return;
    }
    let mut descendants = Vec::new();
    let mut queue = VecDeque::from([root.to_string()]);
    let mut seen = HashSet::from([root.to_string()]);
    while let Some(id) = queue.pop_front() {
        if seen.len() >= 500 {
            break;
        }
        for child in list_child_session_ids(&id) {
            if safe_session_id(&child) && seen.insert(child.clone()) {
                descendants.push(child.clone());
                queue.push_back(child);
            }
        }
    }
    interrupt_session(root);
    for child in descendants.iter().rev() {
        interrupt_session(child);
    }
}

/// Suspends every other saved project's main session and subagents. Their
/// persisted references stay on disk so reopening that project reattaches it.
pub(crate) fn suspend_other_projects(current_key: &str) {
    let directory = persistence::conversations_dir();
    for (key, record) in persistence::read_all_valid(&directory) {
        if key == current_key {
            continue;
        }
        interrupt_session_tree(&record.session_id);
    }
}

/// Main session plus all descendant subagent session ids (bounded BFS).
pub(crate) fn session_tree_ids(root: &str) -> Vec<String> {
    let mut ids = vec![root.to_string()];
    let mut queue = VecDeque::from([root.to_string()]);
    let mut seen = HashSet::from([root.to_string()]);
    while let Some(id) = queue.pop_front() {
        if seen.len() >= 500 {
            break;
        }
        for child in list_child_session_ids(&id) {
            if safe_session_id(&child) && seen.insert(child.clone()) {
                ids.push(child.clone());
                queue.push_back(child);
            }
        }
    }
    ids
}

/// Sessions whose agent is running right now in the server process.
pub(crate) fn active_session_ids() -> Result<HashSet<String>, String> {
    let response = plugin_runtime::assistant_api("/api/session/active", "GET", None)?;
    Ok(parse_active_session_ids(&response))
}

pub(crate) fn parse_active_session_ids(response: &Value) -> HashSet<String> {
    response
        .get("data")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

pub(crate) fn list_session_inbox(session_id: &str) -> Result<Vec<String>, String> {
    let response =
        plugin_runtime::assistant_api(&format!("/api/session/{session_id}/inbox"), "GET", None)?;
    Ok(parse_inbox_ids(&response))
}

pub(crate) fn parse_inbox_ids(response: &Value) -> Vec<String> {
    response
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn delete_inbox_item(session_id: &str, inbox_id: &str) -> Result<(), String> {
    if !safe_session_id(session_id) || !safe_session_id(inbox_id) {
        return Err("Invalid message id".to_string());
    }
    plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/inbox/{inbox_id}"),
        "DELETE",
        None,
    )
    .map(|_| ())
}

pub(crate) fn promote_inbox_item(session_id: &str, inbox_id: &str) -> Result<(), String> {
    if !safe_session_id(session_id) || !safe_session_id(inbox_id) {
        return Err("Invalid message id".to_string());
    }
    plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/inbox/{inbox_id}"),
        "PATCH",
        Some(json!({ "delivery": "steer" })),
    )
    .map(|_| ())
}

/// Cancels every inbox item still waiting in a session (new chat / switch /
/// editor exit). Missing session or inbox items are ignored.
pub(crate) fn cancel_all_session_inbox(session_id: &str) {
    let Ok(ids) = list_session_inbox(session_id) else {
        return;
    };
    for id in ids {
        let _ = delete_inbox_item(session_id, &id);
    }
}

fn user_message_text(message: &Value) -> String {
    if let Some(text) = message.get("text").and_then(Value::as_str) {
        return text.to_string();
    }
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

/// Rebuilds the visible chat bubbles from the server message list.
pub(crate) fn history_from_messages(messages: &[Value]) -> Vec<ChatMessage> {
    let mut history = Vec::new();
    for message in chronological_all(messages) {
        match message.get("type").and_then(Value::as_str).unwrap_or("") {
            "user" => {
                let text = user_message_text(message);
                let trimmed = text.trim();
                if trimmed.is_empty() || trimmed.starts_with("<background-result") {
                    continue;
                }
                history.push(ChatMessage {
                    role: Role::User,
                    text,
                    streaming: false,
                    delivery: super::super::MessageDelivery::Received,
                    local_id: None,
                    server_message_id: message_id(message).map(str::to_string),
                });
            }
            "assistant" => {
                let raw = message_text(message);
                if raw.trim().is_empty() {
                    continue;
                }
                let (display, _) = parse_reply(&raw);
                if display.trim().is_empty() {
                    continue;
                }
                history.push(ChatMessage {
                    role: Role::Assistant,
                    text: display,
                    streaming: false,
                    delivery: super::super::MessageDelivery::Received,
                    local_id: None,
                    server_message_id: message_id(message).map(str::to_string),
                });
            }
            _ => {}
        }
    }
    let excess = history.len().saturating_sub(MAX_MESSAGES);
    if excess > 0 {
        history.drain(..excess);
    }
    history
}

pub(crate) fn list_session_messages(session_id: &str) -> Result<Vec<Value>, String> {
    // The endpoint pages at 50 by default; a long tool-heavy turn can exceed
    // that and hide the newest reply behind the page boundary.
    let response = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/message?limit=200"),
        "GET",
        None,
    )?;
    Ok(response
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

pub(crate) fn list_child_session_ids(parent_id: &str) -> Vec<String> {
    plugin_runtime::assistant_api(
        &format!("/api/session?parentID={parent_id}&limit=200"),
        "GET",
        None,
    )
    .ok()
    .map(|response| parse_child_session_ids(&response))
    .unwrap_or_default()
}

pub(crate) fn parse_child_session_ids(response: &Value) -> Vec<String> {
    response
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn list_session_permissions(
    session_id: &str,
) -> Result<Vec<AssistantPermission>, String> {
    let response = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/permission"),
        "GET",
        None,
    )?;
    Ok(parse_permissions(&response))
}

pub(crate) fn parse_permissions(response: &Value) -> Vec<AssistantPermission> {
    response
        .get("data")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let request_id = entry.get("id").and_then(Value::as_str)?;
                    let session_id = entry.get("sessionID").and_then(Value::as_str)?;
                    let action = entry
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("tool");
                    let resources = entry
                        .get("resources")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(AssistantPermission {
                        session_id: session_id.to_string(),
                        request_id: request_id.to_string(),
                        action: action.to_string(),
                        resources,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Pending permission requests across the main session and all subagents,
/// keyed by `session_id:request_id`.
pub(crate) fn list_tree_permissions(root: &str) -> Vec<AssistantPermission> {
    let mut all = Vec::new();
    for session in session_tree_ids(root) {
        if let Ok(requests) = list_session_permissions(&session) {
            all.extend(requests);
        }
    }
    all
}

pub(crate) fn is_assistant(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("assistant")
}

pub(crate) fn is_user(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("user")
}

pub(crate) fn message_id(message: &Value) -> Option<&str> {
    message.get("id").and_then(Value::as_str)
}

pub(crate) fn message_sort_key(message: &Value) -> (i64, &str) {
    let created = message
        .get("time")
        .and_then(|time| time.get("created"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let id = message.get("id").and_then(Value::as_str).unwrap_or("");
    (created, id)
}

/// All messages in chronological order. The server returns the list NEWEST
/// FIRST (verified live), so streaming and completion checks must sort by
/// `time.created` (id tiebreak) instead of trusting wire order.
pub(crate) fn chronological_all(messages: &[Value]) -> Vec<&Value> {
    let mut all: Vec<&Value> = messages.iter().collect();
    all.sort_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)));
    all
}

/// Assistant messages in chronological order.
pub(crate) fn chronological_assistant(messages: &[Value]) -> Vec<&Value> {
    let mut assistant: Vec<&Value> = messages.iter().filter(|m| is_assistant(m)).collect();
    assistant.sort_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)));
    assistant
}

/// Latest server `idle` message, the authoritative end-of-run marker.
pub(crate) fn latest_idle(messages: &[Value]) -> Option<&Value> {
    messages
        .iter()
        .filter(|message| message.get("type").and_then(Value::as_str) == Some("idle"))
        .max_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)))
}

/// Whether an `idle` marker was produced by interrupting the session.
pub(crate) fn idle_is_interrupted(message: &Value) -> bool {
    message.get("outcome").and_then(Value::as_str) == Some("interrupted")
}

/// An idle older than the latest user prompt belongs to a previous turn
/// (e.g. the interrupt marker of a stopped run caught after the next prompt
/// was already posted) and must not end the current one.
pub(crate) fn idle_precedes_latest_user(messages: &[Value], idle: &Value) -> bool {
    let latest_user = messages
        .iter()
        .filter(|message| is_user(message))
        .map(message_sort_key)
        .max();
    latest_user.is_some_and(|user| message_sort_key(idle) < user)
}

/// Maps an `idle` marker outcome to the backend result.
pub(crate) fn idle_result(message: &Value) -> Result<(), String> {
    match message.get("outcome").and_then(Value::as_str) {
        Some("failed") => Err(message
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| "The assistant reported an error".to_string())),
        Some("interrupted") => Err("Chat cancelled".to_string()),
        _ => Ok(()),
    }
}

/// Concatenated text parts of one message.
pub(crate) fn message_text(message: &Value) -> String {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

pub(crate) fn message_has_pending_tools(message: &Value) -> bool {
    message
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts.iter().any(|part| {
                part.get("type").and_then(Value::as_str) == Some("tool")
                    && matches!(
                        part.get("state")
                            .and_then(|state| state.get("status"))
                            .and_then(Value::as_str),
                        Some("pending" | "running")
                    )
            })
        })
}

/// Only a genuinely final finish closes the turn, and only once no tool
/// is still open. `tool-calls` means more steps are coming (never final),
/// even when every tool part already completed.
pub(crate) fn turn_finished(message: &Value) -> bool {
    let finish = message
        .get("finish")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    matches!(finish, "stop" | "length" | "error") && !message_has_pending_tools(message)
}

/// Finalizes a reply when the reply stopped growing.
const STABILITY_MS: u64 = 45_000;

/// Timer fallback is only valid once the server reports the session inactive
/// and the last assistant message is completed; never while still active or
/// mid-stream.
pub(crate) fn stability_fallback_due(
    active_now: Option<bool>,
    last_assistant: Option<&Value>,
    elapsed: std::time::Duration,
) -> bool {
    active_now == Some(false)
        && elapsed > std::time::Duration::from_millis(STABILITY_MS)
        && last_assistant
            .is_some_and(|message| message_completed(message) && turn_finished(message))
}

/// Whether the server marked this assistant message as fully completed.
pub(crate) fn message_completed(message: &Value) -> bool {
    message
        .get("time")
        .and_then(|time| time.get("completed"))
        .and_then(Value::as_f64)
        .is_some()
}

pub(crate) fn finish_error(message: &Value) -> Option<String> {
    if message.get("finish").and_then(Value::as_str) != Some("error") {
        return None;
    }
    message
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| Some("The assistant reported an error".to_string()))
}

pub(crate) fn seed_existing_messages(
    messages: &[Value],
    emitted_text: &mut HashMap<String, usize>,
    reported_idle: &mut Option<String>,
) {
    emitted_text.clear();
    for message in chronological_all(messages) {
        if is_assistant(message)
            && let Some(id) = message.get("id").and_then(Value::as_str)
        {
            emitted_text.insert(id.to_string(), message_text(message).len());
        }
    }
    *reported_idle = latest_idle(messages)
        .and_then(|idle| idle.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);
}

/// Resolves the user's selected model, or the first free one.
pub(crate) fn resolve_model() -> Result<(String, String, String), String> {
    let models = plugin_runtime::list_models().unwrap_or_default();
    let reference = plugin_runtime::assistant_selected_model()
        .filter(|reference| {
            models.is_empty()
                || models.iter().any(|model| {
                    model.get("ref").and_then(Value::as_str) == Some(reference.as_str())
                })
        })
        .or_else(|| {
            models
                .iter()
                .find(|model| model.get("free").and_then(Value::as_bool) == Some(true))
                .and_then(|model| model.get("ref").and_then(Value::as_str))
                .map(str::to_string)
        })
        .ok_or_else(|| {
            "No assistant model available. Connect OpenCode Go or try later.".to_string()
        })?;
    let (provider, id) = reference
        .split_once('/')
        .ok_or_else(|| format!("Invalid model reference: {reference}"))?;
    Ok((provider.to_string(), id.to_string(), reference))
}

pub(crate) fn permission_key(request: &AssistantPermission) -> String {
    format!("{}:{}", request.session_id, request.request_id)
}

pub(crate) fn split_permission_key(key: &str) -> Option<(String, String)> {
    let (session_id, request_id) = key.split_once(':')?;
    Some((session_id.to_string(), request_id.to_string()))
}

/// Client-generated message id: the prompt endpoint returns the same id and
/// a delivered message keeps it, so receipt can be matched without guessing.
pub(crate) fn new_prompt_id(local_id: u64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("msg_rai_{:x}_{nanos:x}_{local_id}", std::process::id())
}

pub(crate) fn make_session_record(
    scope: &ProjectScope,
    chat: &ChatSession,
) -> Option<PersistedSession> {
    PersistedSession::new(scope, &chat.id, &chat.agent, &chat.model)
}
