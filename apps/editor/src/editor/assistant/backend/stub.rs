use std::collections::VecDeque;

use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;

use super::super::{AssistantBackend, AssistantEvent};

/// Offline placeholder backend: no model, only the local command catalog.
///
/// It streams its canned reply chunk by chunk so the UI exercises the same
/// loading/streaming/finished path the real backend uses.
#[derive(Default)]
pub(crate) struct StubBackend {
    deltas: VecDeque<String>,
    events: VecDeque<AssistantEvent>,
    active: bool,
}

impl AssistantBackend for StubBackend {
    fn send(&mut self, _local_id: u64, _prompt: &str, locale: Locale) -> Result<(), String> {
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

    fn cancel_pending(&mut self, _local_id: u64) {}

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
