use crate::editor::cli::Locale;

use super::parse_reply;

/// Cap on retained chat bubbles; the oldest turn is dropped first.
pub const MAX_MESSAGES: usize = 200;

/// Longest user prompt accepted by the chat.
pub const MAX_PROMPT_CHARS: usize = 8_000;

/// Canonical panel keys documented for the assistant (`OPEN_ACCORDION:<key>`).
///
/// `tools`/`controls` and `accordion-<key>` spellings are aliases normalized by
/// [`canonical_panel_key`]; they never reach the catalog as raw values.
pub const PANEL_KEYS: [&str; 9] = [
    "scenes",
    "resources",
    "entities",
    "ui",
    "herramientas",
    "controles",
    "camera",
    "mundo",
    "git",
];

/// Who wrote a chat bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// Whether the server has taken a user message yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MessageDelivery {
    #[default]
    Received,
    /// Queued (editor or server inbox) until the server delivers it, cancellable.
    Pending,
    /// The server or the editor removed it before delivery.
    Cancelled,
    /// The server rejected the send.
    Failed,
}

/// One bubble in the conversation history.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
    /// Assistant bubble that is still receiving deltas.
    pub streaming: bool,
    /// Delivery state of a user bubble (assistant bubbles are `Received`).
    pub delivery: MessageDelivery,
    /// Editor-local id correlating a user bubble with backend delivery events.
    pub local_id: Option<u64>,
    /// Server message id; a late tail of the same message updates this bubble.
    pub server_message_id: Option<String>,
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

/// Pending user approval requested by the OpenCode server for a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantPermission {
    pub session_id: String,
    pub request_id: String,
    pub action: String,
    pub resources: Vec<String>,
}

/// Event produced by an [`AssistantBackend`] poll.
#[derive(Debug, Clone)]
pub enum AssistantEvent {
    /// Append text to the streaming assistant bubble.
    Delta(String),
    /// Append text to one assistant message; a new id starts a new bubble.
    MessageDelta { message_id: String, text: String },
    /// A tool call is waiting for the user's approval.
    PermissionRequest(AssistantPermission),
    /// A previously pending permission request no longer exists on the server.
    PermissionResolved {
        session_id: String,
        request_id: String,
    },
    /// Delivery state changed for a queued user message.
    UserMessageState {
        local_id: u64,
        state: MessageDelivery,
    },
    /// The main session's agent is running (authoritative server status).
    SessionActive(bool),
    /// Full conversation loaded from a reattached server session.
    History(Vec<ChatMessage>),
    /// The turn ended: `Ok` normally, `Err` with the backend error.
    Finished(Result<(), String>),
}

/// Boundary between the chat UI and whatever runs the model.
///
/// Implementations must be non-blocking: `send` queues the turn and `poll`
/// returns the events produced since the previous call. The UI owns the state
/// machine, so a backend never touches [`EditorApp`] directly.
pub trait AssistantBackend {
    /// Queues one user turn identified by an editor-local id.
    fn send(&mut self, local_id: u64, prompt: &str, locale: Locale) -> Result<(), String>;
    /// Cancels a queued user message that has not been received by the server.
    fn cancel_pending(&mut self, local_id: u64);
    /// Drains the events produced since the last poll.
    fn poll(&mut self) -> Vec<AssistantEvent>;
    /// Interrupts the current turn, if any.
    fn cancel(&mut self);
}
