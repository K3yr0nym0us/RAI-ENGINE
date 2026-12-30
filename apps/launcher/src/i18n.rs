//! Launcher strings resolved through the shared UI catalogs.
//!
//! The key is the English source text; translations live in
//! `assets/i18n/ui/<locale>.json`.

pub use rai_engine_ui::i18n::Locale;

use rai_engine_core::project_folder::ProjectNameError;

fn tr(locale: Locale, key: &'static str) -> &'static str {
    rai_engine_ui::i18n::t(locale, key)
}

/// Footer technologies.
pub const FOOTER_TEXT: &str = "Rust · Vulkan · Ash · AI";

pub fn select_project_title(locale: Locale) -> &'static str {
    tr(locale, "SELECT PROJECT TYPE")
}

pub fn open_badge(locale: Locale) -> &'static str {
    tr(locale, "OPEN")
}

pub fn open_title(locale: Locale) -> &'static str {
    tr(locale, "Existing project")
}

pub fn open_description(locale: Locale) -> &'static str {
    tr(locale, "Open a project from your projects folder.")
}

pub fn two_d_title(locale: Locale) -> &'static str {
    tr(locale, "2D Project")
}

pub fn two_d_description(locale: Locale) -> &'static str {
    tr(
        locale,
        "Create 2D experiences, ideal for puzzle or platformer games.",
    )
}

pub fn three_d_title(locale: Locale) -> &'static str {
    tr(locale, "3D Project")
}

pub fn three_d_description(locale: Locale) -> &'static str {
    tr(
        locale,
        "Ideal for complex projects such as shooters, open worlds and immersive experiences.",
    )
}

pub fn projects_directory(locale: Locale) -> &'static str {
    tr(locale, "Projects directory")
}

pub fn change_directory(locale: Locale) -> &'static str {
    tr(locale, "Change directory")
}

pub fn no_projects_in_directory(locale: Locale) -> &'static str {
    tr(locale, "No projects in this directory yet.")
}

pub fn open_action(locale: Locale) -> &'static str {
    tr(locale, "Open")
}

pub fn cancel(locale: Locale) -> &'static str {
    tr(locale, "Cancel")
}

pub fn delete_project(locale: Locale) -> &'static str {
    tr(locale, "Delete project")
}

pub fn rename_action(locale: Locale) -> &'static str {
    tr(locale, "Rename")
}

pub fn project_name(locale: Locale) -> &'static str {
    tr(locale, "Project name")
}

pub fn project_name_problem(locale: Locale, error: ProjectNameError) -> Option<&'static str> {
    match error {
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
        ProjectNameError::Reserved => Some(tr(locale, "That name is reserved by the system.")),
    }
}

pub fn name_taken(locale: Locale) -> &'static str {
    tr(locale, "A project or folder with that name already exists.")
}

pub fn rename_failed(locale: Locale, detail: &str) -> String {
    format!("{} {detail}", tr(locale, "Could not rename the project:"))
}

pub fn delete_action(locale: Locale) -> &'static str {
    tr(locale, "Delete")
}

pub fn delete_project_confirm(locale: Locale, name: &str) -> String {
    tr(
        locale,
        "Delete project \"{name}\" and all its files permanently?",
    )
    .replace("{name}", name)
}

pub fn delete_failed(locale: Locale, detail: &str) -> String {
    format!("{} {detail}", tr(locale, "Could not delete the project:"))
}

pub fn folder_not_changed(locale: Locale, detail: &str) -> String {
    format!(
        "{} {detail}",
        tr(locale, "Could not change the projects directory:")
    )
}

pub fn editor_closed(locale: Locale, code: i32) -> String {
    format!(
        "{} {code}",
        tr(locale, "The editor closed unexpectedly. Exit code:")
    )
}

pub fn editor_unreachable(locale: Locale, error: &std::io::Error) -> String {
    format!(
        "{} {error}",
        tr(locale, "Could not check the editor process:")
    )
}

pub fn editor_not_started(locale: Locale, detail: &str) -> String {
    format!("{} {detail}", tr(locale, "Could not start the editor:"))
}

pub fn open_dialog_title(locale: Locale) -> &'static str {
    tr(locale, "Open project")
}

pub fn update_checking(locale: Locale) -> &'static str {
    tr(locale, "Checking for updates…")
}

pub fn update_downloading(locale: Locale, percent: u8) -> String {
    format!("{} {percent}%", tr(locale, "Downloading update…"))
}

pub fn update_ready(locale: Locale, version: &str) -> String {
    format!("{} v{version}", tr(locale, "Restart to update to"))
}

pub fn update_failed(locale: Locale) -> &'static str {
    tr(locale, "Could not download the update")
}

pub fn update_restart_tooltip(locale: Locale) -> &'static str {
    tr(
        locale,
        "Applies the downloaded update and restarts RAI-ENGINE.",
    )
}

pub fn update_failed_tooltip(locale: Locale) -> &'static str {
    tr(
        locale,
        "The launcher will retry automatically in a few minutes.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_locales() {
        assert_eq!(Locale::parse("es"), Locale::parse("es"));
        assert_eq!(Locale::parse("ES"), Locale::parse("es"));
        assert_eq!(Locale::parse("en"), Locale::parse("en"));
        assert_eq!(Locale::parse("fr"), Locale::default());
        assert_eq!(Locale::parse(""), Locale::default());
        assert_eq!(Locale::parse("de-AT"), Locale::parse("de"));
        assert_eq!(Locale::parse("pt"), Locale::parse("pt-BR"));
        assert_eq!(Locale::parse("ja-JP"), Locale::parse("ja"));
    }

    #[test]
    fn footer_mentions_the_technologies() {
        assert_eq!(FOOTER_TEXT, "Rust · Vulkan · Ash · AI");
    }
}
