//! Loads the World Generator plugin through `rai-plugin-host`.
//!
//! The engine only consumes the stable `WorldgenApiV1` table. The host handles
//! the generic plugin descriptor and ABI checks.

use std::ffi::c_void;
use std::ops::Deref;
use std::path::Path;

use rai_plugin_api::worldgen::WorldgenApiV1;

/// Loaded worldgen function table. The backing library stays alive through
/// [`rai_plugin_host::worldgen::LoadedWorldgen`].
pub struct WorldgenLibrary {
    inner: rai_plugin_host::worldgen::LoadedWorldgen,
}

impl WorldgenLibrary {
    /// Loads a worldgen plugin from an installed library path.
    ///
    /// # Errors
    ///
    /// Returns a readable message if the plugin is missing, uses an incompatible
    /// ABI or does not expose the worldgen capability.
    pub fn load(path: &Path) -> Result<Self, String> {
        let inner = rai_plugin_host::worldgen::LoadedWorldgen::load(path)?;
        Ok(Self { inner })
    }

    /// Copied worldgen API table.
    #[must_use]
    pub fn api(&self) -> &WorldgenApiV1 {
        &self.inner.api
    }

    /// Generated-water table of plugins that have it.
    #[must_use]
    pub fn water(&self) -> Option<rai_plugin_api::WorldgenWaterApiV1> {
        self.inner.water
    }

    /// Reads the last plugin error for a handle (or the global error).
    #[must_use]
    pub(crate) fn last_error_text(&self, world: *const c_void) -> String {
        self.inner.last_error_text(world)
    }
}

impl Deref for WorldgenLibrary {
    type Target = WorldgenApiV1;

    fn deref(&self) -> &Self::Target {
        &self.inner.api
    }
}
