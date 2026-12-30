use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::editor::cli::Locale;
use crate::editor::diagnostics;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;

use super::backend::StubBackend;
use super::{
    AssistantBackend, AssistantEvent, AssistantPermission, ChatMessage, ChatStatus, CommandKind,
    MAX_MESSAGES, MAX_PROMPT_CHARS, OpenCodeBackend, Role, parse_reply,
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
    /// Backend message id of the assistant bubble currently streaming.
    pub(super) streaming_message_id: Option<String>,
    /// Current turn lifecycle.
    pub status: ChatStatus,
    /// Commands waiting for the user's confirmation, oldest first.
    pub proposals: VecDeque<CommandKind>,
    /// OpenCode tool permissions waiting for the user's approval.
    pub permission_requests: Vec<AssistantPermission>,
    /// Permission scopes the user allowed for the rest of the current task.
    permission_grants: Vec<&'static str>,
    /// Granted permissions waiting for their automatic `once` reply.
    permission_auto_replies: VecDeque<AssistantPermission>,
    /// Auto-approved permission whose reply is currently in flight.
    permission_auto_in_flight: Option<AssistantPermission>,
    /// A permission reply is in flight.
    pub permission_busy: bool,
    /// Last permission reply failure shown in the card.
    pub permission_error: Option<String>,
    /// RAI-AGENT icon, loaded once per egui context.
    pub icon: Option<egui::TextureHandle>,
    /// RAI-AGENT thinking pose (turn in progress).
    pub icon_thinking: Option<egui::TextureHandle>,
    /// RAI-AGENT pointing pose (answer waiting while the bubble is closed).
    pub icon_pointing: Option<egui::TextureHandle>,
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
    /// Last rendered bubble height, used to keep the bubble bottom-anchored
    /// while its auto height changes.
    pub(crate) bubble_rendered_height: Option<f32>,
    /// Composer text for which the `/models` autocomplete suggestion was
    /// dismissed with Esc (reappears only when the input changes).
    pub models_suggestion_dismissed_for: Option<String>,
    /// Composer should regain focus after the picker closes.
    pub composer_refocus: bool,
    pub(super) stub: StubBackend,
    pub(super) opencode: OpenCodeBackend,
    pub(super) active: super::BackendKind,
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
            streaming_message_id: None,
            status: ChatStatus::Idle,
            proposals: VecDeque::new(),
            permission_requests: Vec::new(),
            permission_grants: Vec::new(),
            permission_auto_replies: VecDeque::new(),
            permission_auto_in_flight: None,
            permission_busy: false,
            permission_error: None,
            icon: None,
            icon_thinking: None,
            icon_pointing: None,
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
            bubble_rendered_height: None,
            models_suggestion_dismissed_for: None,
            composer_refocus: false,
            stub: StubBackend::default(),
            opencode: OpenCodeBackend::default(),
            active: BackendKind::Stub,
        }
    }
}

/// Camera-like tools share one approval for the current task.
fn permission_scope(action: &str) -> Option<&'static str> {
    matches!(action, "rai_engine_agent_camera" | "rai_engine_screenshot").then_some("camera")
}

impl AssistantState {
    /// Sends the composer contents. While a turn is already running the
    /// message is steered into it (the chat never locks the user out), so the
    /// existing busy state stays until the agent reports idle.
    pub fn send(&mut self, locale: Locale) {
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
        let was_busy = self.status.is_busy();
        if !was_busy {
            self.clear_task_permission_grants();
        }
        let kind = BackendKind::for_new_turn();
        self.permission_error = None;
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
                if !was_busy {
                    self.status = ChatStatus::Loading;
                }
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
        self.streaming_message_id = None;
        self.clear_task_permissions();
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
            self.permission_error = Some(error);
            if auto_in_flight {
                if let Some(pending) = self.permission_auto_in_flight.take()
                    && !self
                        .permission_requests
                        .iter()
                        .any(|request| request.request_id == pending.request_id)
                {
                    self.permission_requests.insert(0, pending);
                }
            }
            return;
        }
        self.permission_error = None;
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
                    let same_message =
                        self.streaming_message_id.as_deref() == Some(message_id.as_str());
                    if same_message
                        && let Some(message) = self
                            .messages
                            .last_mut()
                            .filter(|message| message.streaming && message.role == Role::Assistant)
                    {
                        message.text.push_str(&text);
                    } else {
                        // Each backend assistant message is its own box: a new
                        // progress update never extends the previous reply.
                        self.finish_streaming_message();
                        self.streaming_message_id = Some(message_id);
                        self.messages.push(ChatMessage {
                            role: Role::Assistant,
                            text,
                            streaming: true,
                        });
                        self.trim_history();
                    }
                }
                AssistantEvent::PermissionRequest(request) => {
                    diagnostics::breadcrumb(
                        "assistant",
                        format!("event permission action={}", request.action),
                    );
                    self.permission_error = None;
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
                AssistantEvent::Finished(result) => {
                    diagnostics::breadcrumb(
                        "assistant",
                        match &result {
                            Ok(()) => "event finished ok".to_string(),
                            Err(error) => format!("event finished error={error}"),
                        },
                    );
                    self.finish_streaming_message();
                    self.clear_task_permissions();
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
