//! Explicit startup configuration shared in-process by the editor, engines and
//! standalone hosts.
//!
//! Runtime code must not mutate the process environment: concurrent
//! `getenv`/`setenv` is unsound once threads exist. The editor installs this
//! configuration before spawning its engine threads, and standalone binaries
//! install CLI-derived overrides after argument parsing. Legacy environment
//! variables are still read as a fallback for external launches, but nothing in
//! this module writes to the environment.

use std::path::PathBuf;
use std::sync::RwLock;

/// Explicit startup values for the current process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupConfig {
    /// Extracted `.save` directory used by in-process engine loaders and assets.
    pub extract_dir: Option<String>,
    /// `.save` path selected by the launcher.
    pub save_path: Option<String>,
    /// Engine 3D boots empty and waits for `set_scene` before loading the project.
    pub start_from_save: bool,
    /// Game build root (`--build-dir`) for standalone engine binaries.
    pub build_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Config {
    extract_dir: Option<String>,
    save_path: Option<String>,
    start_from_save: Option<bool>,
    build_dir: Option<PathBuf>,
}

static CONFIG: RwLock<Config> = RwLock::new(Config {
    extract_dir: None,
    save_path: None,
    start_from_save: None,
    build_dir: None,
});

fn read_config() -> Config {
    CONFIG
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn update_config(update: impl FnOnce(&mut Config)) {
    let mut config = CONFIG
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut config);
}

/// Installs the full explicit startup configuration.
pub fn configure(config: StartupConfig) {
    update_config(|current| {
        current.extract_dir = config.extract_dir;
        current.save_path = config.save_path;
        current.start_from_save = Some(config.start_from_save);
        current.build_dir = config.build_dir;
    });
}

/// Clears explicit overrides, returning getters to the legacy environment fallback.
pub fn clear() {
    update_config(|current| *current = Config::default());
}

/// Restores the previous explicit configuration when dropped.
pub struct StartupConfigRestore {
    previous: Config,
}

impl Drop for StartupConfigRestore {
    fn drop(&mut self) {
        update_config(|current| *current = self.previous.clone());
    }
}

/// Installs the full explicit startup configuration and returns a guard that
/// restores the previous state on drop.
pub fn configure_scoped(config: StartupConfig) -> StartupConfigRestore {
    let previous = read_config();
    configure(config);
    StartupConfigRestore { previous }
}

/// Overrides the extracted project directory without touching other fields.
pub fn set_extract_dir(value: Option<String>) {
    update_config(|current| current.extract_dir = value);
}

/// Overrides the selected `.save` path.
pub fn set_save_path(value: Option<String>) {
    update_config(|current| current.save_path = value);
}

/// Overrides whether the 3D engine boots empty from a save.
pub fn set_start_from_save(value: bool) {
    update_config(|current| current.start_from_save = Some(value));
}

/// Overrides the standalone game build root.
pub fn set_build_dir(value: Option<PathBuf>) {
    update_config(|current| current.build_dir = value);
}

/// Extracted project directory: explicit configuration first, legacy env fallback.
pub fn extract_dir() -> Option<String> {
    let config = read_config();
    match config.extract_dir {
        Some(value) => (!value.is_empty()).then_some(value),
        None => std::env::var("RAI_PROJECT_EXTRACT_DIR")
            .ok()
            .filter(|value| !value.is_empty()),
    }
}

/// Selected `.save` path: explicit configuration first, legacy env fallback.
pub fn save_path() -> Option<String> {
    let config = read_config();
    match config.save_path {
        Some(value) => (!value.is_empty()).then_some(value),
        None => std::env::var("RAI_PROJECT_SAVE_PATH")
            .ok()
            .filter(|value| !value.is_empty()),
    }
}

/// Whether 3D engines start from a save: explicit configuration first, legacy env fallback.
pub fn start_from_save() -> bool {
    let config = read_config();
    if let Some(value) = config.start_from_save {
        return value;
    }
    std::env::var("RAI_3D_START_FROM_SAVE")
        .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Standalone build root: explicit configuration first, legacy env fallback.
pub fn build_dir() -> Option<PathBuf> {
    let config = read_config();
    match config.build_dir {
        Some(value) => Some(value),
        None => std::env::var("RAI_BUILD_DIR")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_override_is_visible_and_restores_previous_state() {
        let before = read_config();
        {
            let _restore = configure_scoped(StartupConfig {
                extract_dir: Some("C:/tmp/project-extract".to_string()),
                save_path: Some("C:/tmp/project.save".to_string()),
                start_from_save: true,
                build_dir: Some(PathBuf::from("C:/tmp/game-build")),
            });
            assert_eq!(extract_dir().as_deref(), Some("C:/tmp/project-extract"));
            assert_eq!(save_path().as_deref(), Some("C:/tmp/project.save"));
            assert!(start_from_save());
            assert_eq!(build_dir(), Some(PathBuf::from("C:/tmp/game-build")));
        }
        assert_eq!(read_config(), before);
    }
}
