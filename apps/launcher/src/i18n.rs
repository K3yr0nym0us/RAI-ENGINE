//! Launcher strings resolved through the shared UI catalogs.
//!
//! The key is the English source text; translations live in
//! `assets/i18n/ui/<locale>.json`.

pub use rai_engine_ui::i18n::Locale;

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
    tr(
        locale,
        "Load a previously saved project from a .raisave file.",
    )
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

pub fn project_filter(locale: Locale) -> &'static str {
    tr(locale, "RAI Project")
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

pub fn textures_button(locale: Locale, resume: bool, bytes: u64) -> String {
    let label = if resume {
        tr(locale, "Resume texture download")
    } else {
        tr(locale, "Download textures")
    };
    format!("{label} ({} MB)", megabytes(bytes))
}

pub fn textures_progress(locale: Locale, received: u64, total: u64) -> String {
    let percent = received.min(total) * 100 / total.max(1);
    format!(
        "{} {percent}% ({}/{} MB)",
        tr(locale, "Downloading textures"),
        megabytes(received),
        megabytes(total)
    )
}

/// Size of the whole library; less pending means part of it is already here.
pub fn textures_full_size() -> u64 {
    rai_engine_core::texture_library::materials()
        .iter()
        .flat_map(|material| material.files())
        .map(|file| file.size)
        .sum()
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}

pub fn textures_installed(locale: Locale) -> &'static str {
    tr(locale, "Textures installed")
}

pub fn textures_failed(locale: Locale) -> &'static str {
    tr(locale, "Could not download the textures")
}

pub fn textures_tooltip(locale: Locale) -> &'static str {
    tr(
        locale,
        "Optional 4K textures for figures (CC0, from ambientCG). They are kept across updates.",
    )
}

pub fn cancel(locale: Locale) -> &'static str {
    tr(locale, "Cancel")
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
