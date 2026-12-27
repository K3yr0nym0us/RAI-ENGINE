//! Shared user preferences for the native windows (launcher and editor).
//!
//! The launcher and the editor share this state: both read and write the same
//! `settings.json` under the user data directory.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

const SETTINGS_FILE: &str = "settings.json";
const LOCALE_KEY: &str = "locale";
const VULKAN_VALIDATION_KEY: &str = "vulkanValidation";
const PROJECTS_DIRECTORY_KEY: &str = "projectsDirectory";

pub fn settings_path() -> PathBuf {
    crate::platform::user_data_dir().join(SETTINGS_FILE)
}

/// Returns the persisted UI locale as a normalized BCP-47 tag when valid.
pub fn load_locale() -> Option<String> {
    let text = fs::read_to_string(settings_path()).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    locale_from_value(&value)
}

/// Persists the UI locale, preserving any other keys in the settings file.
pub fn save_locale(locale: &str) -> Result<(), String> {
    let locale = normalize_locale(locale).ok_or_else(|| format!("unsupported locale: {locale}"))?;
    write_settings(&with_locale(read_settings(), &locale))
}

/// Persisted choice for the Vulkan validation layer (`None` = never configured).
///
/// The layer is selected when `VkInstance` is created, so a change only applies
/// on the next editor start.
pub fn load_vulkan_validation() -> Option<bool> {
    vulkan_validation_from_value(&read_settings())
}

/// Effective Vulkan validation choice for the next context creation.
///
/// This is the sole source of truth: the persisted check wins when present,
/// and a never-configured install keeps the previous build-profile default
/// (debug builds on, release builds off). Read once at process start; a
/// change only applies on the next restart.
#[must_use]
pub fn effective_vulkan_validation() -> bool {
    resolve_vulkan_validation(load_vulkan_validation())
}

fn resolve_vulkan_validation(persisted: Option<bool>) -> bool {
    persisted.unwrap_or(cfg!(debug_assertions))
}

/// Persists the Vulkan validation choice, preserving any other keys.
pub fn save_vulkan_validation(enabled: bool) -> Result<(), String> {
    write_settings(&with_setting(
        read_settings(),
        VULKAN_VALIDATION_KEY,
        json!(enabled),
    ))
}

/// Folder where projects are created and listed: the persisted choice, or
/// `RAI-ENGINE/Projects` under the user's documents.
pub fn projects_directory() -> PathBuf {
    projects_directory_from_value(&read_settings()).unwrap_or_else(default_projects_directory)
}

/// Persists the projects folder, preserving any other keys.
pub fn save_projects_directory(directory: &std::path::Path) -> Result<(), String> {
    if !directory.is_absolute() {
        return Err(format!("not an absolute path: {}", directory.display()));
    }
    write_settings(&with_setting(
        read_settings(),
        PROJECTS_DIRECTORY_KEY,
        json!(directory.to_string_lossy()),
    ))
}

fn default_projects_directory() -> PathBuf {
    dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Documents")))
        .unwrap_or_else(crate::platform::user_data_dir)
        .join("RAI-ENGINE")
        .join("Projects")
}

fn projects_directory_from_value(value: &Value) -> Option<PathBuf> {
    let directory = PathBuf::from(value.get(PROJECTS_DIRECTORY_KEY)?.as_str()?);
    directory.is_absolute().then_some(directory)
}

fn read_settings() -> Value {
    fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_settings(value: &Value) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    fs::write(&path, text).map_err(|error| error.to_string())
}

fn vulkan_validation_from_value(value: &Value) -> Option<bool> {
    value.get(VULKAN_VALIDATION_KEY)?.as_bool()
}

fn normalize_locale(locale: &str) -> Option<String> {
    crate::i18n::LocaleId::parse(locale)
        .ok()
        .map(|id| id.to_string())
}

fn locale_from_value(value: &Value) -> Option<String> {
    let locale = value.get(LOCALE_KEY)?.as_str()?;
    normalize_locale(locale)
}

fn with_setting(mut value: Value, key: &str, setting: Value) -> Value {
    if !value.is_object() {
        value = json!({});
    }
    if let Some(map) = value.as_object_mut() {
        map.insert(key.to_string(), setting);
    }
    value
}

fn with_locale(value: Value, locale: &str) -> Value {
    with_setting(value, LOCALE_KEY, json!(locale))
}

#[cfg(test)]
mod tests {
    use super::{
        LOCALE_KEY, VULKAN_VALIDATION_KEY, locale_from_value, resolve_vulkan_validation,
        vulkan_validation_from_value, with_locale, with_setting,
    };
    use serde_json::json;

    #[test]
    fn reads_valid_locales_and_normalizes_them() {
        assert_eq!(
            locale_from_value(&json!({ "locale": "en" })),
            Some("en".to_string())
        );
        assert_eq!(
            locale_from_value(&json!({ "locale": "es" })),
            Some("es".to_string())
        );
        assert_eq!(
            locale_from_value(&json!({ "locale": "pt_BR" })),
            Some("pt-BR".to_string())
        );
        assert_eq!(
            locale_from_value(&json!({ "locale": "zh-hans" })),
            Some("zh-Hans".to_string())
        );
        assert_eq!(
            locale_from_value(&json!({ "locale": "not a locale" })),
            None
        );
        assert_eq!(locale_from_value(&json!({})), None);
    }

    #[test]
    fn only_an_absolute_projects_directory_is_used() {
        let absolute = std::env::temp_dir();
        let value = json!({ "projectsDirectory": absolute.to_string_lossy() });
        assert_eq!(super::projects_directory_from_value(&value), Some(absolute));
        for value in [json!({ "projectsDirectory": "relative" }), json!({})] {
            assert_eq!(super::projects_directory_from_value(&value), None);
        }
    }

    #[test]
    fn writing_locale_preserves_other_settings() {
        let value = with_locale(json!({ "locale": "en", "other": 7 }), "es");
        assert_eq!(value, json!({ "locale": "es", "other": 7 }));
    }

    #[test]
    fn writing_locale_replaces_non_object_settings() {
        let value = with_locale(json!("broken"), "en");
        assert_eq!(value, json!({ "locale": "en" }));
    }

    #[test]
    fn reads_persisted_vulkan_validation() {
        assert_eq!(
            vulkan_validation_from_value(&json!({ "vulkanValidation": true })),
            Some(true)
        );
        assert_eq!(
            vulkan_validation_from_value(&json!({ "vulkanValidation": false })),
            Some(false)
        );
        assert_eq!(
            vulkan_validation_from_value(&json!({ "vulkanValidation": "yes" })),
            None
        );
        assert_eq!(vulkan_validation_from_value(&json!({})), None);
    }

    #[test]
    fn persisted_vulkan_validation_wins_and_absent_falls_back_to_build_profile() {
        assert!(resolve_vulkan_validation(Some(true)));
        assert!(!resolve_vulkan_validation(Some(false)));
        assert_eq!(resolve_vulkan_validation(None), cfg!(debug_assertions));
    }

    #[test]
    fn writing_vulkan_validation_preserves_other_settings() {
        let value = with_setting(
            json!({ "locale": "en", "other": 7 }),
            VULKAN_VALIDATION_KEY,
            json!(false),
        );
        assert_eq!(
            value,
            json!({ "locale": "en", "other": 7, "vulkanValidation": false })
        );
    }

    #[test]
    fn setting_write_keeps_the_locale_key_out_of_the_merge_path() {
        let value = with_setting(json!({ "vulkanValidation": true }), LOCALE_KEY, json!("es"));
        assert_eq!(value, json!({ "vulkanValidation": true, "locale": "es" }));
    }
}
