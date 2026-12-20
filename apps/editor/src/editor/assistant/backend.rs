use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;

use super::{AssistantBackend, AssistantEvent, CommandKind, canonical_panel_key};

const POLL_INTERVAL_MS: u64 = 800;
/// Finalizes a turn when the reply stopped growing.
const STABILITY_MS: u64 = 45_000;
/// Hard cap for one turn.
const MAX_TURN_MS: u64 = 240_000;
/// Granularity used to notice a cancellation while sleeping between polls.
const CANCEL_CHECK_MS: u64 = 100;
/// Consecutive message-listing failures tolerated before aborting a turn.
const MAX_LIST_FAILURES: u32 = 5;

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
        // No typed slash commands exist anymore (/models is intercepted by
        // the composer UI); the stub only answers with this offline note.
        // Model-proposed commands still arrive via parse_reply tags.
        let reply = tr(
            locale,
            "OpenCode is not connected in this build, so I cannot answer with a model yet.",
        )
        .to_string();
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
/// Protocol (docs/ai + the removed TS client):
/// - `POST /api/session` `{ location: { directory }, agent, model }` → `data.id`
/// - `POST /api/session/{id}/prompt` `{ text }`
/// - `GET  /api/session/{id}/message` → `data[]` (assistant parts: text/tool)
/// - `POST /api/session/{id}/interrupt` `{}`
///
/// The HTTP loop runs on a worker thread: `poll` only drains a channel, so the
/// egui frame never blocks. A turn ends when the last assistant message has a
/// non-empty `finish` and no pending tools, after [`STABILITY_MS`] without
/// growth, or at the [`MAX_TURN_MS`] deadline. The real cap is slightly higher
/// (~270 s): the deadline is checked between polls and one HTTP request may
/// still be in flight (30 s client timeout).
pub struct OpenCodeBackend {
    pub(super) events: Option<Receiver<AssistantEvent>>,
    pub(super) cancel: Arc<AtomicBool>,
    /// Current turn was cancelled: its events are discarded until `Finished`.
    pub(super) cancelled: bool,
    pub(super) session: Arc<Mutex<Option<ChatSession>>>,
}

impl Default for OpenCodeBackend {
    fn default() -> Self {
        Self {
            events: None,
            cancel: Arc::new(AtomicBool::new(false)),
            cancelled: false,
            session: Arc::new(Mutex::new(None)),
        }
    }
}

impl AssistantBackend for OpenCodeBackend {
    fn send(&mut self, prompt: &str, _locale: Locale) -> Result<(), String> {
        if self.events.is_some() {
            // Also true while a cancelled turn winds down: its receiver is kept
            // until the worker reports `Finished`, so two workers never overlap.
            return Err("The previous turn is still stopping: try again in a moment.".to_string());
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Arc::clone(&cancel);
        self.cancelled = false;
        self.events = Some(receiver);
        let session = Arc::clone(&self.session);
        let prompt = prompt.to_string();
        let handle = std::thread::Builder::new()
            .name("rai-assistant-chat".to_string())
            .spawn(move || run_turn(sender, cancel, session, prompt))
            .map_err(|error| format!("Could not start the assistant worker: {error}"))?;
        drop(handle);
        Ok(())
    }

    fn poll(&mut self) -> Vec<AssistantEvent> {
        let Some(receiver) = self.events.take() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut finished = false;
        loop {
            match receiver.try_recv() {
                Ok(event) => {
                    if matches!(event, AssistantEvent::Finished(_)) {
                        finished = true;
                    }
                    // A cancelled turn may still emit deltas, commands or its
                    // final error: they are dropped so they cannot leak into
                    // the next conversation.
                    if !self.cancelled {
                        events.push(event);
                    }
                    if finished {
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.cancelled = false;
        } else {
            self.events = Some(receiver);
        }
        events
    }

    fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        // The receiver stays alive until the worker reports `Finished`: `send`
        // cannot start a second worker in the meantime. The session is
        // forgotten because the worker interrupts it asynchronously and a new
        // turn must not reuse an id that may still receive that interrupt; the
        // next turn opens a fresh session (server context is discarded).
        self.cancelled = true;
        *self.session.lock().expect("assistant session") = None;
    }
}

/// Worker entry point: always reports a final event (also on cancellation).
fn run_turn(
    sender: Sender<AssistantEvent>,
    cancel: Arc<AtomicBool>,
    session: Arc<Mutex<Option<ChatSession>>>,
    prompt: String,
) {
    let result = run_turn_inner(&sender, &cancel, &session, &prompt);
    let _ = sender.send(AssistantEvent::Finished(result));
}

fn run_turn_inner(
    sender: &Sender<AssistantEvent>,
    cancel: &AtomicBool,
    session: &Mutex<Option<ChatSession>>,
    prompt: &str,
) -> Result<(), String> {
    // One English guide for every locale. The editor locale is deliberately
    // not sent as a reply-language instruction (OpenCodeBackend::send
    // ignores it): the agent prompt tells the model to answer in the
    // language the user writes in, whatever the editor is configured in.
    // Quoted UI labels still follow the on-screen UI via the guide lists.
    let agent = "rai-assistant";
    let (provider, model_id, model_ref) = resolve_model()?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Chat cancelled".to_string());
    }
    let chat = acquire_session(session, cancel, agent, &provider, &model_id, &model_ref)?;
    // A failed baseline must not replay the whole session as deltas.
    let baseline = assistant_count(&list_session_messages(&chat.id)?);
    if cancel.load(Ordering::Relaxed) {
        interrupt_session(&chat.id);
        return Err("Chat cancelled".to_string());
    }

    plugin_runtime::assistant_api(
        &format!("/api/session/{}/prompt", chat.id),
        "POST",
        Some(json!({ "text": prompt })),
    )?;

    let started = Instant::now();
    let mut last_growth = Instant::now();
    let mut emitted_text: HashMap<String, usize> = HashMap::new();
    let mut emitted_tools: HashSet<String> = HashSet::new();
    let mut last_count = 0;
    let mut failures = 0;

    while started.elapsed() < Duration::from_millis(MAX_TURN_MS) {
        if cancel.load(Ordering::Relaxed) {
            interrupt_session(&chat.id);
            return Err("Chat cancelled".to_string());
        }
        sleep_until_next_poll(cancel);

        let messages = match list_session_messages(&chat.id) {
            Ok(messages) => {
                failures = 0;
                messages
            }
            Err(error) => {
                failures += 1;
                if failures >= MAX_LIST_FAILURES {
                    // The turn is still open server-side: close it too.
                    interrupt_session(&chat.id);
                    return Err(error);
                }
                continue;
            }
        };
        let assistant = chronological_assistant(&messages);
        let turn: &[&Value] = if assistant.len() > baseline {
            &assistant[baseline..]
        } else {
            &[]
        };
        if turn.len() != last_count {
            last_count = turn.len();
            last_growth = Instant::now();
        }

        for message in turn {
            emit_tools(sender, message, &mut emitted_tools);
            if !emit_text(sender, message, &mut emitted_text, &mut last_growth) {
                return Ok(());
            }
        }

        if let Some(last) = turn.last()
            && turn_finished(last)
        {
            return match finish_error(last) {
                Some(error) => Err(error),
                None => Ok(()),
            };
        }

        let tools_open = turn
            .iter()
            .any(|message| message_has_pending_tools(message));
        if tools_open {
            // A legitimately running tool renews the no-growth window:
            // the 45s abort must never kill a turn mid-tool-execution.
            last_growth = Instant::now();
        }
        if !turn.is_empty()
            && !tools_open
            && last_growth.elapsed() > Duration::from_millis(STABILITY_MS)
        {
            return Ok(());
        }
    }
    // The deadline is checked between polls and one HTTP request may still be
    // in flight (30 s client timeout), so the real cap is ~270 s.
    interrupt_session(&chat.id);
    Err("Assistant response timed out".to_string())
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
pub(super) fn acquire_session(
    slot: &Mutex<Option<ChatSession>>,
    cancel: &AtomicBool,
    agent: &str,
    provider: &str,
    model_id: &str,
    model_ref: &str,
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

    let workspace = plugin_runtime::assistant_workspace_dir();
    let response = plugin_runtime::assistant_api(
        "/api/session",
        "POST",
        Some(json!({
            "location": { "directory": workspace.to_string_lossy() },
            "agent": agent,
            "model": { "providerID": provider, "id": model_id },
        })),
    )?;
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

/// Best-effort interrupt; failures are ignored because the turn is ending.
fn interrupt_session(session_id: &str) {
    let _ = plugin_runtime::assistant_api(
        &format!("/api/session/{session_id}/interrupt"),
        "POST",
        Some(json!({})),
    );
}

fn list_session_messages(session_id: &str) -> Result<Vec<Value>, String> {
    let response =
        plugin_runtime::assistant_api(&format!("/api/session/{session_id}/message"), "GET", None)?;
    Ok(response
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

fn is_assistant(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("assistant")
}

fn assistant_count(messages: &[Value]) -> usize {
    messages
        .iter()
        .filter(|message| is_assistant(message))
        .count()
}

/// Assistant messages in chronological order. The 2.5 server returns the
/// message list NEWEST FIRST (verified live), so baseline slicing and
/// last-message finish checks must sort by `time.created` (id tiebreak)
/// instead of trusting wire order.
pub(super) fn chronological_assistant(messages: &[Value]) -> Vec<&Value> {
    fn sort_key(message: &Value) -> (i64, &str) {
        let created = message
            .get("time")
            .and_then(|time| time.get("created"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let id = message.get("id").and_then(Value::as_str).unwrap_or("");
        (created, id)
    }
    let mut assistant: Vec<&Value> = messages.iter().filter(|m| is_assistant(m)).collect();
    assistant.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    assistant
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
                .join("\n")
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

/// Maps a `rai_ui_*` tool call to a catalog command.
pub(super) fn tool_command(part: &Value) -> Option<CommandKind> {
    let name = part.get("name").and_then(Value::as_str)?;
    if !name.ends_with("open_accordion") {
        return None;
    }
    let key = part
        .get("state")?
        .get("input")?
        .get("accordionKey")?
        .as_str()?;
    canonical_panel_key(key).and_then(CommandKind::open_panel)
}

fn emit_tools(sender: &Sender<AssistantEvent>, message: &Value, emitted: &mut HashSet<String>) {
    let Some(id) = message.get("id").and_then(Value::as_str) else {
        return;
    };
    let Some(parts) = message.get("content").and_then(Value::as_array) else {
        return;
    };
    for part in parts {
        if part.get("type").and_then(Value::as_str) != Some("tool") {
            continue;
        }
        let name = part.get("name").and_then(Value::as_str).unwrap_or("");
        let input = part
            .get("state")
            .and_then(|state| state.get("input"))
            .cloned()
            .unwrap_or(Value::Null);
        if !emitted.insert(format!("{id}:{name}:{input}")) {
            continue;
        }
        if let Some(command) = tool_command(part) {
            let _ = sender.send(AssistantEvent::Command(command));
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
    sender.send(AssistantEvent::Delta(delta)).is_ok()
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
