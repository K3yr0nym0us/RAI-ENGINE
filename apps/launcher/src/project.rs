//! Project selection produced by the launcher and forwarded to the editor.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectType {
    TwoD,
    ThreeD,
    Existing,
}

impl ProjectType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TwoD => "2D",
            Self::ThreeD => "3D",
            Self::Existing => "existing",
        }
    }
}

/// Startup request for `rai_engine_editor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub project_type: ProjectType,
    /// Project folder. `Some` only for existing projects.
    pub project_dir: Option<String>,
}

impl LaunchRequest {
    pub fn new_project(project_type: ProjectType) -> Self {
        Self {
            project_type,
            project_dir: None,
        }
    }

    pub fn existing_project(path: String) -> Self {
        Self {
            project_type: ProjectType::Existing,
            project_dir: Some(path),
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
        assert!(request.project_dir.is_none());
    }

    #[test]
    fn existing_projects_carry_their_folder() {
        let request = LaunchRequest::existing_project("C:\\game".to_owned());
        assert_eq!(request.project_type, ProjectType::Existing);
        assert_eq!(request.project_dir.as_deref(), Some("C:\\game"));
    }
}
