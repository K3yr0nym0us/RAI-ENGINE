//! Plugin manifests and release metadata.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Marker file stored inside a plugin archive.
pub const MANIFEST_FILE: &str = "plugin.json";

/// Metadata required to install and load a plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub library: String,
    #[serde(default)]
    pub description: String,
}

impl PluginManifest {
    /// Parses a `plugin.json` document.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed JSON or an invalid manifest.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        // `serde_json` rechaza un BOM UTF-8 inicial (EF BB BF) con
        // "expected value at line 1 column 1"; el `plugin.json` del artefacto
        // publicado v2.0.0 lo trae (generado con `Set-Content -Encoding utf8`
        // en Windows PowerShell 5.1). Se retira antes de parsear.
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("invalid plugin.json: {error}"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Serializes the manifest for `plugin.json`.
    ///
    /// # Errors
    ///
    /// Returns an error if serialization fails.
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|error| error.to_string())
    }

    /// Validates ids, API version and the library file name.
    ///
    /// # Errors
    ///
    /// Returns a readable error for invalid metadata.
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        {
            return Err("plugin id must use lowercase letters, digits and '-'".to_string());
        }
        if self.name.trim().is_empty() || self.version.trim().is_empty() {
            return Err("plugin name and version cannot be empty".to_string());
        }
        if self.api_version == 0 {
            return Err("plugin api_version must be greater than zero".to_string());
        }
        validate_library_name(&self.library)?;
        Ok(())
    }

    /// Reads a manifest from a JSON value, rejecting invalid fields.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not match the manifest schema.
    pub fn from_value(value: Value) -> Result<Self, String> {
        let manifest: Self = serde_json::from_value(value)
            .map_err(|error| format!("invalid plugin manifest: {error}"))?;
        manifest.validate()?;
        Ok(manifest)
    }
}

/// A downloadable plugin release.
#[derive(Debug, Clone, Copy)]
pub struct PluginRelease {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub api_version: u32,
    pub capabilities: &'static [&'static str],
    pub library: &'static str,
    pub url: &'static str,
    /// `None` disables on-demand installation for this platform.
    pub sha256: Option<&'static str>,
    pub size: u64,
}

impl PluginRelease {
    /// Whether the release can be installed on this platform.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.sha256.is_some()
    }

    /// Builds the manifest used when the archive has no `plugin.json`.
    #[must_use]
    pub fn manifest(&self) -> PluginManifest {
        PluginManifest {
            id: self.id.to_string(),
            name: self.name.to_string(),
            version: self.version.to_string(),
            api_version: self.api_version,
            capabilities: self
                .capabilities
                .iter()
                .map(|item| (*item).to_string())
                .collect(),
            library: self.library.to_string(),
            description: String::new(),
        }
    }
}

fn validate_library_name(library: &str) -> Result<(), String> {
    if library.is_empty() {
        return Err("plugin library cannot be empty".to_string());
    }
    if Path::new(library).components().count() != 1 {
        return Err("plugin library must be a single file name".to_string());
    }
    if library == "." || library == ".." || library.contains('/') || library.contains('\\') {
        return Err("plugin library must be a single file name".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::PluginManifest;

    #[test]
    fn manifest_rejects_path_traversal_in_library_name() {
        let json = br#"{
            "id": "world-gen",
            "name": "World Generator",
            "version": "1.0.0",
            "api_version": 1,
            "capabilities": ["worldgen"],
            "library": "../evil.dll"
        }"#;
        assert!(PluginManifest::from_json(json).is_err());
    }

    #[test]
    fn manifest_accepts_a_utf8_bom_prefix() {
        // Bytes exactos del `plugin.json` del artefacto v2.0.0 publicado:
        // BOM UTF-8 (EF BB BF, de `Set-Content -Encoding utf8` en PS 5.1)
        // seguido del JSON. Sin retirar el BOM, `serde_json` falla con
        // "expected value at line 1 column 1".
        let mut json = vec![0xEF, 0xBB, 0xBF];
        json.extend_from_slice(
            br#"{
            "id": "world-gen",
            "name": "World Generator",
            "version": "2.0.0",
            "api_version": 1,
            "capabilities": ["worldgen"],
            "library": "rai_worldgen.dll"
        }"#,
        );
        let manifest = PluginManifest::from_json(&json).expect("BOM manifest");
        assert_eq!(manifest.id, "world-gen");
        assert_eq!(manifest.library, "rai_worldgen.dll");
    }

    #[test]
    fn manifest_accepts_a_single_library_file() {
        let json = br#"{
            "id": "world-gen",
            "name": "World Generator",
            "version": "1.0.0",
            "api_version": 1,
            "capabilities": ["worldgen"],
            "library": "rai_worldgen.dll"
        }"#;
        let manifest = PluginManifest::from_json(json).expect("valid manifest");
        assert_eq!(manifest.id, "world-gen");
        assert_eq!(manifest.capabilities, vec!["worldgen"]);
    }
}
