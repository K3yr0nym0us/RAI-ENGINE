//! Project names that are safe as a folder name on every supported platform.

const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectNameError {
    Empty,
    TooLong,
    /// Path separators, control or reserved characters.
    Characters,
    /// Leading dot or dash, or trailing dot.
    Edges,
    /// Device name reserved by Windows.
    Reserved,
}

/// Returns the trimmed name when it can be used as a project folder.
pub fn validate_project_name(name: &str) -> Result<&str, ProjectNameError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ProjectNameError::Empty);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ProjectNameError::TooLong);
    }
    if name
        .chars()
        .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return Err(ProjectNameError::Characters);
    }
    if name.starts_with(['.', '-']) || name.ends_with('.') {
        return Err(ProjectNameError::Edges);
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()))
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
    {
        return Err(ProjectNameError::Reserved);
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        for name in ["Game", "  Mi juego 2 ", "ゲーム", "a.b-c_d"] {
            assert_eq!(validate_project_name(name), Ok(name.trim()));
        }
    }

    #[test]
    fn rejects_unsafe_names() {
        for (name, error) in [
            ("  ", ProjectNameError::Empty),
            ("..", ProjectNameError::Edges),
            (".git", ProjectNameError::Edges),
            ("-x", ProjectNameError::Edges),
            ("x.", ProjectNameError::Edges),
            ("a/b", ProjectNameError::Characters),
            (r"..\b", ProjectNameError::Characters),
            ("C:", ProjectNameError::Characters),
            ("a\nb", ProjectNameError::Characters),
            ("con", ProjectNameError::Reserved),
            ("LPT1.old", ProjectNameError::Reserved),
        ] {
            assert_eq!(validate_project_name(name), Err(error), "{name:?}");
        }
        assert_eq!(
            validate_project_name(&"a".repeat(65)),
            Err(ProjectNameError::TooLong)
        );
    }
}
