//! Shared user preferences for the native windows (launcher and editor).
//!
//! The launcher and the editor share this state: both read and write the same
//! `settings.json` under the user data directory.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

const SETTINGS_FILE: &str = "settings.json";
const LOCALE_KEY: &str = "locale";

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
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let existing = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_else(|| json!({}));
    let merged = with_locale(existing, &locale);
    let text = serde_json::to_string_pretty(&merged).map_err(|error| error.to_string())?;
    fs::write(&path, text).map_err(|error| error.to_string())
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

fn with_locale(mut value: Value, locale: &str) -> Value {
    if !value.is_object() {
        value = json!({});
    }
    if let Some(map) = value.as_object_mut() {
        map.insert(LOCALE_KEY.to_string(), json!(locale));
    }
    value
}

#[cfg(test)]
mod tests {
    use super::{locale_from_value, with_locale};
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
    fn writing_locale_preserves_other_settings() {
        let value = with_locale(json!({ "locale": "en", "other": 7 }), "es");
        assert_eq!(value, json!({ "locale": "es", "other": 7 }));
    }

    #[test]
    fn writing_locale_replaces_non_object_settings() {
        let value = with_locale(json!("broken"), "en");
        assert_eq!(value, json!({ "locale": "en" }));
    }
}
