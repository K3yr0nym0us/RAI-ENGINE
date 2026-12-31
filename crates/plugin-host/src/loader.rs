//! Generic plugin loading and descriptor validation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use libloading::{Library, Symbol};
use rai_plugin_api::{
    PLUGIN_API_VERSION, PLUGIN_CAPABILITY_TEXTURE_UPSCALE, PLUGIN_CAPABILITY_UI_MODAL,
    PLUGIN_ENTRY_SYMBOL, PluginDescriptorV1, PluginEntryFn, PluginStatus, PluginStr,
    TEXTURE_UPSCALE_ABI_VERSION, TextureUpscaleApiV1, UI_MODAL_ABI_VERSION, UiModalApiV1,
    WORLDGEN_ABI_VERSION, WorldgenApiV1,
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
    /// The texture-upscale capability is declared but its table is missing.
    MissingTextureUpscaleApi,
    /// The texture-upscale table uses a different ABI version.
    TextureUpscaleApiMismatch { expected: u32, found: u32 },
    /// The UI-modal capability is declared but its table is missing.
    MissingUiModalApi,
    /// The UI-modal table uses a different ABI version.
    UiModalApiMismatch { expected: u32, found: u32 },
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(message) => write!(formatter, "could not load plugin: {message}"),
            Self::MissingEntry => write!(
                formatter,
                "plugin entrypoint rai_plugin_entry_v1 is missing"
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
            Self::MissingTextureUpscaleApi => write!(
                formatter,
                "plugin declares texture-upscale but does not expose its API table"
            ),
            Self::TextureUpscaleApiMismatch { expected, found } => write!(
                formatter,
                "texture-upscale ABI mismatch: host expects v{expected}, plugin is v{found}"
            ),
            Self::MissingUiModalApi => write!(
                formatter,
                "plugin declares ui-modal but does not expose its API table"
            ),
            Self::UiModalApiMismatch { expected, found } => write!(
                formatter,
                "ui-modal ABI mismatch: host expects v{expected}, plugin is v{found}"
            ),
        }
    }
}

impl std::error::Error for PluginError {}

/// Returns the process-wide loaded instance of `path`.
///
/// Native plugins built with Rust register thread-local destructors and other
/// runtime state on every host thread that calls into them. Unloading the
/// library with `FreeLibrary`/`dlclose` leaves those callbacks dangling, so a
/// later thread exit can jump into unmapped code (ACCESS_VIOLATION). Keep each
/// loaded module alive for the rest of the process; updates take effect on the
/// next launch. Caching by canonical path also avoids growing the loader
/// reference count when a plugin is opened repeatedly.
fn keep_loaded(path: &Path) -> Result<&'static Library, PluginError> {
    static LOADED: OnceLock<Mutex<HashMap<PathBuf, &'static Library>>> = OnceLock::new();
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let loaded = LOADED.get_or_init(|| Mutex::new(HashMap::new()));
    let mut loaded = loaded.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(&library) = loaded.get(&key) {
        return Ok(library);
    }
    // # Safety: the library must export the documented C entrypoint.
    let library = unsafe { Library::new(path) }
        .map_err(|error| PluginError::Load(format!("{}: {error}", path.display())))?;
    let library: &'static Library = Box::leak(Box::new(library));
    loaded.insert(key, library);
    Ok(library)
}

/// A loaded plugin with its stable descriptor copied into host-owned memory.
pub struct LoadedPlugin {
    _library: &'static Library,
    pub path: PathBuf,
    pub id: String,
    pub name: String,
    pub version: String,
    pub capabilities: u64,
    worldgen: Option<WorldgenApiV1>,
    worldgen_water: Option<rai_plugin_api::WorldgenWaterApiV1>,
    texture_upscale: Option<TextureUpscaleApiV1>,
    ui_modal: Option<UiModalApiV1>,
}

impl LoadedPlugin {
    /// Loads a plugin and validates its generic descriptor.
    ///
    /// # Errors
    ///
    /// Returns [`PluginError`] for missing symbols, version mismatches, invalid
    /// descriptors or a missing worldgen table.
    pub fn load(path: &Path) -> Result<Self, PluginError> {
        let library = keep_loaded(path)?;
        // # Safety: symbol type is the C contract declared in rai-plugin-api.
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

        let worldgen = if capabilities & rai_plugin_api::PLUGIN_CAPABILITY_WORLDGEN != 0 {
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

        // Optional: a missing or unknown table only means no generated water.
        let worldgen_water = if capabilities & rai_plugin_api::PLUGIN_CAPABILITY_WORLDGEN_WATER != 0
            && worldgen.is_some()
            && !descriptor.worldgen_water.is_null()
        {
            // # Safety: the plugin promises a static table valid while loaded.
            let api = unsafe { *descriptor.worldgen_water };
            (api.abi_version == rai_plugin_api::WORLDGEN_WATER_ABI_VERSION).then_some(api)
        } else {
            None
        };

        let texture_upscale = if capabilities & PLUGIN_CAPABILITY_TEXTURE_UPSCALE != 0 {
            texture_upscale_gate(descriptor.texture_upscale.is_null())?;
            // # Safety: the plugin promises a static table valid while loaded.
            let api = unsafe { *descriptor.texture_upscale };
            if api.abi_version != TEXTURE_UPSCALE_ABI_VERSION {
                return Err(PluginError::TextureUpscaleApiMismatch {
                    expected: TEXTURE_UPSCALE_ABI_VERSION,
                    found: api.abi_version,
                });
            }
            Some(api)
        } else {
            None
        };

        let ui_modal = if capabilities & PLUGIN_CAPABILITY_UI_MODAL != 0 {
            if descriptor.ui_modal.is_null() {
                return Err(PluginError::MissingUiModalApi);
            }
            // # Safety: the plugin promises a static table valid while loaded.
            let api = unsafe { *descriptor.ui_modal };
            if api.abi_version != UI_MODAL_ABI_VERSION {
                return Err(PluginError::UiModalApiMismatch {
                    expected: UI_MODAL_ABI_VERSION,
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
            worldgen_water,
            texture_upscale,
            ui_modal,
        })
    }

    /// Returns the worldgen API when the plugin declares that capability.
    #[must_use]
    pub fn worldgen(&self) -> Option<WorldgenApiV1> {
        self.worldgen
    }

    /// Returns the generated-water API of a worldgen plugin that has one.
    #[must_use]
    pub fn worldgen_water(&self) -> Option<rai_plugin_api::WorldgenWaterApiV1> {
        self.worldgen_water
    }

    /// Returns the texture-upscale API when the plugin declares that capability.
    #[must_use]
    pub fn texture_upscale(&self) -> Option<TextureUpscaleApiV1> {
        self.texture_upscale
    }

    /// Returns the UI-modal API when the plugin declares that capability.
    #[must_use]
    pub fn ui_modal(&self) -> Option<UiModalApiV1> {
        self.ui_modal
    }

    /// Human-readable capabilities for diagnostics.
    #[must_use]
    pub fn capability_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.capabilities & rai_plugin_api::PLUGIN_CAPABILITY_WORLDGEN != 0 {
            names.push("worldgen");
        }
        if self.capabilities & PLUGIN_CAPABILITY_TEXTURE_UPSCALE != 0 {
            names.push("texture-upscale");
        }
        if self.capabilities & PLUGIN_CAPABILITY_UI_MODAL != 0 {
            names.push("ui-modal");
        }
        names
    }
}

/// Rejects a declared texture-upscale capability whose table pointer is null.
///
/// Kept as a pure gate so descriptor validation can be unit-tested without
/// loading a native library: an untrusted plugin that sets the capability
/// bit but exposes no table fails here, before any function pointer is used.
fn texture_upscale_gate(table_is_null: bool) -> Result<(), PluginError> {
    if table_is_null {
        Err(PluginError::MissingTextureUpscaleApi)
    } else {
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_upscale_gate_rejects_a_missing_table() {
        assert!(matches!(
            texture_upscale_gate(true),
            Err(PluginError::MissingTextureUpscaleApi)
        ));
        assert!(texture_upscale_gate(false).is_ok());
    }
}
