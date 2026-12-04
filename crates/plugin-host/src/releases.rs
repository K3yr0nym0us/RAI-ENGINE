//! Built-in release metadata for official plugins.

use crate::manifest::PluginRelease;

pub const WORLDGEN_ID: &str = "world-gen";

#[cfg(windows)]
pub const WORLDGEN_LIBRARY: &str = "rer_worldgen.dll";
#[cfg(not(windows))]
pub const WORLDGEN_LIBRARY: &str = "librer_worldgen.so";

const WORLDGEN_NAME: &str = "World Generator";
const WORLDGEN_VERSION: &str = "2.0.0";
const WORLDGEN_CAPABILITIES: &[&str] = &["worldgen"];

#[cfg(windows)]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RER-ENGINE/releases/download/worldgen-v2.0.0/rer-worldgen-2.0.0-win-x64.zip";
#[cfg(not(windows))]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RER-ENGINE/releases/download/worldgen-v2.0.0/rer-worldgen-2.0.0-linux-x64.zip";

/// Set this after publishing the final artifact. `None` disables installation.
const WORLDGEN_SHA256: Option<&str> = None;
const WORLDGEN_SIZE: u64 = 0;

/// Release metadata for the official World Generator plugin.
#[must_use]
pub fn worldgen_release() -> PluginRelease {
    PluginRelease {
        id: WORLDGEN_ID,
        name: WORLDGEN_NAME,
        version: WORLDGEN_VERSION,
        api_version: rer_plugin_api::PLUGIN_API_VERSION,
        capabilities: WORLDGEN_CAPABILITIES,
        library: WORLDGEN_LIBRARY,
        url: WORLDGEN_URL,
        sha256: WORLDGEN_SHA256,
        size: WORLDGEN_SIZE,
    }
}
