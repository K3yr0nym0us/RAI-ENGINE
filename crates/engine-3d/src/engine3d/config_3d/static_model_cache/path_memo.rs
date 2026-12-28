//! Memo of `path -> normalized cache key`.
//!
//! Normalizing canonicalizes on disk, and culling, picking and LOD resolve the key of every
//! entity on every frame: thousands of filesystem calls per frame without this.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, RwLock};

/// Entries kept before the memo starts over.
const MAX_ENTRIES: usize = 4096;

static MODEL_PATHS: LazyLock<PathMemo> = LazyLock::new(PathMemo::default);

#[derive(Default)]
pub(super) struct PathMemo {
    entries: RwLock<HashMap<String, String>>,
}

impl PathMemo {
    /// Only an absolute path that resolves on disk is remembered: a missing file may show up
    /// later, and a relative one depends on the working directory.
    pub(super) fn resolve(&self, path: &str) -> String {
        if let Some(key) = self
            .entries
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(path)
        {
            return key.clone();
        }
        let canonical = Path::new(path)
            .canonicalize()
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        let remember = canonical.is_some() && Path::new(path).is_absolute();
        let key = strip_device_prefix(canonical.as_deref().unwrap_or(path));
        if remember {
            let mut entries = self
                .entries
                .write()
                .unwrap_or_else(|poison| poison.into_inner());
            if entries.len() >= MAX_ENTRIES {
                entries.clear();
            }
            entries.insert(path.to_string(), key.clone());
        }
        key
    }

    pub(super) fn clear(&self) {
        self.entries
            .write()
            .unwrap_or_else(|poison| poison.into_inner())
            .clear();
    }
}

/// Same key for `\` and `/` and for device-prefixed paths:
/// `\\?\C:\x\y.glb` -> `C:/x/y.glb`, `\\?\UNC\server\share` -> `//server/share`.
fn strip_device_prefix(path: &str) -> String {
    let mut s = path.replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/UNC/") {
        s = format!("//{rest}");
    } else if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    s
}

pub(super) fn resolve_model_path(path: &str) -> String {
    MODEL_PATHS.resolve(path)
}

/// Forgets every resolved path: model reload or scene change.
pub(crate) fn clear_model_paths() {
    MODEL_PATHS.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rai-path-memo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join(name);
        let _ = std::fs::remove_file(&file);
        file
    }

    #[test]
    fn a_resolved_path_is_reused_until_cleared() {
        let file = temp_file("reused.glb");
        std::fs::write(&file, b"x").expect("temp file");
        // `.` segments only disappear by canonicalizing on disk.
        let dotted = format!(
            "{}/./reused.glb",
            file.parent().expect("parent").to_string_lossy()
        );
        let memo = PathMemo::default();
        let key = memo.resolve(&dotted);
        assert!(!key.contains("/./") && !key.contains('\\'), "{key}");

        std::fs::remove_file(&file).expect("remove");
        assert_eq!(memo.resolve(&dotted), key);

        memo.clear();
        assert_eq!(memo.resolve(&dotted), strip_device_prefix(&dotted));
    }

    #[test]
    fn a_missing_file_is_resolved_again_once_it_exists() {
        let file = temp_file("late.glb");
        let dotted = format!(
            "{}/./late.glb",
            file.parent().expect("parent").to_string_lossy()
        );
        let memo = PathMemo::default();
        assert_eq!(memo.resolve(&dotted), strip_device_prefix(&dotted));

        std::fs::write(&file, b"x").expect("temp file");
        assert!(!memo.resolve(&dotted).contains("/./"));
        std::fs::remove_file(&file).expect("remove");
    }

    #[test]
    fn relative_paths_and_ids_are_not_remembered() {
        let memo = PathMemo::default();
        assert_eq!(memo.resolve("model_abc"), "model_abc");
        assert!(memo.resolve("Cargo.toml").ends_with("Cargo.toml"));
        assert!(memo.entries.read().expect("memo").is_empty());
    }
}
