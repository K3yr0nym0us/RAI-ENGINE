use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::editor::cli::Locale;
use crate::editor::diagnostics;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime::{self, ProjectScope};

use super::persistence::{self, PersistedSession};
use super::{
    AssistantBackend, AssistantEvent, AssistantPermission, ChatMessage, MAX_MESSAGES, Role,
    parse_reply,
};

const POLL_INTERVAL_MS: u64 = 800;
/// Poll cadence while the session is idle but may still receive background
/// subagent reports.
const IDLE_POLL_INTERVAL_MS: u64 = 2_000;
/// Finalizes a reply when the reply stopped growing.
const STABILITY_MS: u64 = 45_000;
/// Hard cap for one turn.
const MAX_TURN_MS: u64 = 240_000;
/// Granularity used to notice a cancellation while sleeping between polls.
const CANCEL_CHECK_MS: u64 = 100;

// ---------------------------------------------------------------------------
// Backend offline (fallback)
// ---------------------------------------------------------------------------

/// Offline placeholder backend: no model, only the local command catalog.
///
/// It streams its canned reply chunk by chunk so the UI exercises the same
/// loading/streaming/finished path the real backend uses.
#[derive(Default)]
pub(super) struct StubBackend {
    deltas: VecDeque<String>,
    events: VecDeque<AssistantEvent>,
    active: bool,
}

impl AssistantBackend for StubBackend {
    fn send(&mut self, _prompt: &str, locale: Locale) -> Result<(), String> {
        self.deltas.clear();
        self.events.clear();
        // Typed slash commands are not handled here (/models is intercepted by
        // the composer UI); the stub only answers with this offline note.
        // Model-proposed commands still arrive via parse_reply tags.
        let reply = if plugin_runtime::assistant_installed() {
            tr(locale, "OpenCode server is not running.").to_string()
        } else {
            tr(
                locale,
                "Install OpenCode on your system, then reopen the editor to use RAI-AGENT.",
            )
            .to_string()
        };
        self.deltas = reply.split_inclusive(' ').map(str::to_string).collect();
        self.active = true;
        Ok(())
    }

    fn poll(&mut self) -> Vec<AssistantEvent> {
        let mut events = Vec::new();
        if !self.active {
            return events;
        }
        events.extend(self.events.drain(..));
        for _ in 0..3 {
            let Some(delta) = self.deltas.pop_front() else {
                break;
            };
            events.push(AssistantEvent::Delta(delta));
        }
        if self.deltas.is_empty() {
            self.active = false;
            events.push(AssistantEvent::Finished(Ok(())));
        }
        events
    }

    fn cancel(&mut self) {
        self.deltas.clear();
        self.events.clear();
        self.active = false;
    }
}

// ---------------------------------------------------------------------------
// Backend OpenCode (servidor del plugin_runtime)
// ---------------------------------------------------------------------------

/// Server-side conversation reused across turns.
#[derive(Debug, Clone)]
pub(super) struct ChatSession {
    pub(super) id: String,
    pub(super) agent: String,
    pub(super) model: String,
}

/// Real chat over the OpenCode server.
///
/// Protocol (docs/ai + OpenAPI):
/// - `POST /api/session` `{ location, agent, model }` → `data.id`
/// - `POST /api/session/{id}/prompt` `{ text, delivery }` (returns once queued)
/// - `GET  /api/session/{id}/message?limit=200` → `data[]` (all types)
/// - `GET  /api/session/{id}/permission` → pending approvals
/// - `GET  /api/session?parentID={id}` → subagent child sessions
/// - `POST /api/session/{id}/interrupt` `{}`
///
/// One persistent worker per backend polls the session in the background and
/// accepts more user prompts at any time (`delivery: steer` reaches the agent
/// even mid-work). Completion comes from the server's `idle` message and its
/// outcome, not only from assistant `finish` flags. Polling also watches child
/// sessions so subagent permissions surface in the same approval card.
pub struct OpenCodeBackend {
    pub(super) events: Option<Receiver<AssistantEvent>>,
    pub(super) prompts: Option<Sender<String>>,
    pub(super) cancel: Arc<AtomicBool>,
    /// Current turn was cancelled: its events are discarded until `Finished`.
    /// The session itself is kept so the next prompt continues the conversation.
    pub(super) cancelled: bool,
    /// Clears the server-side conversation on the worker's next iteration
    /// (new chat) without interrupting or creating a new worker thread.
    pub(super) reset: Arc<AtomicBool>,
    pub(super) session: Arc<Mutex<Option<ChatSession>>>,
    pub(super) scope: Arc<Mutex<Option<ProjectScope>>>,
}

impl Default for OpenCodeBackend {
    fn default() -> Self {
        Self {
            events: None,
            prompts: None,
            cancel: Arc::new(AtomicBool::new(false)),
            cancelled: false,
            reset: Arc::new(AtomicBool::new(false)),
            session: Arc::new(Mutex::new(None)),
            scope: Arc::new(Mutex::new(None)),
        }
    }
}

impl OpenCodeBackend {
    pub(super) fn set_scope(&mut self, scope: ProjectScope) {
        *self.scope.lock().expect("assistant scope") = Some(scope);
    }

    pub(super) fn current_session(&self) -> Option<ChatSession> {
        self.session.lock().expect("assistant session").clone()
    }

    /// Starts a new conversation on the next prompt without killing the
    /// worker (the old session keeps its history on the server).
    pub(super) fn reset_session(&mut self) {
        self.reset.store(true, Ordering::Relaxed);
        *self.session.lock().expect("assistant session") = None;
    }

    /// Reattaches a persisted main session without sending a prompt. The
    /// worker restores its history and keeps polling so subagent reports and
    /// permissions still reach the reattached commander.
    pub(super) fn attach(&mut self, session: ChatSession, scope: ProjectScope) -> bool {
        if self.events.is_some() || self.prompts.is_some() {
            return false;
        }
        *self.scope.lock().expect("assistant scope") = Some(scope);
        *self.session.lock().expect("assistant session") = Some(session.clone());
        let (prompt_tx, prompt_rx) = std::sync::mpsc::channel();
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let reset = Arc::new(AtomicBool::new(false));
        self.cancel = Arc::clone(&cancel);
        self.reset = Arc::clone(&reset);
        self.cancelled = false;
        self.events = Some(receiver);
        self.prompts = Some(prompt_tx);
        let session_slot = Arc::clone(&self.session);
        let scope_slot = Arc::clone(&self.scope);
        let panic_sender = sender.clone();
        let start = WorkerStart {
            session: Some(session),
            prompt: None,
            emit_history: true,
        };
        let spawned = std::thread::Builder::new()
            .name("rai-assistant-chat".to_string())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    run_worker(
                        sender,
                        prompt_rx,
                        cancel,
                        reset,
                        session_slot,
                        scope_slot,
                        start,
                    );
                }));
                if result.is_err() {
                    diagnostics::breadcrumb("assistant", "worker panic caught");
                    let _ = panic_sender.send(AssistantEvent::Finished(Err(
                        "The assistant worker stopped unexpectedly; see the crash log.".to_string(),
                    )));
                }
            });
        match spawned {
            Ok(handle) => {
                drop(handle);
                true
            }
            Err(error) => {
                diagnostics::breadcrumb("assistant", format!("attach worker failed: {error}"));
                self.events = None;
                self.prompts = None;
                false
            }
        }
    }
}

impl AssistantBackend for OpenCodeBackend {
    fn send(&mut self, prompt: &str, _locale: Locale) -> Result<(), String> {
        diagnostics::breadcrumb(
            "assistant",
            format!("send prompt chars={}", prompt.chars().count()),
        );
        // A prompt sent right after Stop stays queued: the worker interrupts
        // the current turn first and then processes it on the same session.
        if let Some(prompts) = &self.prompts
            && prompts.send(prompt.to_string()).is_ok()
        {
            return Ok(());
        }
        // No live worker (first send, or it died): start a fresh one. The old
        // receiver is dropped so a dead channel never blocks sending again.
        self.prompts = None;
        self.events = None;
        let existing = self.current_session();
        let emit_history = existing.is_some();
        let (prompt_tx, prompt_rx) = std::sync::mpsc::channel();
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let reset = Arc::new(AtomicBool::new(false));
        self.cancel = Arc::clone(&cancel);
        self.reset = Arc::clone(&reset);
        self.cancelled = false;
        self.events = Some(receiver);
        self.prompts = Some(prompt_tx);
        let session = Arc::clone(&self.session);
        let scope = Arc::clone(&self.scope);
        let prompt = prompt.to_string();
        let panic_sender = sender.clone();
        let start = WorkerStart {
            session: existing,
            prompt: Some(prompt),
            emit_history,
        };
        let handle = std::thread::Builder::new()
            .name("rai-assistant-chat".to_string())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    run_worker(sender, prompt_rx, cancel, reset, session, scope, start);
                }));
                if result.is_err() {
                    diagnostics::breadcrumb("assistant", "worker panic caught");
                    let _ = panic_sender.send(AssistantEvent::Finished(Err(
                        "The assistant worker stopped unexpectedly; see the crash log.".to_string(),
                    )));
                }
            })
            .map_err(|error| format!("Could not start the assistant worker: {error}"))?;
        drop(handle);
        Ok(())
    }

    fn poll(&mut self) -> Vec<AssistantEvent> {
        let (raw, disconnected) = match self.events.as_ref() {
            Some(receiver) => {
                let mut raw = Vec::new();
                let mut disconnected = false;
                loop {
                    match receiver.try_recv() {
                        Ok(event) => raw.push(event),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                (raw, disconnected)
            }
            None => (Vec::new(), false),
        };
        if disconnected {
            self.events = None;
            self.prompts = None;
            self.cancelled = false;
            return Vec::new();
        }
        let mut events = Vec::new();
        for event in raw {
            let finished = matches!(event, AssistantEvent::Finished(_));
            // A cancelled turn may still emit deltas, permissions or its final
            // error: drop them until the worker's `Finished`.
            if self.cancelled {
                if finished {
                    self.cancelled = false;
                }
                continue;
            }
            events.push(event);
        }
        events
    }

    fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        // Stop only interrupts the main session's current turn: the worker
        // stays alive and the session slot (and its persisted handle) is kept
        // so the next prompt continues the same conversation. Only `new_chat`
        // discards the session.
        self.cancelled = true;
    }
}

fn send_finished(sender: &Sender<AssistantEvent>, result: Result<(), String>) -> bool {
    sender.send(AssistantEvent::Finished(result)).is_ok()
}

struct WorkerStart {
    session: Option<ChatSession>,
    prompt: Option<String>,
    emit_history: bool,
}

fn seed_existing_messages(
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

/// Persistent worker: stays alive across turns, steers new prompts into the
/// active run, polls messages/permissions, and reports completion on `idle`.
fn run_worker(
    sender: Sender<AssistantEvent>,
    prompt_rx: Receiver<String>,
    cancel: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    session: Arc<Mutex<Option<ChatSession>>>,
    scope_slot: Arc<Mutex<Option<ProjectScope>>>,
    start: WorkerStart,
) {
    let mut pending_prompt = start.prompt;
    let mut current: Option<ChatSession> = None;
    let mut emitted_text: HashMap<String, usize> = HashMap::new();
    let mut reported_idle: Option<String> = None;
    let mut seen_permissions: HashSet<String> = HashSet::new();
    let mut active_since: Option<Instant> = None;
    let mut last_growth = Instant::now();
    let mut last_message_mark: (usize, String) = (0, String::new());
    let mut suppress_next_idle = false;

    if let Some(initial) = start.session {
        let attached = if session_exists_valid(&initial) {
            list_session_messages(&initial.id).ok()
        } else {
            None
        };
        match attached {
            Some(messages) => {
                seed_existing_messages(&messages, &mut emitted_text, &mut reported_idle);
                if start.emit_history {
                    let history = history_from_messages(&messages);
                    if sender.send(AssistantEvent::History(history)).is_err() {
                        return;
                    }
                }
                *session.lock().expect("assistant session") = Some(initial.clone());
                current = Some(initial);
            }
            None => {
                *session.lock().expect("assistant session") = None;
                if let Some(scope) = scope_slot.lock().expect("assistant scope").clone() {
                    persistence::clear_for_scope(&scope);
                }
                if start.emit_history && sender.send(AssistantEvent::History(Vec::new())).is_err() {
                    return;
                }
                diagnostics::breadcrumb(
                    "assistant",
                    "persisted session missing or invalid; starting a new one",
                );
            }
        }
    }

    loop {
        if reset.swap(false, Ordering::Relaxed) {
            current = None;
            *session.lock().expect("assistant session") = None;
            emitted_text.clear();
            reported_idle = None;
            seen_permissions.clear();
            active_since = None;
            suppress_next_idle = false;
            last_message_mark = (0, String::new());
        }
        if cancel.swap(false, Ordering::Relaxed) {
            if let Some(chat) = current.as_ref() {
                // Main session only: subagents keep running and report back
                // (with their permission cards) to the same session.
                interrupt_session(&chat.id);
                align_after_interrupt(&chat.id, &mut emitted_text, &mut reported_idle);
            }
            // Keep `current`, the session slot and `emitted_text`: the same
            // conversation continues and the partial answer stays visible.
            // `seen_permissions` is kept too so a dismissed main permission
            // card is not re-emitted; new subagent ones still pass through.
            active_since = None;
            suppress_next_idle = false;
            if !send_finished(&sender, Err("Chat cancelled".to_string())) {
                return;
            }
            // Do not block here: a prompt sent right after Stop must be
            // handled on the next iteration on the same session.
            if pending_prompt.is_none() {
                pending_prompt = prompt_rx.try_recv().ok();
            }
        }

        let mut prompts = Vec::new();
        if let Some(prompt) = pending_prompt.take() {
            prompts.push(prompt);
        }
        while let Ok(prompt) = prompt_rx.try_recv() {
            prompts.push(prompt);
        }
        if !prompts.is_empty() {
            diagnostics::breadcrumb("assistant", format!("worker prompts={}", prompts.len()));
            let scope = scope_slot.lock().expect("assistant scope").clone();
            let workspace = scope.as_ref().map(plugin_runtime::workspace_dir_for_scope);
            let acquired = resolve_model().and_then(|(provider, model_id, model_ref)| {
                acquire_session_with_project(
                    &session,
                    &cancel,
                    "rai-assistant",
                    &provider,
                    &model_id,
                    &model_ref,
                    scope.as_ref().map(|scope| scope.key.as_str()),
                    workspace,
                )
            });
            match acquired {
                Ok(chat) => {
                    let new_session = current
                        .as_ref()
                        .is_none_or(|existing| existing.id != chat.id);
                    if new_session {
                        match list_session_messages(&chat.id) {
                            Ok(messages) => {
                                seed_existing_messages(
                                    &messages,
                                    &mut emitted_text,
                                    &mut reported_idle,
                                );
                            }
                            Err(error) => {
                                let _ = send_finished(&sender, Err(error));
                                continue;
                            }
                        }
                        if let Some(scope) = scope.as_ref()
                            && let Some(record) =
                                PersistedSession::new(scope, &chat.id, &chat.agent, &chat.model)
                        {
                            let _ = persistence::save_for_scope(scope, &record);
                        }
                        current = Some(chat.clone());
                        suppress_next_idle = false;
                    }
                    for prompt in prompts {
                        match plugin_runtime::assistant_api(
                            &format!("/api/session/{}/prompt", chat.id),
                            "POST",
                            Some(json!({ "text": prompt, "delivery": "steer" })),
                        ) {
                            Ok(_) => {
                                diagnostics::breadcrumb("assistant", "prompt posted");
                                active_since = Some(Instant::now());
                                last_growth = Instant::now();
                                suppress_next_idle = false;
                            }
                            Err(error) => {
                                diagnostics::breadcrumb(
                                    "assistant",
                                    format!("prompt post failed: {error}"),
                                );
                                active_since = None;
                                if !send_finished(&sender, Err(error)) {
                                    return;
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    // A cancel raised during session creation is finalized by
                    // the cancel branch at the top of the loop, exactly once.
                    if error == "Chat cancelled" || cancel.load(Ordering::Relaxed) {
                        continue;
                    }
                    if !send_finished(&sender, Err(error)) {
                        return;
                    }
                }
            }
        }

        let Some(chat) = current.clone() else {
            pending_prompt = match prompt_rx.recv() {
                Ok(prompt) => Some(prompt),
                Err(_) => return,
            };
            continue;
        };

        let messages = match list_session_messages(&chat.id) {
            Ok(messages) => messages,
            Err(_) => {
                if active_since.is_some() {
                    sleep_until_next_poll(&cancel);
                } else {
                    match prompt_rx.recv_timeout(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) {
                        Ok(prompt) => pending_prompt = Some(prompt),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                continue;
            }
        };
        let chronological = chronological_all(&messages);
        let assistant = chronological_assistant(&messages);

        let mark = (
            chronological.len(),
            chronological
                .last()
                .and_then(|message| message.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        );
        if mark != last_message_mark {
            last_message_mark = mark;
            last_growth = Instant::now();
            if active_since.is_some() {
                active_since = Some(Instant::now());
            }
        }
        let growth_before = last_growth;
        for message in &assistant {
            if !emit_text(&sender, message, &mut emitted_text, &mut last_growth) {
                return;
            }
        }
        if last_growth != growth_before {
            // Background work (e.g. a subagent report waking the parent)
            // starts/continues a run; it also extends the idle deadline.
            active_since = Some(Instant::now());
        }
        if assistant
            .iter()
            .any(|message| message_has_pending_tools(message))
        {
            last_growth = Instant::now();
            if active_since.is_some() {
                active_since = Some(Instant::now());
            }
        }

        let mut permission_pending = false;
        let mut permission_sessions = vec![chat.id.clone()];
        permission_sessions.extend(list_child_session_ids(&chat.id));
        for session_id in permission_sessions {
            let Ok(requests) = list_session_permissions(&session_id) else {
                continue;
            };
            for request in requests {
                permission_pending = true;
                let key = format!("{}:{}", request.session_id, request.request_id);
                if seen_permissions.insert(key)
                    && sender
                        .send(AssistantEvent::PermissionRequest(request))
                        .is_err()
                {
                    return;
                }
            }
        }
        if permission_pending {
            last_growth = Instant::now();
            if active_since.is_some() {
                active_since = Some(Instant::now());
            }
        }

        let latest = latest_idle(&messages);
        let latest_id = latest
            .and_then(|message| message.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if latest_id.is_some() && latest_id != reported_idle {
            let stale = latest.is_some_and(|idle| {
                idle_is_interrupted(idle) || idle_precedes_latest_user(&messages, idle)
            });
            if suppress_next_idle || stale {
                suppress_next_idle = false;
                reported_idle = latest_id;
            } else if let Some(idle) = latest {
                diagnostics::breadcrumb("assistant", "turn idle");
                reported_idle = latest_id;
                active_since = None;
                if !send_finished(&sender, idle_result(idle)) {
                    return;
                }
            }
        }

        if active_since.is_some() {
            if last_growth.elapsed() > Duration::from_millis(MAX_TURN_MS) {
                interrupt_session(&chat.id);
                active_since = None;
                suppress_next_idle = true;
                if !send_finished(&sender, Err("Assistant response timed out".to_string())) {
                    return;
                }
            } else if !permission_pending
                && last_growth.elapsed() > Duration::from_millis(STABILITY_MS)
                && assistant.last().is_some_and(|m| turn_finished(m))
            {
                // Fallback only if the server omits the idle marker.
                let result = assistant
                    .last()
                    .and_then(|message| finish_error(message))
                    .map_or(Ok(()), Err);
                active_since = None;
                suppress_next_idle = true;
                if !send_finished(&sender, result) {
                    return;
                }
            }
        }

        if active_since.is_some() {
            sleep_until_next_poll(&cancel);
        } else {
            match prompt_rx.recv_timeout(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) {
                Ok(prompt) => pending_prompt = Some(prompt),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Resolves the user's selected model, or the first free one.
fn resolve_model() -> Result<(String, String, String), String> {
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
pub(super) fn acquire_session(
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

fn acquire_session_with_project(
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
pub(super) fn session_matches(session: &ChatSession, agent: &str, model_ref: &str) -> bool {
    session.agent == agent && session.model == model_ref
}

/// Baseline after Stop: the interrupted run's partial text and its
/// `interrupted` idle marker are already accounted for, so polling does not
/// re-emit late chunks or end a turn sent right after Stop.
fn align_after_interrupt(
    session_id: &str,
    emitted_text: &mut HashMap<String, usize>,
    reported_idle: &mut Option<String>,
) {
    let Ok(messages) = list_session_messages(session_id) else {
        return;
    };
    for message in chronological_assistant(&messages) {
        if let Some(id) = message.get("id").and_then(Value::as_str) {
            emitted_text.insert(id.to_string(), message_text(message).len());
        }
    }
    if let Some(idle) = latest_idle(&messages)
        && let Some(id) = idle.get("id").and_then(Value::as_str)
    {
        *reported_idle = Some(id.to_string());
    }
}

/// Best-effort interrupt; failures are ignored because the turn is ending.
fn interrupt_session(session_id: &str) {
    if !safe_session_id(session_id) {
        return;
    }
    let _ = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/interrupt"),
        "POST",
        Some(json!({})),
    );
}

fn safe_session_id(id: &str) -> bool {
    let mut chars = id.chars();
    let leading_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    leading_ok
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Whether a session id still exists as a root session on the server.
pub(super) fn session_info_valid(response: &Value, expected_id: &str) -> bool {
    let Some(data) = response.get("data") else {
        return false;
    };
    data.get("id").and_then(Value::as_str) == Some(expected_id)
        && data.get("parentID").is_none_or(Value::is_null)
}

fn session_exists_valid(session: &ChatSession) -> bool {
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

/// Interrupts a session and every descendant subagent session, deepest
/// first, so nothing keeps acting after its project is no longer open.
pub(super) fn interrupt_session_tree(root: &str) {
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
pub(super) fn suspend_other_projects(current_key: &str) {
    let directory = persistence::conversations_dir();
    for (key, record) in persistence::read_all_valid(&directory) {
        if key == current_key {
            continue;
        }
        interrupt_session_tree(&record.session_id);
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
pub(super) fn history_from_messages(messages: &[Value]) -> Vec<ChatMessage> {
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

fn list_session_messages(session_id: &str) -> Result<Vec<Value>, String> {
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

fn list_child_session_ids(parent_id: &str) -> Vec<String> {
    plugin_runtime::assistant_api(
        &format!("/api/session?parentID={parent_id}&limit=200"),
        "GET",
        None,
    )
    .ok()
    .map(|response| parse_child_session_ids(&response))
    .unwrap_or_default()
}

pub(super) fn parse_child_session_ids(response: &Value) -> Vec<String> {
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

fn list_session_permissions(session_id: &str) -> Result<Vec<AssistantPermission>, String> {
    let response = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/permission"),
        "GET",
        None,
    )?;
    Ok(parse_permissions(&response))
}

pub(super) fn parse_permissions(response: &Value) -> Vec<AssistantPermission> {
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

fn is_assistant(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("assistant")
}

fn message_sort_key(message: &Value) -> (i64, &str) {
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
pub(super) fn chronological_all(messages: &[Value]) -> Vec<&Value> {
    let mut all: Vec<&Value> = messages.iter().collect();
    all.sort_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)));
    all
}

/// Assistant messages in chronological order.
pub(super) fn chronological_assistant(messages: &[Value]) -> Vec<&Value> {
    let mut assistant: Vec<&Value> = messages.iter().filter(|m| is_assistant(m)).collect();
    assistant.sort_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)));
    assistant
}

/// Latest server `idle` message, the authoritative end-of-run marker.
pub(super) fn latest_idle(messages: &[Value]) -> Option<&Value> {
    messages
        .iter()
        .filter(|message| message.get("type").and_then(Value::as_str) == Some("idle"))
        .max_by(|a, b| message_sort_key(a).cmp(&message_sort_key(b)))
}

/// Whether an `idle` marker was produced by interrupting the session.
pub(super) fn idle_is_interrupted(message: &Value) -> bool {
    message.get("outcome").and_then(Value::as_str) == Some("interrupted")
}

/// An idle older than the latest user prompt belongs to a previous turn
/// (e.g. the interrupt marker of a stopped run caught after the next prompt
/// was already posted) and must not end the current one.
pub(super) fn idle_precedes_latest_user(messages: &[Value], idle: &Value) -> bool {
    let latest_user = messages
        .iter()
        .filter(|message| message.get("type").and_then(Value::as_str) == Some("user"))
        .map(message_sort_key)
        .max();
    latest_user.is_some_and(|user| message_sort_key(idle) < user)
}

/// Maps an `idle` marker outcome to the backend result.
pub(super) fn idle_result(message: &Value) -> Result<(), String> {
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
pub(super) fn message_text(message: &Value) -> String {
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

pub(super) fn message_has_pending_tools(message: &Value) -> bool {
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
pub(super) fn turn_finished(message: &Value) -> bool {
    let finish = message
        .get("finish")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    matches!(finish, "stop" | "length" | "error") && !message_has_pending_tools(message)
}

pub(super) fn finish_error(message: &Value) -> Option<String> {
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

/// Emits the new text of one message. Returns `false` when the UI is gone.
fn emit_text(
    sender: &Sender<AssistantEvent>,
    message: &Value,
    emitted: &mut HashMap<String, usize>,
    last_growth: &mut Instant,
) -> bool {
    let Some(id) = message.get("id").and_then(Value::as_str) else {
        return true;
    };
    let full = message_text(message);
    let sent = emitted.get(id).copied().unwrap_or(0);
    if full.len() <= sent {
        return true;
    }
    // `sent` is the byte length of a previous prefix: slicing is safe.
    let Some(delta) = full.get(sent..).map(str::to_string) else {
        return true;
    };
    emitted.insert(id.to_string(), full.len());
    *last_growth = Instant::now();
    if delta.trim().is_empty() {
        return true;
    }
    let preview: String = delta.chars().take(80).collect();
    diagnostics::breadcrumb(
        "assistant",
        format!("delta id={id} bytes={} text={preview:?}", delta.len()),
    );
    sender
        .send(AssistantEvent::MessageDelta {
            message_id: id.to_string(),
            text: delta,
        })
        .is_ok()
}

fn sleep_until_next_poll(cancel: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_millis(POLL_INTERVAL_MS);
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(CANCEL_CHECK_MS));
    }
}
