//! Bounded, expiring cache of MCP write results keyed by `request_key`.
//!
//! The cache lives on the UI thread, where MCP calls run in order: a retry
//! queued behind an in-flight first call finds the stored result as soon as
//! the first finishes, so the write is never applied twice even when the HTTP
//! call timed out and returned the non-error `stillRunning` answer (see
//! `server.rs`).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::UiResult;

const MAX_ENTRIES: usize = 128;
const TTL: Duration = Duration::from_secs(10 * 60);
const MAX_KEY_CHARS: usize = 200;

#[derive(Clone)]
struct Entry {
    stored_at: Instant,
    result: Result<UiResult, String>,
}

pub(crate) struct RequestCache {
    entries: HashMap<String, Entry>,
    order: VecDeque<String>,
    max_entries: usize,
    ttl: Duration,
}

impl RequestCache {
    pub(crate) fn new() -> Self {
        Self::with_limits(MAX_ENTRIES, TTL)
    }

    pub(crate) fn with_limits(max_entries: usize, ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            max_entries: max_entries.max(1),
            ttl,
        }
    }

    /// First result stored for `key`, or `None` when absent or expired.
    pub(crate) fn get(&mut self, key: &str) -> Option<Result<UiResult, String>> {
        self.get_at(key, Instant::now())
    }

    pub(crate) fn get_at(&mut self, key: &str, now: Instant) -> Option<Result<UiResult, String>> {
        self.purge_expired(now);
        let entry = self.entries.get(key)?;
        if now.saturating_duration_since(entry.stored_at) >= self.ttl {
            self.remove(key);
            return None;
        }
        Some(entry.result.clone())
    }

    pub(crate) fn insert(&mut self, key: String, result: Result<UiResult, String>) {
        self.insert_at(key, result, Instant::now());
    }

    pub(crate) fn insert_at(
        &mut self,
        key: String,
        result: Result<UiResult, String>,
        now: Instant,
    ) {
        self.purge_expired(now);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.stored_at = now;
            entry.result = result;
            return;
        }
        while self.entries.len() >= self.max_entries {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(
            key,
            Entry {
                stored_at: now,
                result,
            },
        );
    }

    fn purge_expired(&mut self, now: Instant) {
        while let Some(front) = self.order.front() {
            let Some(entry) = self.entries.get(front) else {
                self.order.pop_front();
                continue;
            };
            if now.saturating_duration_since(entry.stored_at) < self.ttl {
                break;
            }
            let key = self.order.pop_front().unwrap_or_default();
            self.entries.remove(&key);
        }
    }

    fn remove(&mut self, key: &str) {
        self.entries.remove(key);
        self.order.retain(|entry| entry != key);
    }
}

/// Cache key for a tool call, scoped by tool name. Only `engine_command` and
/// `editor_action` accept `request_key`.
pub(crate) fn request_key(tool: &str, args: &Value) -> Result<Option<String>, String> {
    if !matches!(tool, "engine_command" | "editor_action") {
        return Ok(None);
    }
    let Some(value) = args.get("request_key").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let key = value
        .as_str()
        .ok_or_else(|| "request_key must be a string".to_string())?
        .trim();
    if key.is_empty() {
        return Err("request_key must not be empty".into());
    }
    if key.chars().count() > MAX_KEY_CHARS {
        return Err(format!(
            "request_key is too long (max {MAX_KEY_CHARS} chars)"
        ));
    }
    Ok(Some(format!("{tool}:{key}")))
}

#[cfg(test)]
mod tests {
    use super::{RequestCache, request_key};
    use crate::editor::mcp::UiResult;
    use serde_json::json;
    use std::time::{Duration, Instant};

    fn result(tag: &str) -> Result<UiResult, String> {
        Ok(UiResult {
            value: json!({ "ok": true, "tag": tag }),
            baseline_seq: 1,
        })
    }

    #[test]
    fn repeated_key_returns_first_result() {
        let mut cache = RequestCache::new();
        let now = Instant::now();
        cache.insert_at("engine_command:k1".into(), result("first"), now);
        let hit = cache
            .get_at("engine_command:k1", now + Duration::from_secs(1))
            .expect("cached");
        assert_eq!(hit.unwrap().value["tag"], "first");
        assert!(cache.get_at("engine_command:k2", now).is_none());
    }

    #[test]
    fn retry_after_still_running_reuses_first_result_without_reexecuting() {
        let mut cache = RequestCache::new();
        let now = Instant::now();
        let mut executions = 0;
        let mut call = |tag: &str| {
            if let Some(cached) = cache.get_at("engine_command:k1", now) {
                return cached;
            }
            executions += 1;
            let result = result(tag);
            cache.insert_at("engine_command:k1".into(), result.clone(), now);
            result
        };
        let first = call("first").unwrap();
        let retry = call("second").unwrap();
        assert_eq!(first.value["tag"], "first");
        assert_eq!(retry.value["tag"], "first");
        assert_eq!(executions, 1);
    }

    #[test]
    fn cached_errors_are_returned_too() {
        let mut cache = RequestCache::new();
        let now = Instant::now();
        cache.insert_at("editor_action:k".into(), Err("bad".into()), now);
        let hit = cache.get_at("editor_action:k", now).expect("cached error");
        assert_eq!(hit.unwrap_err(), "bad");
    }

    #[test]
    fn entries_expire() {
        let mut cache = RequestCache::with_limits(8, Duration::from_secs(10));
        let now = Instant::now();
        cache.insert_at("k".into(), result("old"), now);
        assert!(cache.get_at("k", now + Duration::from_secs(11)).is_none());
    }

    #[test]
    fn cache_is_bounded_and_evicts_oldest() {
        let mut cache = RequestCache::with_limits(2, Duration::from_secs(60));
        let now = Instant::now();
        cache.insert_at("a".into(), result("a"), now);
        cache.insert_at("b".into(), result("b"), now);
        cache.insert_at("c".into(), result("c"), now);
        assert!(cache.get_at("a", now).is_none());
        assert!(cache.get_at("b", now).is_some());
        assert!(cache.get_at("c", now).is_some());
    }

    #[test]
    fn request_key_only_applies_to_write_tools_and_is_scoped() {
        let args = json!({ "request_key": " k1 " });
        assert_eq!(
            request_key("engine_command", &args).unwrap(),
            Some("engine_command:k1".into())
        );
        assert_eq!(
            request_key("editor_action", &args).unwrap(),
            Some("editor_action:k1".into())
        );
        assert_eq!(request_key("state", &args).unwrap(), None);
        assert_eq!(request_key("engine_command", &json!({})).unwrap(), None);
        assert_eq!(
            request_key("engine_command", &json!({"request_key": null})).unwrap(),
            None
        );
        assert!(request_key("engine_command", &json!({"request_key": 5})).is_err());
        assert!(request_key("engine_command", &json!({"request_key": "  "})).is_err());
        let long = json!({ "request_key": "x".repeat(201) });
        assert!(request_key("editor_action", &long).is_err());
    }
}
