//! Host-side plugin system: state, install, loading and capability access.

pub mod install;
pub mod loader;
pub mod manifest;
pub mod releases;
pub mod state;
pub mod worldgen;

pub use install::{InstallProgress, install_release};
pub use loader::{LoadedPlugin, PluginError};
pub use manifest::{MANIFEST_FILE, PluginManifest, PluginRelease};
pub use releases::{WORLDGEN_ID, WORLDGEN_LIBRARY, worldgen_release};
pub use state::PluginHost;
pub use worldgen::LoadedWorldgen;
