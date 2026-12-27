//! Relative paths of a project folder. Projects are untrusted input (they can
//! be cloned from anywhere), so every listed path is checked before use.

use std::fs;
use std::path::{Component, Path, PathBuf};

use super::LOCAL_DIR;

/// Resolves a `/`-separated path listed by a project inside `root`, refusing
/// anything that could leave it: absolute or parent components, the `.git` and
/// local folders, and symbolic links on the way.
pub(super) fn resolve(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let invalid = || format!("ruta no permitida en el proyecto: {relative}");
    if relative.is_empty() || relative.contains(['\\', ':']) {
        return Err(invalid());
    }
    let mut path = root.to_path_buf();
    for (index, component) in Path::new(relative).components().enumerate() {
        let Component::Normal(part) = component else {
            return Err(invalid());
        };
        // Windows ignores trailing dots and spaces: `.git.` is `.git`.
        let folded = part.to_string_lossy().to_ascii_lowercase();
        let folded = folded.trim_end_matches(['.', ' ']);
        if index == 0 && (folded == ".git" || folded == LOCAL_DIR) {
            return Err(invalid());
        }
        path.push(part);
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(format!(
                "el proyecto contiene un enlace simbólico: {relative}"
            ));
        }
    }
    Ok(path)
}
