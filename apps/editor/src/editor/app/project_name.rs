//! Naming a project before its first save: the name becomes a folder inside the
//! projects directory.

use std::path::{Path, PathBuf};

use rai_engine_core::preferences;
use rai_engine_core::project_folder::{self, ProjectNameError, validate_project_name};

use super::*;
use crate::editor::i18n::tr;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectNameDraft {
    pub name: String,
    /// Name whose existing project the user was warned about.
    pub replace: Option<String>,
    /// The editor closes once this save succeeds.
    pub exit_after: bool,
}

/// What a folder holds, to decide whether a project can be written there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderState {
    /// Missing or empty.
    Free,
    Project,
    /// Something else: never written into.
    Occupied,
}

pub fn folder_state(dir: &Path) -> FolderState {
    if project_folder::is_project_dir(dir) {
        return FolderState::Project;
    }
    match std::fs::read_dir(dir) {
        Ok(mut entries) => match entries.next() {
            None => FolderState::Free,
            Some(_) => FolderState::Occupied,
        },
        Err(_) if dir.symlink_metadata().is_err() => FolderState::Free,
        Err(_) => FolderState::Occupied,
    }
}

/// Where a draft would be saved, or why it cannot be.
pub struct NameCheck {
    pub target: Option<(PathBuf, FolderState)>,
    pub problem: Option<&'static str>,
}

impl EditorApp {
    pub(crate) fn check_project_name(&self, name: &str) -> NameCheck {
        let locale = self.cli.locale;
        let name = match validate_project_name(name) {
            Ok(name) => name,
            Err(error) => {
                let problem = match error {
                    ProjectNameError::Empty => None,
                    ProjectNameError::TooLong => Some(tr(locale, "The name is too long.")),
                    ProjectNameError::Characters => Some(tr(
                        locale,
                        "The name cannot contain < > : \" / \\ | ? * or control characters.",
                    )),
                    ProjectNameError::Edges => Some(tr(
                        locale,
                        "The name cannot start with a dot or a dash, or end with a dot.",
                    )),
                    ProjectNameError::Reserved => {
                        Some(tr(locale, "That name is reserved by the system."))
                    }
                };
                return NameCheck {
                    target: None,
                    problem,
                };
            }
        };
        let dir = preferences::projects_directory().join(name);
        let state = folder_state(&dir);
        if state == FolderState::Occupied {
            return NameCheck {
                target: None,
                problem: Some(tr(
                    locale,
                    "That folder already exists and is not a project.",
                )),
            };
        }
        NameCheck {
            target: Some((dir, state)),
            problem: None,
        }
    }

    /// Confirms the name window. Replacing an existing project takes a second
    /// confirmation.
    pub(crate) fn confirm_project_name(&mut self) {
        let Some(draft) = self.project_name.clone() else {
            return;
        };
        let Some((dir, state)) = self.check_project_name(&draft.name).target else {
            return;
        };
        if !self.can_save() {
            return;
        }
        if state == FolderState::Project && draft.replace.as_deref() != Some(draft.name.as_str()) {
            if let Some(open) = self.project_name.as_mut() {
                open.replace = Some(draft.name);
            }
            return;
        }
        self.project_name = None;
        self.begin_save_to_folder(dir);
        if draft.exit_after {
            self.exit_after_save = true;
            self.exit_confirm_open = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_free_folders_and_projects_accept_a_save() {
        let base = std::env::temp_dir().join(format!("rai-folder-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(folder_state(&base), FolderState::Free);
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(folder_state(&base), FolderState::Free);
        std::fs::write(base.join("notes.txt"), "x").unwrap();
        assert_eq!(folder_state(&base), FolderState::Occupied);
        std::fs::write(base.join(project_folder::MARKER_FILE), "{}").unwrap();
        assert_eq!(folder_state(&base), FolderState::Project);
        let _ = std::fs::remove_dir_all(&base);
    }
}
