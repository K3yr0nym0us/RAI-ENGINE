//! RAI-AGENT chat state, backends and the safe command catalog.
//!
//! # Backend boundary
//!
//! The UI never performs HTTP requests or spawns processes by itself: it drives
//! an [`AssistantBackend`] with `send` → `poll` → `cancel`. Two implementations
//! exist:
//!
//! - [`OpenCodeBackend`]: real chat against the OpenCode server managed by
//!   `crate::editor::plugin_runtime`, following the protocol documented in
//!   `docs/ai/AI_Assistant_Plugin.yaml` (session create, prompt, message
//!   polling, interrupt).
//! - [`StubBackend`]: offline fallback used only when that server is not
//!   running; it streams canned text and exposes the local command catalog.
//!
//! HTTP runs on a worker thread and `poll` only drains a channel, so the egui
//! frame never blocks.
//!
//! # Command catalog
//!
//! The assistant can only propose [`CommandKind`] values. The chat shows every
//! proposal and the user must confirm it before [`CommandKind::apply`] runs it
//! through the editor's existing state and engine-command channels. There is no
//! shell and no filesystem access; destructive commands are routed to the
//! existing native confirmation dialog, which asks a second time.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;

/// Cap on retained chat bubbles; the oldest turn is dropped first.
pub const MAX_MESSAGES: usize = 200;

/// Longest user prompt accepted by the chat.
pub const MAX_PROMPT_CHARS: usize = 8_000;

/// Canonical panel keys documented for the assistant (`OPEN_ACCORDION:<key>`).
///
/// `tools`/`controls` and `accordion-<key>` spellings are aliases normalized by
/// [`canonical_panel_key`]; they never reach the catalog as raw values.
pub const PANEL_KEYS: [&str; 8] = [
    "scenes",
    "resources",
    "entities",
    "ui",
    "herramientas",
    "controles",
    "camera",
    "mundo",
];

/// Polling cadence for `GET /api/session/{id}/message` (documented flow).
const POLL_INTERVAL_MS: u64 = 800;
/// Finalizes a turn when the reply stopped growing.
const STABILITY_MS: u64 = 45_000;
/// Hard cap for one turn.
const MAX_TURN_MS: u64 = 240_000;
/// Granularity used to notice a cancellation while sleeping between polls.
const CANCEL_CHECK_MS: u64 = 100;
/// Consecutive message-listing failures tolerated before aborting a turn.
const MAX_LIST_FAILURES: u32 = 5;

/// Who wrote a chat bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// One bubble in the conversation history.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
    /// Assistant bubble that is still receiving deltas.
    pub streaming: bool,
}

impl ChatMessage {
    /// Text shown in the bubble.
    ///
    /// While streaming, the accumulated raw text is sanitized on the fly so
    /// reasoning blocks and machine tags never flash in the UI. The raw text is
    /// kept because the final parse at `Finished` also extracts the commands.
    pub fn display_text(&self) -> String {
        if self.streaming {
            parse_reply(&self.text).0
        } else {
            self.text.clone()
        }
    }
}

/// Lifecycle of the current turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ChatStatus {
    #[default]
    Idle,
    /// Prompt sent; waiting for the first delta.
    Loading,
    /// Deltas are arriving.
    Streaming,
    Error(String),
}

impl ChatStatus {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Loading | Self::Streaming)
    }
}

/// Event produced by an [`AssistantBackend`] poll.
#[derive(Debug, Clone)]
pub enum AssistantEvent {
    /// Append text to the streaming assistant bubble.
    Delta(String),
    /// The assistant wants to run a catalog command (user confirmation pending).
    Command(CommandKind),
    /// The turn ended: `Ok` normally, `Err` with the backend error.
    Finished(Result<(), String>),
}

/// Boundary between the chat UI and whatever runs the model.
///
/// Implementations must be non-blocking: `send` queues the turn and `poll`
/// returns the events produced since the previous call. The UI owns the state
/// machine, so a backend never touches [`EditorApp`] directly.
pub trait AssistantBackend {
    /// Queues one user turn.
    fn send(&mut self, prompt: &str, locale: Locale) -> Result<(), String>;
    /// Drains the events produced since the last poll.
    fn poll(&mut self) -> Vec<AssistantEvent>;
    /// Interrupts the current turn, if any.
    fn cancel(&mut self);
}

/// Safe actions the assistant may propose, in catalog order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    /// Opens one of the documented editor panels.
    OpenPanel { key: String },
}

impl CommandKind {
    /// Resolves a canonical panel key; unknown keys never become commands.
    pub fn open_panel(key: &str) -> Option<Self> {
        if PANEL_KEYS.contains(&key) {
            Some(Self::OpenPanel {
                key: key.to_string(),
            })
        } else {
            None
        }
    }

    /// Localized one-line description shown in the confirmation card.
    pub fn label(&self, locale: Locale) -> String {
        match self {
            Self::OpenPanel { key } => {
                format!(
                    "{} «{}»",
                    tr(locale, "Open panel"),
                    panel_title(key, locale)
                )
            }
        }
    }

    /// Runs the command through the editor's existing channels.
    ///
    /// This is the only place where a proposal becomes an action: no shell, no
    /// filesystem access beyond what the editor itself already exposes.
    pub fn apply(&self, app: &mut EditorApp) -> Result<(), String> {
        match self {
            Self::OpenPanel { key } if key == "mundo" => {
                app.right_sidebar.open_accordion("world_workspace");
                Ok(())
            }
            Self::OpenPanel { key } => app
                .left_sidebar
                .open_section_key(key)
                .then_some(())
                .ok_or_else(|| format!("Unknown panel key: {key}")),
        }
    }
}

/// Localized title of a canonical panel key.
pub fn panel_title(key: &str, locale: Locale) -> &'static str {
    match key {
        "scenes" => tr(locale, "Scenes"),
        "resources" => tr(locale, "Resources"),
        "entities" => tr(locale, "Entities"),
        "ui" => tr(locale, "User interface"),
        "herramientas" => tr(locale, "Tools"),
        "controles" => tr(locale, "Controls"),
        "camera" => tr(locale, "Camera"),
        "mundo" => tr(locale, "World settings"),
        _ => tr(locale, "Unknown panel"),
    }
}

// ---------------------------------------------------------------------------
// Parser de etiquetas del modelo
// ---------------------------------------------------------------------------

/// Normalizes a raw panel key: case, `tools`/`controls` aliases and the
/// `accordion-<key>` form used by highlight ids.
pub fn canonical_panel_key(raw: &str) -> Option<&'static str> {
    let mut value = raw.trim().to_ascii_lowercase();
    if let Some(stripped) = value.strip_prefix("accordion-") {
        value = stripped.to_string();
    }
    let value = match value.as_str() {
        "tools" => "herramientas",
        "controls" => "controles",
        other => other,
    };
    PANEL_KEYS.iter().copied().find(|known| *known == value)
}

/// Removes reasoning blocks before the reply is displayed or parsed.
pub fn strip_thinking(reply: &str) -> String {
    let mut text = reply.to_string();
    for (open, close) in [
        ("<redacted_thinking>", "</redacted_thinking>"),
        ("<thinking>", "</thinking>"),
        (" thinking", "</think>"),
    ] {
        text = strip_blocks(&text, open, close);
    }
    // A veces el modelo omite la apertura y deja el cierre: se descarta todo lo
    // anterior al último cierre conocido.
    for close in ["</redacted_thinking>", "</thinking>", "</think>"] {
        if let Some(index) = rfind_ci(&text, close) {
            text = text[index + close.len()..].to_string();
        }
    }
    text.trim().to_string()
}

fn strip_blocks(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = find_ci(rest, open) {
        out.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        match find_ci(after, close) {
            Some(end) => rest = &after[end + close.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .to_ascii_lowercase()
        .find(&needle.to_ascii_lowercase())
}

fn rfind_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .to_ascii_lowercase()
        .rfind(&needle.to_ascii_lowercase())
}

/// Finds `TAG[:=]value` occurrences (ASCII case-insensitive) anywhere in the
/// text. Returns the byte ranges to strip and the raw values, in order.
fn scan_tags(text: &str, tag: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let lower = text.to_ascii_lowercase();
    let needle = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(offset) = lower[search..].find(&needle) {
        let start = search + offset;
        let mut cursor = start + needle.len();
        cursor = skip_spaces(text, cursor);
        let rest = &text[cursor..];
        if !(rest.starts_with(':') || rest.starts_with('=')) {
            search = cursor;
            continue;
        }
        cursor = skip_spaces(text, cursor + 1);
        let value_start = cursor;
        let mut value_end = cursor;
        for (index, character) in text[value_start..].char_indices() {
            if character.is_whitespace() || character == '|' {
                break;
            }
            value_end = value_start + index + character.len_utf8();
        }
        found.push((start..value_end, text[value_start..value_end].to_string()));
        search = value_end;
    }
    found
}

fn skip_spaces(text: &str, index: usize) -> usize {
    index + text[index..].len() - text[index..].trim_start_matches([' ', '\t']).len()
}

/// Splits the machine tags documented in `docs/ai` from a finished reply.
///
/// Thinking blocks are dropped first, then `OPEN_ACCORDION[:=]<key>` is
/// accepted anywhere in the text (aliases normalized) and removed from the
/// visible answer together with `HIGHLIGHT` tags. Unknown tags and unknown
/// panel keys are dropped, never executed.
pub fn parse_reply(reply: &str) -> (String, Vec<CommandKind>) {
    let text = strip_thinking(reply);
    let mut commands = Vec::new();
    let mut ranges = Vec::new();
    for (range, raw) in scan_tags(&text, "OPEN_ACCORDION") {
        if let Some(key) = canonical_panel_key(&raw)
            && let Some(command) = CommandKind::open_panel(key)
            && !commands.contains(&command)
        {
            commands.push(command);
        }
        ranges.push(range);
    }
    for (range, _) in scan_tags(&text, "HIGHLIGHT") {
        // Element highlighting is not exposed as a command yet.
        ranges.push(range);
    }
    ranges.sort_by_key(|range| range.start);
    let mut visible = String::with_capacity(text.len());
    let mut cursor = 0;
    for range in ranges {
        if range.start < cursor {
            continue;
        }
        visible.push_str(&text[cursor..range.start]);
        cursor = range.end;
    }
    visible.push_str(&text[cursor..]);
    (tidy_visible_text(&visible), commands)
}

fn tidy_visible_text(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut last_blank = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "|" || trimmed == "-" {
            continue;
        }
        let cleaned = trimmed.trim_end_matches('|').trim_end();
        if cleaned.is_empty() {
            if last_blank {
                continue;
            }
            last_blank = true;
        } else {
            last_blank = false;
        }
        lines.push(cleaned);
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Backend offline (fallback)
// ---------------------------------------------------------------------------

/// Offline placeholder backend: no model, only the local command catalog.
///
/// It streams its canned reply chunk by chunk so the UI exercises the same
/// loading/streaming/finished path the real backend uses.
#[derive(Default)]
struct StubBackend {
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
struct ChatSession {
    id: String,
    agent: String,
    model: String,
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
    events: Option<Receiver<AssistantEvent>>,
    cancel: Arc<AtomicBool>,
    /// Current turn was cancelled: its events are discarded until `Finished`.
    cancelled: bool,
    session: Arc<Mutex<Option<ChatSession>>>,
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
fn acquire_session(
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
fn session_matches(session: &ChatSession, agent: &str, model_ref: &str) -> bool {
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
fn chronological_assistant(messages: &[Value]) -> Vec<&Value> {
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
fn message_text(message: &Value) -> String {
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

fn message_has_pending_tools(message: &Value) -> bool {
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
fn turn_finished(message: &Value) -> bool {
    let finish = message
        .get("finish")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    matches!(finish, "stop" | "length" | "error") && !message_has_pending_tools(message)
}

fn finish_error(message: &Value) -> Option<String> {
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
fn tool_command(part: &Value) -> Option<CommandKind> {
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

// ---------------------------------------------------------------------------
// Estado del chat
// ---------------------------------------------------------------------------

/// Backend that produced the current turn (or that the next one would use).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BackendKind {
    #[default]
    Stub,
    OpenCode,
}

impl BackendKind {
    /// Real backend when the server runs; the offline stub is only a fallback.
    fn for_new_turn() -> Self {
        if plugin_runtime::server_running() {
            Self::OpenCode
        } else {
            Self::Stub
        }
    }
}

/// One model offered by the chat `/models` picker.
#[derive(Debug, Clone, Default)]
pub struct AssistantModelOption {
    pub name: String,
    pub reference: String,
    pub free: bool,
}

/// Everything the native chat window keeps between frames.
pub struct AssistantState {
    /// Chat speech bubble visible (the mascot is always on screen).
    pub open: bool,
    /// Bubble collapsed to its header.
    pub collapsed: bool,
    /// An assistant answer arrived while the bubble was closed.
    pub unread: bool,
    /// Dragged mascot position (top-left), captured while dragging: the
    /// single pinned-position source. Once set, the mascot stays here
    /// instead of following the window corner.
    pub pet_pinned_pos: Option<egui::Pos2>,
    /// Presented-frame time accumulated since the mascot visibility gate
    /// opened (engine `Ready` with no fresh OpenCode update running).
    /// The pet stays hidden for the 2 s spawn delay over this
    /// accumulation, then fades in over 1.2 s. Accumulated from capped
    /// per-frame deltas, never a wall-clock origin, so a stall between
    /// presented frames cannot skip the delay or the fade (clamped to
    /// delay + fade). `None` while the gate is closed, so a reopen
    /// restarts the full delay.
    pub pet_fade_elapsed: Option<Duration>,
    /// Last read of the launcher-written OpenCode update-status signal
    /// (`opencode-update-status.json` in the user data dir), cached by
    /// `assistant_chat`; `None` means absent/unreadable (no update).
    pub opencode_update_status: Option<rai_engine_core::platform::OpenCodeUpdateStatus>,
    /// Mtime of the update-status file at its last read, so an unchanged
    /// file is not re-read inside the 1 s refresh throttle.
    pub opencode_update_status_mtime: Option<SystemTime>,
    /// Last update-status check instant (the 1 s refresh throttle).
    pub opencode_update_status_checked_at: Option<Instant>,
    /// Spawn greeting dismissed (first mascot click, greeting click, or
    /// chat/settings opened): never shown again this session.
    pub greeting_dismissed: bool,
    /// Composer contents.
    pub input: String,
    /// Conversation bubbles, oldest first.
    pub messages: Vec<ChatMessage>,
    /// Current turn lifecycle.
    pub status: ChatStatus,
    /// Commands waiting for the user's confirmation, oldest first.
    pub proposals: VecDeque<CommandKind>,
    /// RAI-AGENT icon, loaded once per egui context.
    pub icon: Option<egui::TextureHandle>,
    /// RAI-AGENT thinking pose (turn in progress).
    pub icon_thinking: Option<egui::TextureHandle>,
    /// RAI-AGENT pointing pose (answer waiting while the bubble is closed).
    pub icon_pointing: Option<egui::TextureHandle>,
    /// Settings popup (gear in the bubble header) visible.
    pub settings_open: bool,
    /// Models fetched from the running server for the settings combo.
    pub settings_models: Vec<AssistantModelOption>,
    /// Model persisted in plugin preferences, mirrored for the combo.
    pub settings_selected_model: Option<String>,
    /// Whether an OpenCode Go credential is connected.
    pub settings_go_connected: bool,
    /// OpenCode Go token being typed in the settings popup.
    pub settings_token: String,
    /// A settings action (bootstrap/connect/server/…) is running.
    pub settings_busy: bool,
    /// Last settings failure shown in the popup.
    pub settings_error: Option<String>,
    /// Model catalog failure from the last bootstrap.
    pub settings_models_error: Option<String>,
    /// Bootstrap already attempted for the current settings-popup/picker
    /// opening (reset only when it closes, so a failure never re-fetches
    /// every frame; reopening retries).
    pub settings_bootstrap_attempted: bool,
    /// Server-running state at the previous frame (bootstrap re-arm on
    /// the false->true transition within an opening).
    pub server_was_running: bool,
    /// `/models` picker panel open inside the chat bubble.
    pub models_picker_open: bool,
    /// Manual chat-bubble size from edge dragging this session (kept
    /// across close/reopen; never cleared by picker/chat close paths).
    pub bubble_user_size: Option<egui::Vec2>,
    /// Composer text for which the `/models` autocomplete suggestion was
    /// dismissed with Esc (reappears only when the input changes).
    pub models_suggestion_dismissed_for: Option<String>,
    /// Composer should regain focus after the picker closes.
    pub composer_refocus: bool,
    stub: StubBackend,
    opencode: OpenCodeBackend,
    active: BackendKind,
}

impl Default for AssistantState {
    fn default() -> Self {
        Self {
            open: false,
            collapsed: false,
            unread: false,
            pet_pinned_pos: None,
            pet_fade_elapsed: None,
            opencode_update_status: None,
            opencode_update_status_mtime: None,
            opencode_update_status_checked_at: None,
            greeting_dismissed: false,
            input: String::new(),
            messages: Vec::new(),
            status: ChatStatus::Idle,
            proposals: VecDeque::new(),
            icon: None,
            icon_thinking: None,
            icon_pointing: None,
            settings_open: false,
            settings_models: Vec::new(),
            settings_selected_model: None,
            settings_go_connected: false,
            settings_token: String::new(),
            settings_busy: false,
            settings_error: None,
            settings_models_error: None,
            settings_bootstrap_attempted: false,
            server_was_running: false,
            models_picker_open: false,
            bubble_user_size: None,
            models_suggestion_dismissed_for: None,
            composer_refocus: false,
            stub: StubBackend::default(),
            opencode: OpenCodeBackend::default(),
            active: BackendKind::Stub,
        }
    }
}

impl AssistantState {
    /// Sends the composer contents and moves to the loading state.
    pub fn send(&mut self, locale: Locale) {
        if self.status.is_busy() {
            return;
        }
        let prompt = self.input.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        if prompt.chars().count() > MAX_PROMPT_CHARS {
            self.status = ChatStatus::Error(
                tr(locale, "The message is too long: shorten it and try again.").to_string(),
            );
            return;
        }
        let kind = BackendKind::for_new_turn();
        let result = match kind {
            BackendKind::Stub => self.stub.send(&prompt, locale),
            BackendKind::OpenCode => self.opencode.send(&prompt, locale),
        };
        match result {
            Ok(()) => {
                self.active = kind;
                self.input.clear();
                self.messages.push(ChatMessage {
                    role: Role::User,
                    text: prompt,
                    streaming: false,
                });
                self.trim_history();
                self.status = ChatStatus::Loading;
            }
            Err(error) => self.status = ChatStatus::Error(error),
        }
    }

    /// Drains backend events into the conversation state.
    pub fn poll(&mut self) {
        let events = match self.active {
            BackendKind::Stub => self.stub.poll(),
            BackendKind::OpenCode => self.opencode.poll(),
        };
        self.apply_events(events);
    }

    /// Interrupts the current turn and keeps whatever was streamed.
    pub fn cancel(&mut self) {
        match self.active {
            BackendKind::Stub => self.stub.cancel(),
            BackendKind::OpenCode => self.opencode.cancel(),
        }
        if let Some(message) = self.messages.last_mut().filter(|message| message.streaming) {
            message.streaming = false;
        }
        self.status = ChatStatus::Idle;
    }

    /// Closes the error banner without touching the history.
    pub fn dismiss_error(&mut self) {
        if matches!(self.status, ChatStatus::Error(_)) {
            self.status = ChatStatus::Idle;
        }
    }

    /// Applies a finished settings bootstrap (`assistant_settings` + models).
    pub fn apply_settings_bootstrap(&mut self, result: &Value) {
        self.settings_busy = false;
        let settings = result.get("settings").unwrap_or(&Value::Null);
        self.settings_selected_model = settings
            .get("selectedModel")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        self.settings_go_connected = settings
            .get("goConnected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            self.settings_models = result
                .get("models")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .map(|model| AssistantModelOption {
                            name: model
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            reference: model
                                .get("ref")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            free: model.get("free").and_then(Value::as_bool).unwrap_or(false),
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.settings_models_error = None;
        } else {
            // Fetch failed (e.g. server still starting): keep
            // settings_bootstrap_attempted=true so the open popup does not
            // re-request every frame. Closing the popup resets it; the
            // next open retries exactly once.
            self.settings_models.clear();
            self.settings_models_error = result
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| Some("Model catalog unavailable".to_string()));
        }
    }

    /// Clears the settings busy flag, recording the worker error when present.
    ///
    /// Returns `true` when the action reported success.
    pub fn finish_settings_action(&mut self, result: &Value) -> bool {
        self.settings_busy = false;
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            self.settings_error = None;
            true
        } else {
            self.settings_error = result
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| Some("Connection failed".to_string()));
            false
        }
    }

    /// Applies one batch of backend events (also the unit-test seam).
    fn apply_events(&mut self, events: Vec<AssistantEvent>) {
        for event in events {
            match event {
                AssistantEvent::Delta(delta) => {
                    if matches!(self.status, ChatStatus::Loading) {
                        self.status = ChatStatus::Streaming;
                    }
                    if let Some(message) =
                        self.messages.last_mut().filter(|message| message.streaming)
                    {
                        message.text.push_str(&delta);
                    } else {
                        self.messages.push(ChatMessage {
                            role: Role::Assistant,
                            text: delta,
                            streaming: true,
                        });
                        self.trim_history();
                    }
                }
                AssistantEvent::Command(command) => self.proposals.push_back(command),
                AssistantEvent::Finished(result) => {
                    self.finish_streaming_message();
                    let answered = self
                        .messages
                        .last()
                        .is_some_and(|message| message.role == Role::Assistant);
                    if answered && !self.open {
                        self.unread = true;
                    }
                    self.status = match result {
                        Ok(()) => ChatStatus::Idle,
                        Err(error) => ChatStatus::Error(error),
                    };
                }
            }
        }
    }

    /// Removes the oldest bubbles beyond [`MAX_MESSAGES`].
    fn trim_history(&mut self) {
        let excess = self.messages.len().saturating_sub(MAX_MESSAGES);
        if excess > 0 {
            self.messages.drain(..excess);
        }
    }

    /// Ends the streaming bubble and extracts command tags from the reply.
    fn finish_streaming_message(&mut self) {
        let Some(message) = self.messages.last_mut().filter(|message| message.streaming) else {
            return;
        };
        message.streaming = false;
        if message.role != Role::Assistant {
            return;
        }
        let (text, commands) = parse_reply(&message.text);
        message.text = text;
        self.proposals.extend(commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    fn drain(state: &mut AssistantState) {
        for _ in 0..200 {
            state.poll();
            if !state.status.is_busy() {
                break;
            }
        }
    }

    fn test_app() -> EditorApp {
        EditorApp::new(Cli::default())
    }

    #[test]
    fn reply_tags_are_split_from_the_visible_text() {
        let (text, commands) =
            parse_reply("Open the panel.\nOPEN_ACCORDION:scenes\nHIGHLIGHT:accordion-scenes");

        assert_eq!(text, "Open the panel.");
        assert_eq!(
            commands,
            vec![CommandKind::OpenPanel {
                key: "scenes".to_string()
            }]
        );
    }

    #[test]
    fn tags_are_found_anywhere_and_aliases_are_normalized() {
        let (text, commands) =
            parse_reply("Abre OPEN_ACCORDION=tools y también OPEN_ACCORDION:accordion-controls");

        assert_eq!(
            commands,
            vec![
                CommandKind::OpenPanel {
                    key: "herramientas".to_string()
                },
                CommandKind::OpenPanel {
                    key: "controles".to_string()
                }
            ]
        );
        assert!(!text.contains("OPEN_ACCORDION"));
    }

    #[test]
    fn thinking_blocks_are_never_displayed_or_executed() {
        let (text, commands) = parse_reply("<thinking>OPEN_ACCORDION:scenes</thinking>The answer.");
        assert_eq!(text, "The answer.");
        assert!(commands.is_empty());

        let (text, commands) = parse_reply("<redacted_thinking>secret</redacted_thinking>Hi");
        assert_eq!(text, "Hi");
        assert!(commands.is_empty());
    }

    #[test]
    fn unknown_tags_never_become_commands() {
        let (text, commands) = parse_reply("Hello\nOPEN_ACCORDION:shell");

        assert_eq!(text, "Hello");
        assert!(commands.is_empty());
    }

    #[test]
    fn stub_streams_a_reply_until_finished() {
        let mut state = AssistantState {
            input: "hello".to_string(),
            ..AssistantState::default()
        };

        state.send(Locale::parse("en"));
        assert_eq!(state.status, ChatStatus::Loading);

        drain(&mut state);
        assert_eq!(state.status, ChatStatus::Idle);
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[0].role, Role::User);
        assert_eq!(state.messages[1].role, Role::Assistant);
        assert!(!state.messages[1].text.is_empty());
        assert!(!state.messages[1].streaming);
    }

    #[test]
    fn cancel_keeps_the_streamed_text() {
        let mut state = AssistantState {
            input: "hello".to_string(),
            ..AssistantState::default()
        };
        state.send(Locale::parse("en"));
        state.poll();
        let streamed = state
            .messages
            .last()
            .expect("assistant bubble")
            .text
            .clone();
        assert!(!streamed.is_empty());

        state.cancel();

        let last = state.messages.last().expect("assistant bubble");
        assert_eq!(state.status, ChatStatus::Idle);
        assert_eq!(last.text, streamed);
        assert!(!last.streaming);
    }

    #[test]
    fn streaming_display_hides_thinking_and_tags_without_touching_the_raw_text() {
        let message = ChatMessage {
            role: Role::Assistant,
            text: "<thinking>secret</thinking>Hola OPEN_ACCORDION:scenes".to_string(),
            streaming: true,
        };

        assert_eq!(message.display_text(), "Hola");
        // The raw text is kept: the final parse still extracts the command.
        assert!(message.text.contains("OPEN_ACCORDION"));
        assert_eq!(
            parse_reply(&message.text).1,
            vec![CommandKind::OpenPanel {
                key: "scenes".to_string()
            }]
        );
    }

    #[test]
    fn typed_slash_open_is_not_intercepted() {
        // /open (and the other old typed commands) are just prompts now:
        // the stub answers offline and queues no proposal. Only /models
        // remains a user command, handled by the composer UI.
        let mut state = AssistantState {
            input: "/open scenes".to_string(),
            ..AssistantState::default()
        };

        state.send(Locale::parse("en"));
        drain(&mut state);

        assert!(state.proposals.is_empty());
        let last = state.messages.last().expect("assistant reply");
        assert!(last.text.contains("not connected"));
    }

    #[test]
    fn backend_errors_land_in_the_error_state() {
        let mut state = AssistantState::default();

        state.apply_events(vec![AssistantEvent::Finished(Err("boom".to_string()))]);

        assert_eq!(state.status, ChatStatus::Error("boom".to_string()));
    }

    #[test]
    fn forged_panel_keys_are_rejected() {
        let mut app = test_app();

        let result = CommandKind::OpenPanel {
            key: "shell".to_string(),
        }
        .apply(&mut app);

        assert!(result.is_err());
    }

    #[test]
    fn history_is_capped() {
        let mut state = AssistantState::default();
        for index in 0..MAX_MESSAGES + 20 {
            state.messages.push(ChatMessage {
                role: Role::User,
                text: index.to_string(),
                streaming: false,
            });
        }

        state.trim_history();

        assert_eq!(state.messages.len(), MAX_MESSAGES);
        assert_eq!(state.messages[0].text, "20");
    }

    #[test]
    fn poll_drains_the_worker_channel_and_stops_after_finish() {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender
            .send(AssistantEvent::Delta("hi".to_string()))
            .expect("delta");
        sender
            .send(AssistantEvent::Finished(Ok(())))
            .expect("finished");
        let mut backend = OpenCodeBackend {
            events: Some(receiver),
            ..OpenCodeBackend::default()
        };

        let events = backend.poll();

        assert_eq!(events.len(), 2);
        assert!(matches!(events[1], AssistantEvent::Finished(Ok(()))));
        assert!(backend.events.is_none());
    }

    fn chat_session() -> ChatSession {
        ChatSession {
            id: "ses_1".to_string(),
            agent: "rai-assistant".to_string(),
            model: "opencode/model".to_string(),
        }
    }

    #[test]
    fn session_is_reused_only_with_the_same_agent_and_model() {
        let session = chat_session();

        assert!(session_matches(&session, "rai-assistant", "opencode/model"));
        assert!(!session_matches(&session, "other-agent", "opencode/model"));
        assert!(!session_matches(
            &session,
            "rai-assistant",
            "opencode/other"
        ));
    }

    #[test]
    fn cancelling_discards_the_session_but_keeps_the_channel_until_finished() {
        let (_sender, receiver) = std::sync::mpsc::channel();
        let mut backend = OpenCodeBackend {
            events: Some(receiver),
            session: Arc::new(Mutex::new(Some(chat_session()))),
            ..OpenCodeBackend::default()
        };

        backend.cancel();

        assert!(backend.cancel.load(Ordering::Relaxed));
        assert!(backend.cancelled);
        // The worker may still be winding down: `send` must stay blocked.
        assert!(backend.events.is_some());
        assert!(backend.session.lock().expect("session").is_none());
    }

    #[test]
    fn send_is_rejected_while_a_cancelled_turn_is_still_alive() {
        let (_sender, receiver) = std::sync::mpsc::channel();
        let mut backend = OpenCodeBackend {
            events: Some(receiver),
            cancelled: true,
            ..OpenCodeBackend::default()
        };

        assert!(backend.send("hola", Locale::parse("en")).is_err());
    }

    #[test]
    fn poll_discards_events_from_a_cancelled_turn_until_finished() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut backend = OpenCodeBackend {
            events: Some(receiver),
            cancelled: true,
            ..OpenCodeBackend::default()
        };
        sender
            .send(AssistantEvent::Delta("late".to_string()))
            .expect("delta");

        assert!(backend.poll().is_empty());
        assert!(backend.events.is_some());

        sender
            .send(AssistantEvent::Finished(Err("Chat cancelled".to_string())))
            .expect("finished");

        assert!(backend.poll().is_empty());
        assert!(backend.events.is_none());
        assert!(!backend.cancelled);
    }

    #[test]
    fn a_cancelled_turn_never_acquires_a_session() {
        let slot = Mutex::new(None);
        let cancel = AtomicBool::new(true);

        let result = acquire_session(
            &slot,
            &cancel,
            "rai-assistant",
            "opencode",
            "model",
            "opencode/model",
        );

        assert!(result.is_err());
        assert!(slot.lock().expect("session").is_none());
    }

    #[test]
    fn turn_finishes_only_with_finish_and_no_pending_tools() {
        let done = json!({
            "id": "m1",
            "type": "assistant",
            "finish": "stop",
            "content": [{ "type": "text", "text": "hola" }]
        });
        assert_eq!(message_text(&done), "hola");
        assert!(turn_finished(&done));
        assert!(finish_error(&done).is_none());

        let pending = json!({
            "id": "m2",
            "type": "assistant",
            "finish": "tool-calls",
            "content": [{
                "type": "tool",
                "name": "rai_ui_open_accordion",
                "state": { "status": "running", "input": { "accordionKey": "scenes" } }
            }]
        });
        assert!(!turn_finished(&pending));
        assert!(message_has_pending_tools(&pending));
        assert_eq!(
            tool_command(&pending["content"][0]),
            Some(CommandKind::OpenPanel {
                key: "scenes".to_string()
            })
        );

        // tool-calls with every tool completed is NOT final: more steps
        // are coming (the stuck-turn bug: ending here dropped the answer).
        let tool_calls_done = json!({
            "id": "m2b",
            "type": "assistant",
            "finish": "tool-calls",
            "content": [{
                "type": "tool",
                "name": "read",
                "state": { "status": "completed", "input": { "path": "docs/ai/x.md" } }
            }]
        });
        assert!(!turn_finished(&tool_calls_done));
        assert!(!message_has_pending_tools(&tool_calls_done));
    }

    #[test]
    fn chronological_assistant_sorts_newest_first_wire_order() {
        // Live server shape: newest first, with idle/user interleaved.
        let messages = vec![
            json!({ "id": "m3", "type": "assistant", "time": { "created": 3000 } }),
            json!({ "id": "x1", "type": "idle", "time": { "created": 4000 } }),
            json!({ "id": "m2", "type": "assistant", "time": { "created": 2000 } }),
            json!({ "id": "u1", "type": "user", "time": { "created": 1000 } }),
            json!({ "id": "m1", "type": "assistant", "time": { "created": 1000 } }),
        ];

        let sorted = chronological_assistant(&messages);
        let ids: Vec<&str> = sorted
            .iter()
            .map(|m| m["id"].as_str().expect("id"))
            .collect();
        assert_eq!(ids, ["m1", "m2", "m3"]);
    }

    #[test]
    fn error_finish_reports_a_failure() {
        let message = json!({ "id": "m3", "type": "assistant", "finish": "error" });

        assert!(turn_finished(&message));
        assert!(finish_error(&message).is_some());

        let detailed = json!({
            "id": "m4",
            "type": "assistant",
            "finish": "error",
            "error": { "message": "model exploded" }
        });
        assert_eq!(finish_error(&detailed).as_deref(), Some("model exploded"));
    }

    #[test]
    fn settings_bootstrap_parses_models_and_connection() {
        let mut state = AssistantState {
            settings_busy: true,
            ..AssistantState::default()
        };

        state.apply_settings_bootstrap(&json!({
            "ok": true,
            "settings": { "selectedModel": "opencode-go/gpt-5", "goConnected": true },
            "models": [
                { "name": "Free One", "ref": "opencode/free-one", "free": true },
                { "name": "Paid One", "ref": "opencode-go/paid-one", "free": false },
            ],
        }));

        assert!(!state.settings_busy);
        assert_eq!(
            state.settings_selected_model.as_deref(),
            Some("opencode-go/gpt-5")
        );
        assert!(state.settings_go_connected);
        assert_eq!(state.settings_models.len(), 2);
        assert_eq!(state.settings_models[0].reference, "opencode/free-one");
        assert!(state.settings_models[0].free);
        assert!(!state.settings_models[1].free);
        assert!(state.settings_models_error.is_none());
    }

    #[test]
    fn settings_bootstrap_failure_clears_models() {
        let mut state = AssistantState {
            settings_bootstrap_attempted: true,
            ..AssistantState::default()
        };
        state.settings_models.push(AssistantModelOption {
            name: "Stale".to_string(),
            reference: "opencode/stale".to_string(),
            free: true,
        });

        state.apply_settings_bootstrap(&json!({
            "ok": false,
            "settings": { "selectedModel": null, "goConnected": false },
            "error": "boom",
        }));

        assert!(state.settings_models.is_empty());
        assert_eq!(state.settings_models_error.as_deref(), Some("boom"));
        // Failure keeps attempted=true: no per-frame retry storm while the
        // popup stays open (close resets it; reopen retries once).
        assert!(state.settings_bootstrap_attempted);
    }

    #[test]
    fn settings_action_finish_records_errors() {
        let mut state = AssistantState {
            settings_busy: true,
            ..AssistantState::default()
        };

        assert!(!state.finish_settings_action(&json!({ "ok": false, "error": "nope" })));
        assert!(!state.settings_busy);
        assert_eq!(state.settings_error.as_deref(), Some("nope"));

        state.settings_busy = true;
        assert!(state.finish_settings_action(&json!({ "ok": true })));
        assert!(state.settings_error.is_none());
    }
}
