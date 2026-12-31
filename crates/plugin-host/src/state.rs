//! Persistent plugin state and install directories.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Host-side view of the user plugin directory.
#[derive(Debug, Clone)]
pub struct PluginHost {
    user_data_dir: PathBuf,
}

impl PluginHost {
    /// Creates a host rooted at the application user-data directory.
    #[must_use]
    pub fn new(user_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            user_data_dir: user_data_dir.into(),
        }
    }

    /// Root user-data directory.
    #[must_use]
    pub fn user_data_dir(&self) -> &Path {
        &self.user_data_dir
    }

    /// Directory that contains installed plugins and `state.json`.
    #[must_use]
    pub fn plugins_dir(&self) -> PathBuf {
        self.user_data_dir.join("plugins")
    }

    /// Directory for one plugin id.
    #[must_use]
    pub fn plugin_dir(&self, id: &str) -> PathBuf {
        self.plugins_dir().join(id)
    }

    /// Path of the shared plugin state file.
    #[must_use]
    pub fn state_path(&self) -> PathBuf {
        self.plugins_dir().join("state.json")
    }

    /// Reads the state as JSON. Missing or malformed state returns defaults.
    #[must_use]
    pub fn read_state(&self) -> Value {
        fs::read_to_string(self.state_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| json!({ "installed": {}, "enabled": [] }))
    }

    /// Writes the state atomically enough for the editor's single writer.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be created or the file cannot
    /// be serialized/written.
    pub fn write_state(&self, state: &Value) -> Result<(), String> {
        let path = self.state_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(
            &path,
            serde_json::to_string_pretty(state).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())
    }

    /// Returns the recorded library path if the file still exists.
    #[must_use]
    pub fn library_path(&self, id: &str) -> Option<PathBuf> {
        let state = self.read_state();
        let path = state
            .get("installed")?
            .get(id)?
            .get("libraryPath")?
            .as_str()?;
        let path = PathBuf::from(path);
        path.is_file().then_some(path)
    }

    /// Enables or disables an installed plugin.
    ///
    /// # Errors
    ///
    /// Returns an error if the state cannot be written.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let mut state = self.read_state();
        let list = state
            .as_object_mut()
            .ok_or_else(|| "plugin state is not an object".to_string())?
            .entry("enabled")
            .or_insert_with(|| json!([]));
        let list = list
            .as_array_mut()
            .ok_or_else(|| "plugin state 'enabled' is not an array".to_string())?;
        if enabled {
            if !list.iter().any(|value| value.as_str() == Some(id)) {
                list.push(json!(id));
            }
        } else {
            list.retain(|value| value.as_str() != Some(id));
        }
        self.write_state(&state)
    }

    /// Reads a plugin preference object.
    #[must_use]
    pub fn preferences(&self, id: &str) -> Value {
        self.read_state()
            .get("preferences")
            .and_then(|preferences| preferences.get(id))
            .cloned()
            .unwrap_or_else(|| json!({}))
    }

    /// Merges a preference patch into the plugin's preference object.
    pub fn update_preferences(&self, id: &str, patch: Value) {
        let mut state = self.read_state();
        let preferences = state
            .as_object_mut()
            .expect("plugin state is an object")
            .entry("preferences")
            .or_insert_with(|| json!({}));
        let current = preferences
            .as_object_mut()
            .expect("plugin preferences is an object")
            .entry(id)
            .or_insert_with(|| json!({}));
        if let (Some(current), Some(patch)) = (current.as_object_mut(), patch.as_object()) {
            for (key, value) in patch {
                current.insert(key.clone(), value.clone());
            }
        }
        let _ = self.write_state(&state);
    }

    /// Removes a plugin directory and its state records.
    ///
    /// # Errors
    ///
    /// Returns a clear error when the plugin library is still loaded: on
    /// Windows the DLL cannot be deleted while the engine holds it.
    pub fn uninstall(&self, id: &str) -> Result<(), String> {
        let dir = self.plugin_dir(id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|error| {
                if error.kind() == std::io::ErrorKind::PermissionDenied {
                    "The plugin stays loaded until the editor closes. Disable it, restart the editor and try again."
                        .to_string()
                } else {
                    error.to_string()
                }
            })?;
        }
        let mut state = self.read_state();
        if let Some(installed) = state.get_mut("installed").and_then(Value::as_object_mut) {
            installed.remove(id);
        }
        if let Some(enabled) = state.get_mut("enabled").and_then(Value::as_array_mut) {
            enabled.retain(|item| item.as_str() != Some(id));
        }
        self.write_state(&state)
    }
}

/// Returns an ISO-8601-like UTC timestamp without extra dependencies.
#[must_use]
pub fn now_epoch() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}
