use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::editor::cli::Locale;
use crate::editor::diagnostics;
use crate::editor::plugin_runtime::{self, ProjectScope};

use super::persistence;
use super::{AssistantBackend, AssistantEvent, MessageDelivery};

pub(super) mod protocol;
mod stub;

use protocol::{
    ChatSession, acquire_session_with_project, active_session_ids, cancel_all_session_inbox,
    chronological_all, chronological_assistant, delete_inbox_item, finish_error,
    history_from_messages, idle_is_interrupted, idle_precedes_latest_user, idle_result,
    interrupt_session, is_assistant, is_user, latest_idle, list_session_messages,
    list_session_permissions, list_tree_permissions, make_session_record,
    message_has_pending_tools, message_id, message_text, new_prompt_id, permission_key,
    promote_inbox_item, resolve_model, seed_existing_messages, session_exists_valid,
    split_permission_key, turn_finished,
};
pub(super) use protocol::{interrupt_session_tree, suspend_other_projects};
pub(super) use stub::StubBackend;

const POLL_INTERVAL_MS: u64 = 800;
/// Poll cadence while the session is idle but may still receive background
/// subagent reports and permission requests.
const IDLE_POLL_INTERVAL_MS: u64 = 1_000;
/// Finalizes a reply when the reply stopped growing.
const STABILITY_MS: u64 = 45_000;
/// Hard cap for one turn.
const MAX_TURN_MS: u64 = 240_000;
/// Granularity used to notice a cancellation while sleeping between polls.
const CANCEL_CHECK_MS: u64 = 100;

// ---------------------------------------------------------------------------
// Backend OpenCode (servidor del plugin_runtime)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WorkerInput {
    Prompt { local_id: u64, text: String },
    CancelPrompt { local_id: u64 },
}

#[derive(Debug, Clone)]
struct QueuedPrompt {
    local_id: u64,
    text: String,
    inbox_id: Option<String>,
    cancelling: bool,
    promoted: bool,
}

/// Real chat over the OpenCode server.
///
/// Protocol (OpenAPI / docs/ai):
/// - `POST /api/session` `{ location, agent, model }` → `data.id`
/// - `POST /api/session/{id}/prompt` `{ text, delivery }` → inbox item `data.id`
/// - `GET  /api/session/{id}/message?limit=200` → `data[]`
/// - `GET  /api/session/{id}/inbox` → undelivered items
/// - `DELETE /api/session/{id}/inbox/{inboxID}` → cancel an undelivered item
/// - `GET  /api/session/{id}/permission` → pending approvals
/// - `GET  /api/session/active` → sessions running right now
/// - `GET  /api/session?parentID={id}` → subagent child sessions
/// - `POST /api/session/{id}/interrupt` → stops that session's agent only
pub struct OpenCodeBackend {
    pub(super) events: Option<Receiver<AssistantEvent>>,
    pub(super) prompts: Option<Sender<WorkerInput>>,
    pub(super) cancel: Arc<AtomicBool>,
    /// Current turn was cancelled: its events are discarded until `Finished`.
    /// The session itself is kept so the next prompt continues the conversation.
    pub(super) cancelled: bool,
    /// Clears the server-side conversation on the worker's next iteration
    /// (new chat) without interrupting or creating a new worker thread.
    pub(super) reset: Arc<AtomicBool>,
    pub(super) session: Arc<Mutex<Option<ChatSession>>>,
    pub(super) scope: Arc<Mutex<Option<ProjectScope>>>,
    pub(super) waker: Arc<Mutex<Option<egui::Context>>>,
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
            waker: Arc::new(Mutex::new(None)),
        }
    }
}

impl OpenCodeBackend {
    pub(super) fn set_scope(&mut self, scope: ProjectScope) {
        *self.scope.lock().expect("assistant scope") = Some(scope);
    }

    pub(super) fn set_repaint_context(&self, ctx: &egui::Context) {
        *self.waker.lock().expect("assistant waker") = Some(ctx.clone());
    }

    pub(super) fn current_session(&self) -> Option<ChatSession> {
        self.session.lock().expect("assistant session").clone()
    }

    pub(crate) fn worker_alive(&self) -> bool {
        self.events.is_some()
    }

    /// Starts a new conversation on the next prompt without killing the
    /// worker (the old session keeps its history on the server).
    pub(super) fn reset_session(&mut self) {
        self.reset.store(true, Ordering::Relaxed);
        *self.session.lock().expect("assistant session") = None;
    }

    /// Cancels undelivered server inbox items of the current session without
    /// blocking the UI thread (new chat / project switch).
    pub(super) fn discard_pending_async(&self) {
        let Some(chat) = self.current_session() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("rai-assistant-discard".to_string())
            .spawn(move || cancel_all_session_inbox(&chat.id));
    }

    fn spawn_worker(&mut self, start: WorkerStart) -> Result<(), String> {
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
        let waker = Arc::clone(&self.waker);
        let panic_sender = sender.clone();
        let started = std::thread::Builder::new()
            .name("rai-assistant-chat".to_string())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    run_worker(
                        sender, prompt_rx, cancel, reset, session, scope, waker, start,
                    );
                }));
                if result.is_err() {
                    diagnostics::breadcrumb("assistant", "worker panic caught");
                    let _ = panic_sender.send(AssistantEvent::Finished(Err(
                        "The assistant worker stopped unexpectedly; see the crash log.".to_string(),
                    )));
                }
            });
        match started {
            Ok(handle) => {
                drop(handle);
                Ok(())
            }
            Err(error) => {
                diagnostics::breadcrumb("assistant", format!("worker spawn failed: {error}"));
                self.events = None;
                self.prompts = None;
                Err(format!("Could not start the assistant worker: {error}"))
            }
        }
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
        let start = WorkerStart {
            session: Some(session),
            prompt: None,
            emit_history: true,
        };
        self.spawn_worker(start).is_ok()
    }
}

impl AssistantBackend for OpenCodeBackend {
    fn send(&mut self, local_id: u64, prompt: &str, _locale: Locale) -> Result<(), String> {
        diagnostics::breadcrumb(
            "assistant",
            format!(
                "send prompt local_id={local_id} chars={}",
                prompt.chars().count()
            ),
        );
        let input = WorkerInput::Prompt {
            local_id,
            text: prompt.to_string(),
        };
        if let Some(prompts) = &self.prompts
            && prompts.send(input.clone()).is_ok()
        {
            return Ok(());
        }
        // No live worker (first send, or it died): start a fresh one. The old
        // receiver is dropped so a dead channel never blocks sending again.
        self.prompts = None;
        self.events = None;
        let existing = self.current_session();
        let emit_history = existing.is_some();
        let start = WorkerStart {
            session: existing,
            prompt: Some((local_id, prompt.to_string())),
            emit_history,
        };
        self.spawn_worker(start)
    }

    fn cancel_pending(&mut self, local_id: u64) {
        if let Some(prompts) = &self.prompts {
            let _ = prompts.send(WorkerInput::CancelPrompt { local_id });
        }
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

fn wake(waker: &Mutex<Option<egui::Context>>) {
    if let Ok(guard) = waker.lock()
        && let Some(ctx) = guard.as_ref()
    {
        ctx.request_repaint();
    }
}

struct WorkerStart {
    session: Option<ChatSession>,
    prompt: Option<(u64, String)>,
    emit_history: bool,
}

fn emit_user_state(sender: &Sender<AssistantEvent>, local_id: u64, state: MessageDelivery) -> bool {
    sender
        .send(AssistantEvent::UserMessageState { local_id, state })
        .is_ok()
}

/// Persistent worker: stays alive across turns, polls messages/inbox/
/// permissions/active status, and reports completion on `idle`.
fn run_worker(
    sender: Sender<AssistantEvent>,
    prompt_rx: Receiver<WorkerInput>,
    cancel: Arc<AtomicBool>,
    reset: Arc<AtomicBool>,
    session: Arc<Mutex<Option<ChatSession>>>,
    scope_slot: Arc<Mutex<Option<ProjectScope>>>,
    waker: Arc<Mutex<Option<egui::Context>>>,
    start: WorkerStart,
) {
    let mut queue: VecDeque<QueuedPrompt> = VecDeque::new();
    let mut sent: VecDeque<QueuedPrompt> = VecDeque::new();
    if let Some((local_id, text)) = start.prompt {
        queue.push_back(QueuedPrompt {
            local_id,
            text,
            inbox_id: None,
            cancelling: false,
            promoted: false,
        });
    }
    let mut current: Option<ChatSession> = None;
    let mut emitted_text: HashMap<String, usize> = HashMap::new();
    let mut reported_idle: Option<String> = None;
    let mut known_permissions: HashSet<String> = HashSet::new();
    let mut active_since: Option<Instant> = None;
    let mut last_growth = Instant::now();
    let mut last_message_mark: (usize, String) = (0, String::new());
    let mut suppress_next_idle = false;
    let mut last_active_emitted = false;
    let mut forced_inactive = false;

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
                plugin_runtime::assistant_track_session(&initial.id);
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
            if let Some(chat) = current.take() {
                cancel_all_session_inbox(&chat.id);
            }
            for pending in queue.drain(..).chain(sent.drain(..)) {
                if !emit_user_state(&sender, pending.local_id, MessageDelivery::Cancelled) {
                    return;
                }
            }
            *session.lock().expect("assistant session") = None;
            emitted_text.clear();
            reported_idle = None;
            known_permissions.clear();
            active_since = None;
            suppress_next_idle = false;
            last_message_mark = (0, String::new());
            last_active_emitted = false;
            forced_inactive = false;
        }
        if cancel.swap(false, Ordering::Relaxed) {
            if let Some(chat) = current.as_ref() {
                // Main session only: subagents keep running and report back
                // (with their permission cards) to the same session.
                interrupt_session(&chat.id);
                // Main pending permissions of the stopped turn are dismissed:
                // reject them so the server does not leave the next prompt
                // blocked, and remember them so polling does not resurrect
                // the card.
                for request in list_session_permissions(&chat.id).unwrap_or_default() {
                    known_permissions.insert(permission_key(&request));
                    let _ = plugin_runtime::reply_permission(
                        &request.session_id,
                        &request.request_id,
                        "reject",
                    );
                }
            }
            // Keep `current`, the session slot and `emitted_text`: the same
            // conversation continues and the partial answer stays visible.
            active_since = None;
            suppress_next_idle = true;
            forced_inactive = true;
            last_active_emitted = false;
            if !send_finished(&sender, Err("Chat cancelled".to_string())) {
                return;
            }
            wake(&waker);
        }

        let mut inputs = Vec::new();
        while let Ok(input) = prompt_rx.try_recv() {
            inputs.push(input);
        }
        for input in inputs {
            match input {
                WorkerInput::Prompt { local_id, text } => queue.push_back(QueuedPrompt {
                    local_id,
                    text,
                    inbox_id: None,
                    cancelling: false,
                    promoted: false,
                }),
                WorkerInput::CancelPrompt { local_id } => {
                    if let Some(position) = queue.iter().position(|p| p.local_id == local_id) {
                        queue.remove(position);
                        if !emit_user_state(&sender, local_id, MessageDelivery::Cancelled) {
                            return;
                        }
                        if queue.is_empty() && sent.is_empty() && active_since.is_none() {
                            let _ = sender.send(AssistantEvent::SessionActive(false));
                        }
                    } else if let Some(pending) = sent.iter_mut().find(|p| p.local_id == local_id) {
                        pending.cancelling = true;
                    }
                }
            }
        }

        if !queue.is_empty() {
            diagnostics::breadcrumb("assistant", format!("worker prompts={}", queue.len()));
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
                                for pending in queue.drain(..) {
                                    if !emit_user_state(
                                        &sender,
                                        pending.local_id,
                                        MessageDelivery::Failed,
                                    ) {
                                        return;
                                    }
                                }
                                if !send_finished(&sender, Err(error)) {
                                    return;
                                }
                                continue;
                            }
                        }
                        if let Some(scope) = scope.as_ref()
                            && let Some(record) = make_session_record(scope, &chat)
                        {
                            let _ = persistence::save_for_scope(scope, &record);
                        }
                        plugin_runtime::assistant_track_session(&chat.id);
                        current = Some(chat.clone());
                        suppress_next_idle = false;
                    }
                    while let Some(mut pending) = queue.pop_front() {
                        let prompt_id = new_prompt_id(pending.local_id);
                        match plugin_runtime::assistant_api(
                            &format!("/api/session/{}/prompt", chat.id),
                            "POST",
                            Some(json!({
                                "id": prompt_id,
                                "text": pending.text,
                                "delivery": "queue",
                            })),
                        ) {
                            Ok(response) => {
                                let inbox_id = response
                                    .get("data")
                                    .and_then(|data| data.get("id"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string);
                                let Some(inbox_id) = inbox_id else {
                                    let _ = emit_user_state(
                                        &sender,
                                        pending.local_id,
                                        MessageDelivery::Failed,
                                    );
                                    let _ = send_finished(
                                        &sender,
                                        Err("Failed to queue assistant message".to_string()),
                                    );
                                    continue;
                                };
                                diagnostics::breadcrumb("assistant", "prompt posted");
                                pending.inbox_id = Some(inbox_id);
                                sent.push_back(pending);
                                active_since = Some(Instant::now());
                                last_growth = Instant::now();
                                suppress_next_idle = false;
                                forced_inactive = false;
                            }
                            Err(error) => {
                                diagnostics::breadcrumb(
                                    "assistant",
                                    format!("prompt post failed: {error}"),
                                );
                                let _ = emit_user_state(
                                    &sender,
                                    pending.local_id,
                                    MessageDelivery::Failed,
                                );
                                for rest in queue.drain(..) {
                                    if !emit_user_state(
                                        &sender,
                                        rest.local_id,
                                        MessageDelivery::Failed,
                                    ) {
                                        return;
                                    }
                                }
                                active_since = None;
                                if !send_finished(&sender, Err(error)) {
                                    return;
                                }
                                break;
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
                    for pending in queue.drain(..) {
                        if !emit_user_state(&sender, pending.local_id, MessageDelivery::Failed) {
                            return;
                        }
                    }
                    if !send_finished(&sender, Err(error)) {
                        return;
                    }
                }
            }
        }

        let Some(chat) = current.clone() else {
            wake(&waker);
            match prompt_rx.recv_timeout(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) {
                Ok(input) => {
                    let mut replay = Some(input);
                    while let Some(input) = replay.take() {
                        match input {
                            WorkerInput::Prompt { local_id, text } => {
                                queue.push_back(QueuedPrompt {
                                    local_id,
                                    text,
                                    inbox_id: None,
                                    cancelling: false,
                                    promoted: false,
                                })
                            }
                            WorkerInput::CancelPrompt { local_id } => {
                                if !emit_user_state(&sender, local_id, MessageDelivery::Cancelled) {
                                    return;
                                }
                            }
                        }
                        replay = prompt_rx.try_recv().ok();
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
            continue;
        };

        let messages = match list_session_messages(&chat.id) {
            Ok(messages) => messages,
            Err(_) => {
                wake(&waker);
                match prompt_rx.recv_timeout(Duration::from_millis(IDLE_POLL_INTERVAL_MS)) {
                    Ok(input) => {
                        let mut replay = Some(input);
                        while let Some(input) = replay.take() {
                            match input {
                                WorkerInput::Prompt { local_id, text } => {
                                    queue.push_back(QueuedPrompt {
                                        local_id,
                                        text,
                                        inbox_id: None,
                                        cancelling: false,
                                        promoted: false,
                                    })
                                }
                                WorkerInput::CancelPrompt { local_id } => {
                                    if let Some(position) =
                                        queue.iter().position(|p| p.local_id == local_id)
                                    {
                                        queue.remove(position);
                                        if !emit_user_state(
                                            &sender,
                                            local_id,
                                            MessageDelivery::Cancelled,
                                        ) {
                                            return;
                                        }
                                    } else if let Some(pending) =
                                        sent.iter_mut().find(|p| p.local_id == local_id)
                                    {
                                        pending.cancelling = true;
                                    }
                                }
                            }
                            replay = prompt_rx.try_recv().ok();
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
                continue;
            }
        };
        let chronological = chronological_all(&messages);
        let assistant = chronological_assistant(&messages);
        let user_message_ids: HashSet<String> = messages
            .iter()
            .filter(|message| is_user(message))
            .filter_map(message_id)
            .map(str::to_string)
            .collect();

        // Reconcile user prompts still waiting in the server inbox.
        let mut index = 0;
        while index < sent.len() {
            let Some(inbox_id) = sent[index].inbox_id.clone() else {
                index += 1;
                continue;
            };
            let local_id = sent[index].local_id;
            if user_message_ids.contains(&inbox_id) {
                sent.remove(index);
                if !emit_user_state(&sender, local_id, MessageDelivery::Received) {
                    return;
                }
                continue;
            }
            if sent[index].cancelling {
                let _ = delete_inbox_item(&chat.id, &inbox_id);
                let delivered = list_session_messages(&chat.id)
                    .ok()
                    .is_some_and(|messages| {
                        messages.iter().any(|message| {
                            is_user(message) && message_id(message) == Some(inbox_id.as_str())
                        })
                    });
                sent.remove(index);
                let state = if delivered {
                    MessageDelivery::Received
                } else {
                    MessageDelivery::Cancelled
                };
                if !emit_user_state(&sender, local_id, state) {
                    return;
                }
                continue;
            }
            index += 1;
        }

        let active_now = active_session_ids().ok().map(|ids| ids.contains(&chat.id));
        let mut session_became_inactive = false;
        if forced_inactive && active_now == Some(false) {
            forced_inactive = false;
            session_became_inactive = true;
        }
        if active_now == Some(false)
            && let Some(front) = sent.front_mut()
            && !front.promoted
            && let Some(inbox_id) = front.inbox_id.clone()
        {
            // Queued items wait for the current run; when the main session is
            // idle promote the oldest one so it wakes the agent in order.
            let _ = promote_inbox_item(&chat.id, &inbox_id);
            front.promoted = true;
        }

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
        let emitted_text_now = last_growth != growth_before;
        if emitted_text_now {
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

        // Reconcile pending permissions across the main session and every
        // subagent: emit new cards and retractions when requests disappear.
        let mut permission_pending = false;
        let mut next_permissions = HashSet::new();
        for request in list_tree_permissions(&chat.id) {
            permission_pending = true;
            let key = permission_key(&request);
            next_permissions.insert(key.clone());
            if !known_permissions.contains(&key) {
                if sender
                    .send(AssistantEvent::PermissionRequest(request))
                    .is_err()
                {
                    return;
                }
            }
        }
        for key in known_permissions.difference(&next_permissions) {
            if let Some((session_id, request_id)) = split_permission_key(key)
                && sender
                    .send(AssistantEvent::PermissionResolved {
                        session_id,
                        request_id,
                    })
                    .is_err()
            {
                return;
            }
        }
        known_permissions = next_permissions;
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

        let idle_cleared = !forced_inactive
            && active_now == Some(false)
            && queue.is_empty()
            && sent.is_empty()
            && active_since.is_some();
        if idle_cleared {
            active_since = None;
        }
        if let Some(active) = active_now
            && !forced_inactive
        {
            if active != last_active_emitted {
                if sender.send(AssistantEvent::SessionActive(active)).is_err() {
                    return;
                }
                last_active_emitted = active;
                if active {
                    suppress_next_idle = false;
                } else {
                    active_since = None;
                }
            } else if !active && (emitted_text_now || session_became_inactive || idle_cleared) {
                if sender.send(AssistantEvent::SessionActive(false)).is_err() {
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

        wake(&waker);
        let wait = if active_since.is_some() {
            POLL_INTERVAL_MS
        } else {
            IDLE_POLL_INTERVAL_MS
        };
        if active_since.is_some() {
            sleep_until_next_poll(&cancel);
        } else {
            match prompt_rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(input) => {
                    let mut replay = Some(input);
                    while let Some(input) = replay.take() {
                        match input {
                            WorkerInput::Prompt { local_id, text } => {
                                queue.push_back(QueuedPrompt {
                                    local_id,
                                    text,
                                    inbox_id: None,
                                    cancelling: false,
                                    promoted: false,
                                })
                            }
                            WorkerInput::CancelPrompt { local_id } => {
                                if let Some(position) =
                                    queue.iter().position(|p| p.local_id == local_id)
                                {
                                    queue.remove(position);
                                    if !emit_user_state(
                                        &sender,
                                        local_id,
                                        MessageDelivery::Cancelled,
                                    ) {
                                        return;
                                    }
                                    if queue.is_empty() && sent.is_empty() && active_since.is_none()
                                    {
                                        let _ = sender.send(AssistantEvent::SessionActive(false));
                                    }
                                } else if let Some(pending) =
                                    sent.iter_mut().find(|p| p.local_id == local_id)
                                {
                                    pending.cancelling = true;
                                }
                            }
                        }
                        replay = prompt_rx.try_recv().ok();
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Emits the new text of one message. Returns `false` when the UI is gone.
fn emit_text(
    sender: &Sender<AssistantEvent>,
    message: &Value,
    emitted: &mut HashMap<String, usize>,
    last_growth: &mut Instant,
) -> bool {
    if !is_assistant(message) {
        return true;
    }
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
