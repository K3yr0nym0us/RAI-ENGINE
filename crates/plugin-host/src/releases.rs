//! Built-in release metadata for official plugins.

use crate::manifest::PluginRelease;

pub const WORLDGEN_ID: &str = "world-gen";

#[cfg(windows)]
pub const WORLDGEN_LIBRARY: &str = "rai_worldgen.dll";
#[cfg(not(windows))]
pub const WORLDGEN_LIBRARY: &str = "librai_worldgen.so";

const WORLDGEN_NAME: &str = "World Generator";
const WORLDGEN_VERSION: &str = "2.0.0";
const WORLDGEN_CAPABILITIES: &[&str] = &["worldgen"];

#[cfg(windows)]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/worldgen-v2.0.0/rai-worldgen-2.0.0-win-x64.zip";
#[cfg(not(windows))]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/worldgen-v2.0.0/rai-worldgen-2.0.0-linux-x64.zip";

/// Must match the published `rai-worldgen-2.0.0-win-x64.zip` artifact.
const WORLDGEN_SHA256: Option<&str> =
    Some("118e8b13f1c7412b803c7ab1119644d7786bb5e42883785c7a8946340286518b");
const WORLDGEN_SIZE: u64 = 254_976;

/// Release metadata for the official World Generator plugin.
#[must_use]
pub fn worldgen_release() -> PluginRelease {
    PluginRelease {
        id: WORLDGEN_ID,
        name: WORLDGEN_NAME,
        version: WORLDGEN_VERSION,
        api_version: rai_plugin_api::PLUGIN_API_VERSION,
        capabilities: WORLDGEN_CAPABILITIES,
        library: WORLDGEN_LIBRARY,
        url: WORLDGEN_URL,
        sha256: WORLDGEN_SHA256,
        size: WORLDGEN_SIZE,
    }
}
