//! Generic plugin loading and descriptor validation.

use std::path::{Path, PathBuf};

use libloading::{Library, Symbol};
use rer_plugin_api::{
    PLUGIN_API_VERSION, PLUGIN_ENTRY_SYMBOL, PluginDescriptorV1, PluginEntryFn, PluginStatus,
    PluginStr, WORLDGEN_ABI_VERSION, WorldgenApiV1,
};

/// Errors produced while loading a plugin library.
#[derive(Debug)]
pub enum PluginError {
    /// The dynamic library could not be opened.
    Load(String),
    /// The generic entrypoint symbol is absent.
    MissingEntry,
    /// The entrypoint returned a non-success status.
    EntryFailed(i32),
    /// The plugin was built for a different generic API version.
    ApiMismatch { expected: u32, found: u32 },
    /// A descriptor string is null or not UTF-8.
    InvalidDescriptor(&'static str),
    /// The worldgen capability is declared but its table is missing.
    MissingWorldgenApi,
    /// The worldgen table uses a different ABI version.
    WorldgenApiMismatch { expected: u32, found: u32 },
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(message) => write!(formatter, "could not load plugin: {message}"),
            Self::MissingEntry => write!(
                formatter,
                "plugin entrypoint rer_plugin_entry_v1 is missing"
            ),
            Self::EntryFailed(status) => {
                write!(formatter, "plugin entrypoint returned status {status}")
            }
            Self::ApiMismatch { expected, found } => write!(
                formatter,
                "plugin API mismatch: host expects v{expected}, plugin is v{found}"
            ),
            Self::InvalidDescriptor(field) => {
                write!(formatter, "invalid plugin descriptor: {field}")
            }
            Self::MissingWorldgenApi => {
                write!(
                    formatter,
                    "plugin declares worldgen but does not expose its API table"
                )
            }
            Self::WorldgenApiMismatch { expected, found } => write!(
                formatter,
                "worldgen ABI mismatch: host expects v{expected}, plugin is v{found}"
            ),
        }
    }
}

impl std::error::Error for PluginError {}

/// A loaded plugin with its stable descriptor copied into host-owned memory.
pub struct LoadedPlugin {
    _library: Library,
    pub path: PathBuf,
    pub id: String,
    pub name: String,
    pub version: String,
    pub capabilities: u64,
    worldgen: Option<WorldgenApiV1>,
}

impl LoadedPlugin {
    /// Loads a plugin and validates its generic descriptor.
    ///
    /// # Errors
    ///
    /// Returns [`PluginError`] for missing symbols, version mismatches, invalid
    /// descriptors or a missing worldgen table.
    pub fn load(path: &Path) -> Result<Self, PluginError> {
        // # Safety: the library must export the documented C entrypoint.
        let library = unsafe { Library::new(path) }
            .map_err(|error| PluginError::Load(format!("{}: {error}", path.display())))?;
        // # Safety: symbol type is the C contract declared in rer-plugin-api.
        let entry: Symbol<PluginEntryFn> =
            unsafe { library.get(PLUGIN_ENTRY_SYMBOL) }.map_err(|_| PluginError::MissingEntry)?;

        let mut descriptor = PluginDescriptorV1::empty();
        // # Safety: the entrypoint writes one descriptor into the pointer.
        let status = unsafe { entry(&mut descriptor) };
        if status != PluginStatus::Ok as i32 {
            return Err(PluginError::EntryFailed(status));
        }
        if descriptor.api_version != PLUGIN_API_VERSION {
            return Err(PluginError::ApiMismatch {
                expected: PLUGIN_API_VERSION,
                found: descriptor.api_version,
            });
        }

        let id = descriptor_string(descriptor.id, "id")?;
        let name = descriptor_string(descriptor.name, "name")?;
        let version = descriptor_string(descriptor.version, "version")?;
        let capabilities = descriptor.capabilities;

        let worldgen = if capabilities & rer_plugin_api::PLUGIN_CAPABILITY_WORLDGEN != 0 {
            if descriptor.worldgen.is_null() {
                return Err(PluginError::MissingWorldgenApi);
            }
            // # Safety: the plugin promises a static table valid while loaded.
            let api = unsafe { *descriptor.worldgen };
            if api.abi_version != WORLDGEN_ABI_VERSION {
                return Err(PluginError::WorldgenApiMismatch {
                    expected: WORLDGEN_ABI_VERSION,
                    found: api.abi_version,
                });
            }
            Some(api)
        } else {
            None
        };

        Ok(Self {
            _library: library,
            path: path.to_path_buf(),
            id,
            name,
            version,
            capabilities,
            worldgen,
        })
    }

    /// Returns the worldgen API when the plugin declares that capability.
    #[must_use]
    pub fn worldgen(&self) -> Option<WorldgenApiV1> {
        self.worldgen
    }

    /// Human-readable capabilities for diagnostics.
    #[must_use]
    pub fn capability_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.capabilities & rer_plugin_api::PLUGIN_CAPABILITY_WORLDGEN != 0 {
            names.push("worldgen");
        }
        names
    }
}

fn descriptor_string(value: PluginStr, field: &'static str) -> Result<String, PluginError> {
    // # Safety: descriptor strings are static data owned by the loaded plugin.
    let text = unsafe { value.as_str() }.ok_or(PluginError::InvalidDescriptor(field))?;
    if text.trim().is_empty() {
        return Err(PluginError::InvalidDescriptor(field));
    }
    Ok(text.to_string())
}
