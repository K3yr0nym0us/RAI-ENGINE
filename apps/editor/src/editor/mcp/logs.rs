use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

use super::caps;

const MAX_LOGS: usize = 1000;
const MAX_LINE_CHARS: usize = 2000;
const DEFAULT_LIMIT: usize = 40;

#[derive(Debug, Clone)]
struct Entry {
    seq: u64,
    level: String,
    level_rank: u8,
    layer: String,
    tag: String,
    text: String,
}

#[derive(Debug)]
struct LogBuffer {
    next_seq: u64,
    entries: VecDeque<Entry>,
}

static GLOBAL: LazyLock<Mutex<LogBuffer>> = LazyLock::new(|| {
    Mutex::new(LogBuffer {
        next_seq: 1,
        entries: VecDeque::with_capacity(MAX_LOGS),
    })
});

fn level_rank(level: log::Level) -> u8 {
    match level {
        log::Level::Error => 1,
        log::Level::Warn => 2,
        log::Level::Info => 3,
        log::Level::Debug => 4,
        log::Level::Trace => 5,
    }
}

fn parse_min_level(value: Option<&str>) -> Result<u8, String> {
    let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(level_rank(log::Level::Trace));
    };
    let rank = match value.to_ascii_lowercase().as_str() {
        "error" => level_rank(log::Level::Error),
        "warn" | "warning" => level_rank(log::Level::Warn),
        "info" => level_rank(log::Level::Info),
        "debug" => level_rank(log::Level::Debug),
        "trace" => level_rank(log::Level::Trace),
        _ => {
            return Err(format!(
                "invalid min_level '{value}': expected error|warn|info|debug|trace"
            ));
        }
    };
    Ok(rank)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_string();
    }
    let mut out: String = input.chars().take(max_chars).collect();
    out.push_str("...");
    out
}

pub(crate) fn record(line: &rai_engine_core::logging::LogLine) {
    let mut inner = GLOBAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let seq = inner.next_seq;
    inner.next_seq = inner.next_seq.saturating_add(1);
    let layer = line
        .layer
        .map(|layer| layer.key().to_string())
        .unwrap_or_else(|| "external".to_string());
    let entry = Entry {
        seq,
        level: line.level.as_str().to_ascii_lowercase(),
        level_rank: level_rank(line.level),
        layer,
        tag: line.tag.clone(),
        text: truncate_chars(&line.text, MAX_LINE_CHARS),
    };
    if inner.entries.len() == MAX_LOGS {
        inner.entries.pop_front();
    }
    inner.entries.push_back(entry);
}

pub(crate) fn snapshot(
    after_seq: u64,
    limit: usize,
    min_level: Option<&str>,
) -> Result<Value, String> {
    let min_rank = parse_min_level(min_level)?;
    let limit = limit.clamp(1, caps::MAX_PAGE_LIMIT);
    let inner = GLOBAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let latest_seq = inner.next_seq.saturating_sub(1);
    let mut matched: Vec<Value> = Vec::new();
    for entry in inner.entries.iter() {
        if entry.seq <= after_seq {
            continue;
        }
        // min_level means "at least this severity": error(1) <= warn(2) <= ...
        // Keep entries whose rank is <= min_rank (more severe or same).
        if entry.level_rank > min_rank {
            continue;
        }
        matched.push(json!({
            "seq": entry.seq,
            "level": entry.level,
            "layer": entry.layer,
            "tag": entry.tag,
            "text": entry.text,
        }));
    }
    let total = matched.len();
    let start = total.saturating_sub(limit);
    let mut lines = matched.split_off(start);
    let mut bytes: usize = lines
        .iter()
        .map(|line| serde_json::to_string(line).map_or(0, |text| text.len()) + 1)
        .sum();
    while lines.len() > 1 && bytes > super::events::MAX_PAGE_BYTES {
        let removed = lines.remove(0);
        bytes =
            bytes.saturating_sub(serde_json::to_string(&removed).map_or(0, |text| text.len()) + 1);
    }
    let truncated = lines.len() < total;
    let mut out = json!({
        "latestSeq": latest_seq,
        "total": total,
        "lines": lines,
        "truncated": truncated,
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    Ok(out)
}

pub(crate) fn default_limit() -> usize {
    DEFAULT_LIMIT
}

#[cfg(test)]
mod tests {
    use super::{level_rank, parse_min_level, record, snapshot, truncate_chars};
    use crate::editor::mcp::caps::{MAX_PAGE_LIMIT, TRUNCATED_HINT};

    #[test]
    fn min_level_filters_less_severe_entries() {
        assert_eq!(
            parse_min_level(None).unwrap(),
            level_rank(log::Level::Trace)
        );
        assert_eq!(
            parse_min_level(Some("warn")).unwrap(),
            level_rank(log::Level::Warn)
        );
        assert!(parse_min_level(Some("nope")).is_err());
    }

    #[test]
    fn truncates_long_lines() {
        let s = "abcdef";
        assert_eq!(truncate_chars(s, 3), "abc...");
        assert_eq!(truncate_chars(s, 10), "abcdef");
    }

    #[test]
    fn snapshot_caps_limit_and_hints_truncation() {
        let before = snapshot(0, 1, None).unwrap()["latestSeq"].as_u64().unwrap();
        let tag = "mcp_log_cap_test";
        for i in 0..(MAX_PAGE_LIMIT + 5) {
            record(&rai_engine_core::logging::LogLine {
                level: log::Level::Warn,
                layer: None,
                module: "mcp_test".to_string(),
                tag: tag.to_string(),
                text: format!("line {i}"),
            });
        }
        let snap = snapshot(before, MAX_PAGE_LIMIT + 500, Some("warn")).unwrap();
        let lines = snap["lines"].as_array().unwrap();
        assert!(lines.len() <= MAX_PAGE_LIMIT);
        assert_eq!(snap["truncated"], true);
        assert_eq!(snap["hint"], TRUNCATED_HINT);
        let one = snapshot(before, 1, Some("warn")).unwrap();
        assert_eq!(one["lines"].as_array().unwrap().len(), 1);
        assert_eq!(one["hint"], TRUNCATED_HINT);
    }
}
