use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::editor::cli::Locale;
use crate::editor::diagnostics;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime::{self, ProjectScope};

use super::backend::StubBackend;
use super::backend::protocol::ChatSession;
use super::persistence::{self, PersistedSession};
use super::{
    AssistantBackend, AssistantEvent, AssistantPermission, ChatMessage, ChatStatus, CommandKind,
    MAX_MESSAGES, MAX_PROMPT_CHARS, MessageDelivery, OpenCodeBackend, Role, parse_reply,
};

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
    /// opened (engine `Ready`).
    /// The pet stays hidden for the 2 s spawn delay over this
    /// accumulation, then fades in over 1.2 s. Accumulated from capped
    /// per-frame deltas, never a wall-clock origin, so a stall between
    /// presented frames cannot skip the delay or the fade (clamped to
    /// delay + fade). `None` while the gate is closed, so a reopen
    /// restarts the full delay.
    pub pet_fade_elapsed: Option<Duration>,
    /// Spawn greeting dismissed (first mascot click, greeting click, or
    /// chat/settings opened): never shown again this session.
    pub greeting_dismissed: bool,
    /// Composer contents.
    pub input: String,
    /// Conversation bubbles, oldest first.
    pub messages: Vec<ChatMessage>,
    /// Backend message id of the assistant bubble currently streaming.
    pub(super) streaming_message_id: Option<String>,
    /// Current turn lifecycle.
    pub status: ChatStatus,
    /// Commands waiting for the user's confirmation, oldest first.
    pub proposals: VecDeque<CommandKind>,
    /// OpenCode tool permissions waiting for the user's approval.
    pub permission_requests: Vec<AssistantPermission>,
    /// Permission scopes the user allowed for the rest of the current task.
    pub(super) permission_grants: Vec<&'static str>,
    /// Granted permissions waiting for their automatic `once` reply.
    pub(super) permission_auto_replies: VecDeque<AssistantPermission>,
    /// Auto-approved permission whose reply is currently in flight.
    pub(super) permission_auto_in_flight: Option<AssistantPermission>,
    /// A permission reply is in flight.
    pub permission_busy: bool,
    /// Last permission reply failure shown in the card.
    pub permission_error: Option<String>,
    /// Request the last permission error belongs to (cleared when it vanishes).
    pub(super) permission_error_request: Option<String>,
    /// Next editor-local id for a user message bubble.
    pub(super) next_local_id: u64,
    /// Colored waving-hand image for the empty-chat greeting.
    pub greeting_wave: Option<egui::TextureHandle>,
    /// RAI-AGENT icon, loaded once per egui context.
    pub icon: Option<egui::TextureHandle>,
    /// RAI-AGENT thinking pose (turn in progress).
    pub icon_thinking: Option<egui::TextureHandle>,
    /// RAI-AGENT pointing pose (answer waiting while the bubble is closed).
    pub icon_pointing: Option<egui::TextureHandle>,
    /// RAI-AGENT working pose (streaming deltas).
    pub icon_working: Option<egui::TextureHandle>,
    /// RAI-AGENT error pose (failed turn).
    pub icon_error: Option<egui::TextureHandle>,
    /// Settings popup (gear in the bubble header) visible.
    pub settings_open: bool,
    /// The gear was clicked with the settings window already open.
    pub settings_focus_requested: bool,
    /// Models fetched from the running server for the settings combo.
    pub settings_models: Vec<super::AssistantModelOption>,
    /// Model persisted in plugin preferences, mirrored for the combo.
    pub settings_selected_model: Option<String>,
    /// Whether an OpenCode Go credential is connected.
    pub settings_go_connected: bool,
    /// Whether an OpenCode account credential is connected.
    pub settings_opencode_connected: bool,
    /// Last settings connection poll dispatch instant.
    pub settings_connection_checked_at: Option<Instant>,
    /// A quiet settings connection poll is in flight.
    pub settings_connection_refreshing: bool,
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
    pub(super) stub: StubBackend,
    pub(super) opencode: OpenCodeBackend,
    pub(super) active: super::BackendKind,
    /// Project whose conversation this state belongs to (persisted sessions
    /// are only reattached for the same project).
    pub(super) project_scope: Option<ProjectScope>,
    /// The current project's persisted session was offered to the backend.
    pub(super) attach_started: bool,
    /// Persisted session waiting for the OpenCode server to be reachable.
    pub(super) pending_resume: Option<ChatSession>,
    /// Other projects' sessions were already asked to suspend this run.
    pub(super) others_suspended: bool,
    /// History from a reattached session has arrived (or none was pending).
    pub(super) history_loaded: bool,
    /// Index where messages created after a resume started begin; they are
    /// preserved when the server history arrives.
    pub(super) history_tail_start: Option<usize>,
}

impl Default for AssistantState {
    fn default() -> Self {
        Self {
            open: false,
            collapsed: false,
            unread: false,
            pet_pinned_pos: None,
            pet_fade_elapsed: None,
            greeting_dismissed: false,
            input: String::new(),
            messages: Vec::new(),
            streaming_message_id: None,
            status: ChatStatus::Idle,
            proposals: VecDeque::new(),
            permission_requests: Vec::new(),
            permission_grants: Vec::new(),
            permission_auto_replies: VecDeque::new(),
            permission_auto_in_flight: None,
            permission_busy: false,
            permission_error: None,
            permission_error_request: None,
            next_local_id: 1,
            greeting_wave: None,
            icon: None,
            icon_thinking: None,
            icon_pointing: None,
            icon_working: None,
            icon_error: None,
            settings_open: false,
            settings_focus_requested: false,
            settings_models: Vec::new(),
            settings_selected_model: None,
            settings_go_connected: false,
            settings_opencode_connected: false,
            settings_connection_checked_at: None,
            settings_connection_refreshing: false,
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
            project_scope: None,
            attach_started: false,
            pending_resume: None,
            others_suspended: false,
            history_loaded: true,
            history_tail_start: None,
        }
    }
}

/// Tool families sharing one approval for the current task.
fn permission_scope(action: &str) -> Option<&'static str> {
    match action {
        "rai_engine_agent_camera" | "rai_engine_screenshot" => Some("camera"),
        _ if action.starts_with("playwright_") => Some("playwright"),
        _ => None,
    }
}

impl AssistantState {
    /// Keeps the chat bound to `project_dir`: a saved project restores its
    /// own main session when the server is reachable, a new project gets an
    /// ephemeral conversation, and switching projects drops the old one after
    /// suspending its agents. Called every frame (cheap when unchanged).
    pub fn sync_project(&mut self, project_dir: Option<&Path>, server_running: bool) {
        let desired = match project_dir {
            Some(dir) => ProjectScope::for_project(Some(dir)),
            None => match self.project_scope.as_ref() {
                Some(scope) if !scope.durable => scope.clone(),
                _ => {
                    let active = plugin_runtime::active_scope();
                    if active.durable {
                        ProjectScope::for_project(None)
                    } else {
                        active
                    }
                }
            },
        };
        match self.project_scope.clone() {
            None => self.init_scope(desired),
            Some(current) if current.key == desired.key => {}
            Some(current) if !current.durable && desired.durable => self.migrate_scope(desired),
            Some(_) => self.switch_scope(desired),
        }
        let Some(scope) = self.project_scope.clone() else {
            return;
        };
        if server_running && !self.attach_started {
            self.attach_started = true;
            if let Some(chat) = self.pending_resume.take() {
                self.history_tail_start = Some(self.messages.len());
                self.history_loaded = false;
                if self.opencode.attach(chat.clone(), scope.clone()) {
                    self.active = BackendKind::OpenCode;
                } else {
                    self.pending_resume = Some(chat);
                    self.attach_started = false;
                }
            } else {
                self.history_loaded = true;
            }
        }
        if server_running && !self.others_suspended {
            self.others_suspended = true;
            let key = scope.key.clone();
            let _ = std::thread::Builder::new()
                .name("rai-assistant-suspend".to_string())
                .spawn(move || super::backend::suspend_other_projects(&key));
        }
    }

    fn init_scope(&mut self, scope: ProjectScope) {
        self.project_scope = Some(scope.clone());
        plugin_runtime::set_active_scope(scope.clone());
        self.opencode.set_scope(scope.clone());
        self.attach_started = false;
        self.others_suspended = false;
        self.history_loaded = true;
        self.history_tail_start = None;
        self.pending_resume = load_persisted_session(&scope);
    }

    fn migrate_scope(&mut self, scope: ProjectScope) {
        self.project_scope = Some(scope.clone());
        plugin_runtime::set_active_scope(scope.clone());
        self.opencode.set_scope(scope.clone());
        crate::editor::mcp::publish_for_active_scope();
        let chat_id = if let Some(chat) = self.opencode.current_session() {
            if let Some(record) = PersistedSession::new(&scope, &chat.id, &chat.agent, &chat.model)
            {
                let _ = persistence::save_for_scope(&scope, &record);
            }
            Some(chat.id)
        } else {
            None
        };
        let target = scope.clone();
        let _ = std::thread::Builder::new()
            .name("rai-assistant-migrate".to_string())
            .spawn(move || {
                let _ = plugin_runtime::prepare_active_workspace();
                let Some(chat_id) = chat_id else {
                    return;
                };
                let workspace = plugin_runtime::workspace_dir_for_scope(&target);
                let _ = plugin_runtime::assistant_api(
                    &format!("/api/session/{chat_id}/move"),
                    "POST",
                    Some(serde_json::json!({
                        "directory": workspace.to_string_lossy(),
                    })),
                );
                let _ = plugin_runtime::assistant_api(
                    &format!("/api/session/{chat_id}"),
                    "PATCH",
                    Some(serde_json::json!({
                        "metadata": { "raiProject": target.key },
                    })),
                );
            });
        self.pending_resume = None;
        self.attach_started = true;
        self.others_suspended = false;
        self.history_loaded = true;
        self.history_tail_start = None;
    }

    fn switch_scope(&mut self, scope: ProjectScope) {
        if let Some(chat) = self.opencode.current_session() {
            let id = chat.id;
            let _ = std::thread::Builder::new()
                .name("rai-assistant-detach".to_string())
                .spawn(move || super::backend::interrupt_session_tree(&id));
        }
        self.opencode.discard_pending_async();
        self.cancel();
        self.opencode.reset_session();
        self.opencode = OpenCodeBackend::default();
        self.opencode.set_scope(scope.clone());
        self.project_scope = Some(scope.clone());
        plugin_runtime::set_active_scope(scope.clone());
        crate::editor::mcp::publish_for_active_scope();
        let _ = std::thread::Builder::new()
            .name("rai-assistant-workspace".to_string())
            .spawn(plugin_runtime::prepare_active_workspace);
        self.messages.clear();
        self.proposals.clear();
        self.clear_task_permissions();
        self.streaming_message_id = None;
        self.status = ChatStatus::Idle;
        self.unread = false;
        self.pending_resume = None;
        self.attach_started = false;
        self.others_suspended = false;
        self.history_loaded = true;
        self.history_tail_start = None;
        self.active = BackendKind::for_new_turn();
        self.pending_resume = load_persisted_session(&scope);
    }

    /// Starts a clean conversation for the current project: clears the
    /// visible bubbles, forgets the server session and its persisted handle.
    pub fn new_chat(&mut self) {
        if let Some(scope) = self.project_scope.as_ref() {
            persistence::clear_for_scope(scope);
        }
        self.opencode.discard_pending_async();
        self.opencode.reset_session();
        self.stub.cancel();
        self.messages.clear();
        self.proposals.clear();
        self.clear_task_permissions();
        self.streaming_message_id = None;
        self.status = ChatStatus::Idle;
        self.unread = false;
        self.pending_resume = None;
        self.history_tail_start = None;
        self.history_loaded = true;
        self.attach_started = true;
    }

    /// Gives the backend worker a way to wake egui when events are ready, so
    /// background replies arrive even when the UI is idle.
    pub fn set_repaint_context(&mut self, ctx: &egui::Context) {
        self.opencode.set_repaint_context(ctx);
    }

    /// Whether a persistent backend worker can emit background events.
    pub fn has_background_worker(&self) -> bool {
        matches!(self.active, BackendKind::OpenCode) && self.opencode.worker_alive()
    }

    /// Sends the composer contents. While a turn is already running the
    /// message is queued (pending until the server delivers it) and remains
    /// cancellable from its bubble.
    pub fn send(&mut self, locale: Locale) {
        self.send_via(BackendKind::for_new_turn(), locale);
    }

    pub(super) fn send_via(&mut self, kind: BackendKind, locale: Locale) {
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
        if !self.history_loaded && self.history_tail_start.is_none() {
            self.history_tail_start = Some(self.messages.len());
        }
        let was_busy = self.status.is_busy();
        if !was_busy {
            self.clear_task_permission_grants();
        }
        let local_id = self.next_local_id;
        self.next_local_id = self.next_local_id.wrapping_add(1);
        self.permission_error = None;
        self.permission_error_request = None;
        let result = match kind {
            BackendKind::Stub => self.stub.send(local_id, &prompt, locale),
            BackendKind::OpenCode => self.opencode.send(local_id, &prompt, locale),
        };
        match result {
            Ok(()) => {
                self.active = kind;
                self.input.clear();
                self.messages.push(ChatMessage {
                    role: Role::User,
                    text: prompt,
                    streaming: false,
                    delivery: if kind == BackendKind::OpenCode {
                        MessageDelivery::Pending
                    } else {
                        MessageDelivery::Received
                    },
                    local_id: Some(local_id),
                    server_message_id: None,
                });
                self.trim_history();
                if !was_busy {
                    self.status = ChatStatus::Loading;
                }
            }
            Err(error) => self.status = ChatStatus::Error(error),
        }
    }

    /// Cancels one queued user message that the server has not delivered yet.
    pub fn cancel_pending_message(&mut self, local_id: u64) {
        match self.active {
            BackendKind::Stub => self.stub.cancel_pending(local_id),
            BackendKind::OpenCode => self.opencode.cancel_pending(local_id),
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

    /// Interrupts the main session's current turn and keeps whatever was
    /// streamed plus the session itself (next message continues the chat).
    /// Subagents keep running, so their pending permission cards are retained.
    pub fn cancel(&mut self) {
        let main_session = self.opencode.current_session().map(|chat| chat.id);
        match self.active {
            BackendKind::Stub => self.stub.cancel(),
            BackendKind::OpenCode => self.opencode.cancel(),
        }
        if let Some(message) = self.messages.last_mut().filter(|message| message.streaming) {
            message.streaming = false;
        }
        self.streaming_message_id = None;
        if let Some(main_session) = main_session {
            self.permission_requests
                .retain(|request| request.session_id != main_session);
        }
        self.clear_task_permission_grants();
        if self.permission_requests.is_empty() {
            self.permission_busy = false;
            self.permission_error = None;
            self.permission_error_request = None;
        } else {
            self.clear_orphan_permission_error();
        }
        self.status = ChatStatus::Idle;
    }

    /// Allows a permission action that grants a scope until the task ends.
    /// Pending requests covered by the grant are auto-answered too.
    pub fn grant_permission_for_task(&mut self, action: &str) {
        let Some(scope) = permission_scope(action) else {
            return;
        };
        if !self.permission_grants.contains(&scope) {
            self.permission_grants.push(scope);
        }
        let mut queued = VecDeque::new();
        self.permission_requests.retain(|pending| {
            if permission_scope(&pending.action) == Some(scope) {
                queued.push_back(pending.clone());
                false
            } else {
                true
            }
        });
        for pending in queued {
            if !self.permission_pending_or_queued(&pending.request_id) {
                self.permission_auto_replies.push_back(pending);
            }
        }
    }

    /// Takes the next granted permission to auto-reply, one at a time.
    pub fn take_auto_permission_reply(&mut self) -> Option<AssistantPermission> {
        if self.permission_busy {
            return None;
        }
        let permission = self.permission_auto_replies.pop_front()?;
        self.permission_auto_in_flight = Some(permission.clone());
        Some(permission)
    }

    /// Applies a finished `permission_reply` worker result.
    pub fn finish_permission_reply(&mut self, request_id: &str, error: Option<String>) {
        self.permission_busy = false;
        let auto_in_flight = self
            .permission_auto_in_flight
            .as_ref()
            .is_some_and(|pending| request_id.is_empty() || pending.request_id == request_id);
        if let Some(error) = error {
            let card_exists = request_id.is_empty()
                || self
                    .permission_requests
                    .iter()
                    .any(|pending| pending.request_id == request_id);
            if card_exists {
                self.permission_error = Some(error);
                self.permission_error_request =
                    (!request_id.is_empty()).then(|| request_id.to_string());
            }
            if auto_in_flight
                && let Some(pending) = self.permission_auto_in_flight.take()
                && !self
                    .permission_requests
                    .iter()
                    .any(|request| request.request_id == pending.request_id)
            {
                self.permission_requests.insert(0, pending);
            }
            return;
        }
        self.permission_error = None;
        self.permission_error_request = None;
        if !request_id.is_empty() {
            self.permission_requests
                .retain(|pending| pending.request_id != request_id);
        }
        if auto_in_flight {
            self.permission_auto_in_flight = None;
        }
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
        self.apply_connection_settings(settings);
        self.settings_connection_checked_at = Some(Instant::now());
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

    /// Applies the live connection flags from a settings bootstrap or poll.
    pub fn apply_connection_settings(&mut self, settings: &Value) {
        self.settings_go_connected = settings
            .get("goConnected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.settings_opencode_connected = settings
            .get("opencodeConnected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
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
    pub(super) fn apply_events(&mut self, events: Vec<AssistantEvent>) {
        for event in events {
            match event {
                AssistantEvent::Delta(delta) => {
                    if !self.status.is_busy() {
                        // Background work (e.g. a subagent report waking the
                        // parent) can start a new reply while the chat is idle.
                        self.status = ChatStatus::Streaming;
                    }
                    if let Some(message) = self
                        .messages
                        .last_mut()
                        .filter(|message| message.streaming && message.role == Role::Assistant)
                    {
                        message.text.push_str(&delta);
                    } else {
                        self.finish_streaming_message();
                        self.streaming_message_id = None;
                        self.messages.push(ChatMessage {
                            role: Role::Assistant,
                            text: delta,
                            streaming: true,
                            delivery: MessageDelivery::Received,
                            local_id: None,
                            server_message_id: None,
                        });
                        self.trim_history();
                    }
                }
                AssistantEvent::MessageDelta { message_id, text } => {
                    diagnostics::breadcrumb(
                        "assistant",
                        format!("event message_delta id={message_id} bytes={}", text.len()),
                    );
                    if !self.status.is_busy() {
                        self.status = ChatStatus::Streaming;
                    }
                    // One server message is one bubble: match by its server id
                    // even after the bubble was finalized/history-reloaded so
                    // a late tail extends the same bubble instead of splitting.
                    let existing = self.messages.iter().rposition(|message| {
                        message.role == Role::Assistant
                            && message.server_message_id.as_deref() == Some(message_id.as_str())
                    });
                    if let Some(index) = existing {
                        let message = &mut self.messages[index];
                        message.text.push_str(&text);
                        message.streaming = true;
                        self.streaming_message_id = Some(message_id);
                    } else {
                        self.finish_streaming_message();
                        self.streaming_message_id = Some(message_id.clone());
                        self.messages.push(ChatMessage {
                            role: Role::Assistant,
                            text,
                            streaming: true,
                            delivery: MessageDelivery::Received,
                            local_id: None,
                            server_message_id: Some(message_id),
                        });
                        self.trim_history();
                    }
                }
                AssistantEvent::PermissionRequest(request) => {
                    diagnostics::breadcrumb(
                        "assistant",
                        format!("event permission action={}", request.action),
                    );
                    if self.permission_error_request.as_deref() == Some(request.request_id.as_str())
                    {
                        self.permission_error = None;
                        self.permission_error_request = None;
                    }
                    if self.permission_granted(&request.action) {
                        diagnostics::breadcrumb(
                            "assistant",
                            format!("event permission auto-allow action={}", request.action),
                        );
                        if !self.permission_pending_or_queued(&request.request_id) {
                            self.permission_auto_replies.push_back(request);
                        }
                    } else if !self
                        .permission_requests
                        .iter()
                        .any(|pending| pending.request_id == request.request_id)
                    {
                        self.permission_requests.push(request);
                    }
                }
                AssistantEvent::PermissionResolved {
                    session_id,
                    request_id,
                } => {
                    self.permission_requests.retain(|pending| {
                        pending.request_id != request_id || pending.session_id != session_id
                    });
                    self.permission_auto_replies.retain(|pending| {
                        pending.request_id != request_id || pending.session_id != session_id
                    });
                    if self
                        .permission_auto_in_flight
                        .as_ref()
                        .is_some_and(|pending| {
                            pending.request_id == request_id && pending.session_id == session_id
                        })
                    {
                        self.permission_auto_in_flight = None;
                    }
                    if self.permission_error_request.as_deref() == Some(request_id.as_str())
                        || self.permission_requests.is_empty()
                    {
                        self.permission_error = None;
                        self.permission_error_request = None;
                    }
                    if self.permission_requests.is_empty() {
                        self.permission_busy = false;
                    }
                }
                AssistantEvent::UserMessageState { local_id, state } => {
                    if let Some(message) = self
                        .messages
                        .iter_mut()
                        .find(|message| message.local_id == Some(local_id))
                    {
                        message.delivery = state;
                    }
                    if state == MessageDelivery::Cancelled {
                        self.messages.retain(|message| {
                            !(message.local_id == Some(local_id)
                                && message.delivery == MessageDelivery::Cancelled)
                        });
                    }
                }
                AssistantEvent::SessionActive(running) => {
                    if running {
                        if !self.status.is_busy() {
                            self.status = ChatStatus::Loading;
                        }
                    } else {
                        self.finish_streaming_message();
                        if self.status.is_busy() {
                            self.status = ChatStatus::Idle;
                        }
                    }
                }
                AssistantEvent::History(messages) => {
                    let tail = match self.history_tail_start.take() {
                        Some(start) if start <= self.messages.len() => {
                            self.messages.split_off(start)
                        }
                        _ => Vec::new(),
                    };
                    self.messages = messages;
                    self.messages.extend(tail);
                    self.streaming_message_id = self
                        .messages
                        .last()
                        .filter(|message| message.streaming)
                        .and_then(|message| message.server_message_id.clone());
                    self.history_loaded = true;
                    self.trim_history();
                }
                AssistantEvent::Finished(result) => {
                    diagnostics::breadcrumb(
                        "assistant",
                        match &result {
                            Ok(()) => "event finished ok".to_string(),
                            Err(error) => {
                                format!("event finished error chars={}", error.chars().count())
                            }
                        },
                    );
                    self.finish_streaming_message();
                    // Only the main session's cards end with its turn;
                    // subagent cards survive until their request disappears.
                    let main_session = self.opencode.current_session().map(|chat| chat.id);
                    if let Some(main_session) = main_session {
                        self.permission_requests
                            .retain(|pending| pending.session_id != main_session);
                    } else {
                        self.permission_requests.clear();
                    }
                    self.clear_task_permission_grants();
                    if self.permission_requests.is_empty() {
                        self.permission_busy = false;
                        self.permission_error = None;
                        self.permission_error_request = None;
                    } else {
                        self.clear_orphan_permission_error();
                    }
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

    fn permission_granted(&self, action: &str) -> bool {
        permission_scope(action).is_some_and(|scope| self.permission_grants.contains(&scope))
    }

    fn permission_pending_or_queued(&self, request_id: &str) -> bool {
        self.permission_requests
            .iter()
            .chain(self.permission_auto_replies.iter())
            .chain(self.permission_auto_in_flight.iter())
            .any(|pending| pending.request_id == request_id)
    }

    fn clear_task_permission_grants(&mut self) {
        self.permission_grants.clear();
        self.permission_auto_replies.clear();
        self.permission_auto_in_flight = None;
    }

    fn clear_task_permissions(&mut self) {
        self.permission_requests.clear();
        self.clear_task_permission_grants();
        self.permission_busy = false;
        self.permission_error = None;
        self.permission_error_request = None;
    }

    fn clear_orphan_permission_error(&mut self) {
        let Some(request_id) = self.permission_error_request.as_deref() else {
            return;
        };
        let still_present = self
            .permission_requests
            .iter()
            .chain(self.permission_auto_replies.iter())
            .chain(self.permission_auto_in_flight.iter())
            .any(|pending| pending.request_id == request_id);
        if !still_present {
            self.permission_error = None;
            self.permission_error_request = None;
        }
    }

    /// Removes the oldest bubbles beyond [`MAX_MESSAGES`].
    pub(super) fn trim_history(&mut self) {
        let excess = self.messages.len().saturating_sub(MAX_MESSAGES);
        if excess > 0 {
            self.messages.drain(..excess);
        }
    }

    /// Ends every streaming bubble and extracts command tags from the replies.
    fn finish_streaming_message(&mut self) {
        let mut commands = Vec::new();
        for message in &mut self.messages {
            if !message.streaming {
                continue;
            }
            message.streaming = false;
            if message.role != Role::Assistant {
                continue;
            }
            let (text, parsed) = parse_reply(&message.text);
            message.text = text;
            commands.extend(parsed);
        }
        self.proposals.extend(commands);
        self.streaming_message_id = None;
    }
}

fn load_persisted_session(scope: &ProjectScope) -> Option<ChatSession> {
    let record = persistence::load_for_scope(scope)?;
    Some(ChatSession {
        id: record.session_id,
        agent: record.agent,
        model: record.model,
    })
}
