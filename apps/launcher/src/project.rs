//! Project selection produced by the launcher and forwarded to the editor.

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

/// Startup request for `rai_engine_editor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub project_type: ProjectType,
    /// Absolute `.save` path. `Some` only for saved projects.
    pub save_path: Option<String>,
}

impl LaunchRequest {
    pub fn new_project(project_type: ProjectType) -> Self {
        Self {
            project_type,
            save_path: None,
        }
    }

    pub fn saved_project(path: String) -> Self {
        Self {
            project_type: ProjectType::Save,
            save_path: Some(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LaunchRequest, ProjectType};

    #[test]
    fn new_projects_do_not_carry_a_save_path() {
        let request = LaunchRequest::new_project(ProjectType::TwoD);
        assert_eq!(request.project_type.as_str(), "2D");
        assert!(request.save_path.is_none());
    }

    #[test]
    fn saved_projects_use_the_save_project_type() {
        let request = LaunchRequest::saved_project("C:\\game.save".to_owned());
        assert_eq!(request.project_type, ProjectType::Save);
        assert_eq!(request.save_path.as_deref(), Some("C:\\game.save"));
    }
}
