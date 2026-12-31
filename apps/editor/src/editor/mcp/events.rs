use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::caps;

const MAX_EVENTS: usize = 500;
const DEFAULT_LIMIT: usize = 30;
/// Serialized payload ceiling: MCP clients truncate around 11 KB.
pub(crate) const MAX_PAGE_BYTES: usize = 8_000;

#[derive(Debug, Clone)]
struct Entry {
    seq: u64,
    value: Value,
}

#[derive(Debug)]
struct EventLogInner {
    next_seq: u64,
    entries: VecDeque<Entry>,
}

pub(crate) struct EventLog {
    inner: Mutex<EventLogInner>,
    changed: Condvar,
}

#[derive(Debug, Clone)]
pub(crate) struct WaitOutcome {
    pub matched: Option<Value>,
    pub timed_out: bool,
}

impl EventLog {
    pub(crate) fn new() -> Self {
        Self {
            inner: Mutex::new(EventLogInner {
                next_seq: 1,
                entries: VecDeque::with_capacity(MAX_EVENTS),
            }),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn record(&self, value: Value) {
        if should_skip(&value) {
            return;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let seq = inner.next_seq;
        inner.next_seq = inner.next_seq.saturating_add(1);
        if inner.entries.len() == MAX_EVENTS {
            inner.entries.pop_front();
        }
        inner.entries.push_back(Entry { seq, value });
        drop(inner);
        self.changed.notify_all();
    }

    pub(crate) fn current_seq(&self) -> u64 {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner.next_seq.saturating_sub(1)
    }

    pub(crate) fn snapshot(
        &self,
        after_seq: u64,
        limit: usize,
        event_filter: Option<&str>,
    ) -> Value {
        let limit = limit.clamp(1, MAX_EVENTS);
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let latest_seq = inner.next_seq.saturating_sub(1);
        let mut matched: Vec<Value> = Vec::new();
        for entry in inner.entries.iter() {
            if entry.seq <= after_seq {
                continue;
            }
            if let Some(filter) = event_filter
                && entry.value.get("event").and_then(Value::as_str) != Some(filter)
            {
                continue;
            }
            matched.push(with_seq(&entry.value, entry.seq));
        }
        let total = matched.len();
        let start = total.saturating_sub(limit);
        let events = matched.split_off(start);
        let truncated = events.len() < total;
        let mut out = json!({
            "latestSeq": latest_seq,
            "events": events,
            "total": total,
            "truncated": truncated,
        });
        if truncated {
            caps::add_hint(&mut out);
        }
        out
    }

    /// Forward page after `after_seq`, oldest first, capped by count and bytes.
    /// `has_more` and `last_seq` let the caller continue without losing events.
    pub(crate) fn page(&self, after_seq: u64, limit: usize, event_filter: Option<&str>) -> Value {
        let limit = limit.clamp(1, MAX_EVENTS);
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let latest_seq = inner.next_seq.saturating_sub(1);
        let matched: Vec<&Entry> = inner
            .entries
            .iter()
            .filter(|entry| entry.seq > after_seq)
            .filter(|entry| {
                event_filter.is_none_or(|filter| {
                    entry.value.get("event").and_then(Value::as_str) == Some(filter)
                })
            })
            .collect();
        let total_matched = matched.len();
        let mut events: Vec<Value> = Vec::new();
        let mut bytes = 0usize;
        for entry in matched.iter().take(limit) {
            let value = with_seq(&entry.value, entry.seq);
            let size = serde_json::to_string(&value).map_or(0, |text| text.len());
            if !events.is_empty() && bytes + size + 1 > MAX_PAGE_BYTES.saturating_sub(160) {
                break;
            }
            bytes += size + 1;
            events.push(value);
        }
        let returned = events.len();
        let has_more = total_matched > returned;
        let last_seq = events
            .last()
            .and_then(|value| value.get("mcpSeq"))
            .and_then(Value::as_u64)
            .unwrap_or(after_seq);
        let byte_capped = has_more && returned < limit.min(total_matched);
        let mut out = json!({
            "latestSeq": latest_seq,
            "events": events,
            "has_more": has_more,
            "last_seq": last_seq,
            "byte_capped": byte_capped,
            "truncated": has_more,
        });
        if has_more {
            caps::add_hint(&mut out);
        }
        out
    }

    pub(crate) fn wait_for(
        &self,
        event_name: &str,
        match_fields: Option<&Map<String, Value>>,
        after_seq: u64,
        timeout: Duration,
    ) -> WaitOutcome {
        let deadline = Instant::now() + timeout;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        loop {
            if let Some(entry) = find_match(&inner.entries, event_name, match_fields, after_seq) {
                return WaitOutcome {
                    matched: Some(with_seq(&entry.value, entry.seq)),
                    timed_out: false,
                };
            }
            let now = Instant::now();
            if now >= deadline {
                return WaitOutcome {
                    matched: None,
                    timed_out: true,
                };
            }
            let remaining = deadline.saturating_duration_since(now);
            let (guard, wait_result) = self
                .changed
                .wait_timeout(inner, remaining)
                .unwrap_or_else(|poison| poison.into_inner());
            inner = guard;
            if wait_result.timed_out() {
                if let Some(entry) = find_match(&inner.entries, event_name, match_fields, after_seq)
                {
                    return WaitOutcome {
                        matched: Some(with_seq(&entry.value, entry.seq)),
                        timed_out: false,
                    };
                }
                return WaitOutcome {
                    matched: None,
                    timed_out: true,
                };
            }
        }
    }
}

fn find_match(
    entries: &VecDeque<Entry>,
    event_name: &str,
    match_fields: Option<&Map<String, Value>>,
    after_seq: u64,
) -> Option<Entry> {
    entries
        .iter()
        .find(|entry| matches(entry, event_name, match_fields, after_seq))
        .cloned()
}

fn matches(
    entry: &Entry,
    event_name: &str,
    match_fields: Option<&Map<String, Value>>,
    after_seq: u64,
) -> bool {
    if entry.seq <= after_seq {
        return false;
    }
    if entry.value.get("event").and_then(Value::as_str) != Some(event_name) {
        return false;
    }
    if let Some(fields) = match_fields {
        for (key, expected) in fields {
            if entry.value.get(key) != Some(expected) {
                return false;
            }
        }
    }
    true
}

fn with_seq(value: &Value, seq: u64) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = map.clone();
            out.insert("mcpSeq".to_string(), Value::from(seq));
            Value::Object(out)
        }
        other => json!({
            "mcpSeq": seq,
            "data": other,
        }),
    }
}

fn should_skip(value: &Value) -> bool {
    value.get("event").and_then(Value::as_str) == Some("model_thumbnail")
}

static GLOBAL: std::sync::LazyLock<EventLog> = std::sync::LazyLock::new(EventLog::new);

pub(crate) fn global() -> &'static EventLog {
    &GLOBAL
}

pub(crate) fn record_engine_event(value: &Value) {
    global().record(value.clone());
}

pub(crate) fn record_editor_event(value: Value) {
    global().record(value);
}

pub(crate) fn current_seq() -> u64 {
    global().current_seq()
}

pub(crate) fn snapshot(after_seq: u64, limit: usize, event_filter: Option<&str>) -> Value {
    global().snapshot(after_seq, limit.clamp(1, MAX_EVENTS), event_filter)
}

pub(crate) fn default_limit() -> usize {
    DEFAULT_LIMIT
}
