//! Project-as-folder format.
//!
//! A project folder holds the whole project, laid out so it diffs well:
//!
//! ```text
//! project.rai.json      marker, project settings and the list of managed files
//! scenes/scene-1.json   one file per scene
//! scripts/**/*.rhai     script sources, editable with any editor
//! sounds/ fonts/ ...    assets, each as its own file
//! .rai/                 local transaction state (ignored by git)
//! ```
//!
//! Output is deterministic: unchanged content is never rewritten. A save is
//! committed through a journal in `.rai/`, so a crash leaves either the old or
//! the new project, and no backup copy is kept.

mod names;
mod paths;
mod read;
mod scripts;
mod write;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

pub use names::{ProjectNameError, validate_project_name};
pub use read::{read_header, read_project, recover_pending};
pub use write::{WriteReport, write_project};

/// File that marks a folder as a RAI project.
pub const MARKER_FILE: &str = "project.rai.json";
/// Folder with local, per-machine state.
pub const LOCAL_DIR: &str = ".rai";
/// Version of the folder layout.
pub const FOLDER_FORMAT_VERSION: u64 = 1;

/// Manifest entry name inside a staging or extract directory.
const MANIFEST_FILE: &str = "manifest.json";
/// Largest text file (project, scene or script) that is read.
const MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;

/// `true` when `dir` holds a folder project.
pub fn is_project_dir(dir: &Path) -> bool {
    dir.join(MARKER_FILE).is_file()
}

/// The project folder `path` refers to: the folder itself or its marker file.
pub fn project_root(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return is_project_dir(path).then(|| path.to_path_buf());
    }
    let is_marker = path.file_name().is_some_and(|name| name == MARKER_FILE);
    (is_marker && path.is_file())
        .then(|| path.parent().map(Path::to_path_buf))
        .flatten()
}

/// Deletes a RAI project folder and all its files from disk.
pub fn delete_project(path: &Path) -> Result<(), String> {
    if path.file_name().is_none() || !is_project_dir(path) {
        return Err(format!("{} no es una carpeta de proyecto", path.display()));
    }
    std::fs::remove_dir_all(path)
        .map_err(|error| format!("no se pudo eliminar {}: {error}", path.display()))
}

/// Renames a RAI project folder inside its parent directory.
pub fn rename_project(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name =
        validate_project_name(new_name).map_err(|_| "nombre de proyecto no válido".to_string())?;
    if path.file_name().is_none() || !is_project_dir(path) {
        return Err(format!("{} no es una carpeta de proyecto", path.display()));
    }
    let current = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if current == new_name {
        return Ok(path.to_path_buf());
    }
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} no tiene carpeta padre", path.display()))?;
    let target = parent.join(new_name);
    if target.exists() {
        return Err(format!("ya existe una carpeta con el nombre {new_name}"));
    }
    std::fs::rename(path, &target)
        .map_err(|error| format!("no se pudo renombrar {}: {error}", path.display()))?;
    Ok(target)
}

/// Summary of a project folder for pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectEntry {
    pub path: PathBuf,
    pub name: String,
    /// "2D" or "3D"; empty when the marker cannot be read.
    pub project_type: String,
}

/// Projects directly inside `directory`, sorted by name.
pub fn list_projects(directory: &Path) -> Vec<ProjectEntry> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut projects: Vec<ProjectEntry> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_project_dir(path))
        .map(|path| ProjectEntry {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            project_type: read_header(&path)
                .ok()
                .and_then(|project| {
                    project
                        .get("type")
                        .and_then(|value| value.as_str().map(str::to_string))
                })
                .unwrap_or_default(),
            path,
        })
        .collect();
    projects.sort_by_key(|project| project.name.to_lowercase());
    projects
}
