//! Worldgen plugin loading through the generic plugin descriptor.

use std::ffi::c_void;
use std::path::Path;

use rai_plugin_api::worldgen::WorldgenApiV1;

use crate::loader::LoadedPlugin;

/// A loaded worldgen plugin with its copied function table.
pub struct LoadedWorldgen {
    _plugin: LoadedPlugin,
    /// Copied function table. Valid while `_plugin` keeps the library alive.
    pub api: WorldgenApiV1,
    /// `None` for plugins without generated water. Same lifetime as `api`.
    pub water: Option<rai_plugin_api::WorldgenWaterApiV1>,
    pub plugin_id: String,
    pub plugin_version: String,
}

impl LoadedWorldgen {
    /// Loads a worldgen plugin through `rai_plugin_entry_v1`.
    ///
    /// # Errors
    ///
    /// Returns a readable error for missing symbols, ABI mismatches or a plugin
    /// without the worldgen capability.
    pub fn load(path: &Path) -> Result<Self, String> {
        let plugin = LoadedPlugin::load(path).map_err(|error| error.to_string())?;
        let Some(api) = plugin.worldgen() else {
            return Err(format!(
                "plugin {} does not expose the worldgen capability",
                plugin.id
            ));
        };
        let water = plugin.worldgen_water();
        Ok(Self {
            plugin_id: plugin.id.clone(),
            plugin_version: plugin.version.clone(),
            _plugin: plugin,
            api,
            water,
        })
    }

    /// Reads the last plugin error for a handle (or the global error).
    ///
    /// The pointer is forwarded to the plugin ABI; this crate never dereferences
    /// it itself. Validity is the caller's responsibility.
    #[must_use]
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn last_error_text(&self, world: *const c_void) -> String {
        let mut buffer = [0u8; 512];
        // # Safety: the plugin writes into a local fixed-size buffer.
        let written = unsafe { (self.api.last_error)(world, buffer.as_mut_ptr(), buffer.len()) };
        std::str::from_utf8(&buffer[..written.min(buffer.len() - 1)])
            .unwrap_or("unreadable plugin error")
            .trim_end_matches('\0')
            .to_string()
    }
}
