//! Stable identity of the project the editor is currently working on.
//!
//! Sessions, workspaces and the bridge discovery file are scoped by this key
//! so opening a different project never reuses another project's conversation
//! or lets its agents write through this editor.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Identity of the active project. Saved projects use a stable hash of their
/// normalized root; unsaved/new projects get a per-run ephemeral key so their
/// state is never restored by a later editor launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectScope {
    /// Normalized root for saved projects, `None` for unsaved/new projects.
    pub(crate) root: Option<String>,
    /// Path-safe identifier (`p-<hex>` or `ephemeral-<pid>-<nonce>`).
    pub(crate) key: String,
    pub(crate) durable: bool,
}

impl ProjectScope {
    pub(crate) fn for_project(project_dir: Option<&Path>) -> Self {
        match project_dir {
            Some(dir) => Self::for_normalized_root(normalize_project_root(dir)),
            None => Self::ephemeral(),
        }
    }

    pub(crate) fn for_normalized_root(root: String) -> Self {
        let key = key_for_root(&root);
        Self {
            root: Some(root),
            key,
            durable: true,
        }
    }

    pub(crate) fn ephemeral() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let key = format!("ephemeral-{}-{nanos}-{sequence}", std::process::id());
        Self {
            root: None,
            key,
            durable: false,
        }
    }
}

static NORMALIZED_ROOT_CACHE: LazyLock<Mutex<Option<(PathBuf, String)>>> =
    LazyLock::new(|| Mutex::new(None));

/// Canonical, separator-normalized identity of a project root. Falls back to
/// an absolute path when the directory no longer exists so stale state still
/// maps to the same key instead of leaking to another project.
///
/// Se llama cada frame desde el asistente; la caché evita repetir
/// `canonicalize` (E/S de disco en el hilo de UI) cuando la ruta no cambia.
pub(crate) fn normalize_project_root(path: &Path) -> String {
    if let Ok(cache) = NORMALIZED_ROOT_CACHE.lock()
        && let Some((cached_path, root)) = cache.as_ref()
        && cached_path.as_path() == path
    {
        return root.clone();
    }
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        }
    });
    let mut text = resolved.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    while text.len() > 3 && text.ends_with('/') {
        text.pop();
    }
    if cfg!(windows) {
        text = text.to_ascii_lowercase();
    }
    if let Ok(mut cache) = NORMALIZED_ROOT_CACHE.lock() {
        *cache = Some((path.to_path_buf(), text.clone()));
    }
    text
}

/// Deterministic FNV-1a 64-bit hash used only for stable, path-safe keys.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(crate) fn key_for_root(root: &str) -> String {
    format!("p-{:016x}", fnv1a_64(root.as_bytes()))
}

static ACTIVE_SCOPE: LazyLock<Mutex<Option<ProjectScope>>> = LazyLock::new(|| Mutex::new(None));

/// Resolves and activates the project scope at startup. A repeated call for
/// the same saved root, or for an already ephemeral scope, keeps the key.
pub(crate) fn activate_project(project_dir: Option<&Path>) -> ProjectScope {
    let candidate = match project_dir {
        Some(dir) => ProjectScope::for_project(Some(dir)),
        None => {
            let guard = ACTIVE_SCOPE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.as_ref().filter(|scope| !scope.durable) {
                return existing.clone();
            }
            drop(guard);
            ProjectScope::ephemeral()
        }
    };
    let mut guard = ACTIVE_SCOPE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.as_ref()
        && existing.durable
        && candidate.durable
        && existing.root == candidate.root
    {
        return existing.clone();
    }
    *guard = Some(candidate.clone());
    candidate
}

pub(crate) fn set_active_scope(scope: ProjectScope) {
    let mut guard = ACTIVE_SCOPE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(scope);
}

pub(crate) fn active_scope() -> ProjectScope {
    let mut guard = ACTIVE_SCOPE.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(ProjectScope::ephemeral).clone()
}
