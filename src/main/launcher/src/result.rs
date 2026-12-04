//! Machine-readable result printed on stdout for the Electron supervisor.
//!
//! The launcher is a short-lived child process: it prints exactly one
//! `RER_LAUNCHER_RESULT <json>` line and exits. Diagnostics go to stderr.

use std::io::Write;

use serde_json::{Value, json};

pub const RESULT_PREFIX: &str = "RER_LAUNCHER_RESULT ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectType {
    TwoD,
    ThreeD,
    Save,
}

impl ProjectType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TwoD => "2D",
            Self::ThreeD => "3D",
            Self::Save => "save",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherSelection {
    Launch {
        project_type: ProjectType,
        save_path: Option<String>,
    },
    Cancel,
    Error {
        message: String,
    },
}

impl LauncherSelection {
    pub fn new_project(project_type: ProjectType) -> Self {
        Self::Launch {
            project_type,
            save_path: None,
        }
    }

    pub fn saved_project(path: String) -> Self {
        Self::Launch {
            project_type: ProjectType::Save,
            save_path: Some(path),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Self::Launch {
                project_type,
                save_path,
            } => json!({
                "type": "launch",
                "projectType": project_type.as_str(),
                "save_path": save_path,
            }),
            Self::Cancel => json!({ "type": "cancel" }),
            Self::Error { message } => json!({
                "type": "error",
                "message": message,
            }),
        }
    }

    pub fn emit(&self) -> std::io::Result<()> {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{RESULT_PREFIX}{}", self.to_value())?;
        stdout.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{LauncherSelection, ProjectType};
    use serde_json::json;

    #[test]
    fn serializes_new_projects() {
        let value = LauncherSelection::new_project(ProjectType::TwoD).to_value();
        assert_eq!(
            value,
            json!({
                "type": "launch",
                "projectType": "2D",
                "save_path": null,
            })
        );
    }

    #[test]
    fn serializes_saved_projects() {
        let value = LauncherSelection::saved_project("C:\\game.save".to_owned()).to_value();
        assert_eq!(
            value,
            json!({
                "type": "launch",
                "projectType": "save",
                "save_path": "C:\\game.save",
            })
        );
    }

    #[test]
    fn serializes_cancel_and_error() {
        assert_eq!(
            LauncherSelection::Cancel.to_value(),
            json!({ "type": "cancel" })
        );
        assert_eq!(
            LauncherSelection::error("no Vulkan").to_value(),
            json!({ "type": "error", "message": "no Vulkan" })
        );
    }
}
