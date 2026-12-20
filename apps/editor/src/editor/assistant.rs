//! RAI-AGENT chat state, backends and the safe command catalog.
//!
//! # Backend boundary
//!
//! The UI never performs HTTP requests or spawns processes by itself: it drives
//! an [`AssistantBackend`] with `send`  `poll`  `cancel`. Two implementations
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

mod backend;
mod commands;
mod state;
#[cfg(test)]
mod tests;
mod types;

pub use backend::OpenCodeBackend;
pub use commands::{CommandKind, canonical_panel_key, panel_title, parse_reply, strip_thinking};
pub use state::{AssistantModelOption, AssistantState, BackendKind};
pub use types::{
    AssistantBackend, AssistantEvent, ChatMessage, ChatStatus, MAX_MESSAGES, MAX_PROMPT_CHARS,
    PANEL_KEYS, Role,
};
