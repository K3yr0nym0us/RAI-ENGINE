//! Minimal per-project assistant state: only the OpenCode session reference.
//!
//! Conversation content lives in the OpenCode server database and is
//! rehydrated on reattach. The tiny reference file is stored under the user
//! data directory (never inside the project or build output) and replaced
//! atomically so a crash leaves either the old or the new state.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::editor::plugin_runtime::{ASSISTANT_ID, ProjectScope, plugin_dir};

const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PersistedSession {
    pub version: u32,
    pub project_root: String,
    pub session_id: String,
    pub agent: String,
    pub model: String,
}

impl PersistedSession {
    pub(super) fn new(
        scope: &ProjectScope,
        session_id: &str,
        agent: &str,
        model: &str,
    ) -> Option<Self> {
        if !scope.durable {
            return None;
        }
        let project_root = scope.root.clone()?;
        let record = Self {
            version: STATE_VERSION,
            project_root,
            session_id: session_id.to_string(),
            agent: agent.to_string(),
            model: model.to_string(),
        };
        record.validate(None).then_some(record)
    }

    fn validate(&self, expected_root: Option<&str>) -> bool {
        self.version == STATE_VERSION
            && !self.project_root.trim().is_empty()
            && expected_root.is_none_or(|root| self.project_root == root)
            && safe_id(&self.session_id)
            && !self.agent.trim().is_empty()
            && !self.model.trim().is_empty()
    }
}

fn safe_id(id: &str) -> bool {
    let mut chars = id.chars();
    let leading_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    leading_ok
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

pub(super) fn conversations_dir() -> PathBuf {
    plugin_dir(ASSISTANT_ID).join("conversations")
}

pub(super) fn session_path(scope: &ProjectScope) -> Option<PathBuf> {
    if !scope.durable {
        return None;
    }
    Some(conversations_dir().join(format!("{}.json", scope.key)))
}

pub(super) fn save_for_scope(
    scope: &ProjectScope,
    record: &PersistedSession,
) -> Result<(), String> {
    let Some(path) = session_path(scope) else {
        return Ok(());
    };
    save_file(&path, record)
}

pub(super) fn load_for_scope(scope: &ProjectScope) -> Option<PersistedSession> {
    let path = session_path(scope)?;
    let root = scope.root.as_deref()?;
    load_file(&path, Some(root))
}

pub(super) fn clear_for_scope(scope: &ProjectScope) {
    let Some(path) = session_path(scope) else {
        return;
    };
    clear_file(&path);
}

/// Reads the reference file, returning `None` for missing, unreadable,
/// truncated, foreign or unsupported state (never an error to the UI).
pub(super) fn load_file(path: &Path, expected_root: Option<&str>) -> Option<PersistedSession> {
    let text = fs::read_to_string(path).ok()?;
    let record: PersistedSession = serde_json::from_str(&text).ok()?;
    record.validate(expected_root).then_some(record)
}

pub(super) fn save_file(path: &Path, record: &PersistedSession) -> Result<(), String> {
    if !record.validate(Some(record.project_root.as_str())) {
        return Err("Invalid assistant session state".to_string());
    }
    let parent = path
        .parent()
        .ok_or_else(|| format!("Assistant state path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let body = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
    let temp = temp_path_for(path);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|error| error.to_string())?;
    let written = (|| {
        file.write_all(&body).map_err(|error| error.to_string())?;
        file.write_all(b"\n").map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())
    })();
    if let Err(error) = written {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    drop(file);
    replace_file(&temp, path)
}

fn replace_file(temp: &Path, path: &Path) -> Result<(), String> {
    match fs::rename(temp, path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            if path.exists() {
                fs::remove_file(path).map_err(|error| {
                    let _ = fs::remove_file(temp);
                    format!("{error} (rename: {first_error})")
                })?;
                match fs::rename(temp, path) {
                    Ok(()) => Ok(()),
                    Err(second_error) => {
                        let _ = fs::remove_file(temp);
                        Err(second_error.to_string())
                    }
                }
            } else {
                let _ = fs::remove_file(temp);
                Err(first_error.to_string())
            }
        }
    }
}

fn temp_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("assistant-session.json");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    path.with_file_name(format!("{file_name}.{}.{}.tmp", std::process::id(), nonce))
}

pub(super) fn clear_file(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Valid reference files for every saved project. Corrupt files, temp files
/// and unknown entries are ignored; `key` is the file stem.
pub(super) fn read_all_valid(dir: &Path) -> Vec<(String, PersistedSession)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Some(key) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if !safe_id(key) {
            continue;
        }
        let Some(record) = load_file(&path, None) else {
            continue;
        };
        records.push((key.to_string(), record));
    }
    records.sort_by(|a, b| a.0.cmp(&b.0));
    records
}

#[cfg(test)]
#[path = "persistence_tests.rs"]
mod tests;
