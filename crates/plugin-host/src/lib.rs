//! Host-side plugin system: state, install, loading and capability access.

pub mod install;
pub mod loader;
pub mod manifest;
pub mod releases;
pub mod state;
pub mod texture_upscale;
pub mod ui_modal;
pub mod worldgen;

pub use install::{InstallProgress, install_release};
pub use loader::{LoadedPlugin, PluginError};
pub use manifest::{MANIFEST_FILE, PluginManifest, PluginRelease};
pub use releases::{
    TEXTURE_UPSCALE_ID, TEXTURE_UPSCALE_LIBRARY, WORLDGEN_ID, WORLDGEN_LIBRARY,
    texture_upscale_release, worldgen_release,
};
pub use state::PluginHost;
pub use texture_upscale::{LoadedTextureUpscale, UpscalePixels, UpscaleRequest};
pub use ui_modal::{LoadedUiModalPlugin, PluginModalInfo};
pub use worldgen::LoadedWorldgen;
