use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

const MAX_LOGS: usize = 1000;
const MAX_LINE_CHARS: usize = 2000;
const DEFAULT_LIMIT: usize = 100;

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
    let limit = limit.clamp(1, MAX_LOGS);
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
    let start = matched.len().saturating_sub(limit);
    let lines = matched.split_off(start);
    Ok(json!({
        "latestSeq": latest_seq,
        "lines": lines,
    }))
}

pub(crate) fn default_limit() -> usize {
    DEFAULT_LIMIT
}

#[cfg(test)]
mod tests {
    use super::{level_rank, parse_min_level, truncate_chars};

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
}
