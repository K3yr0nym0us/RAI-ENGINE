//! Built-in release metadata for official plugins.

use crate::manifest::PluginRelease;

pub const WORLDGEN_ID: &str = "world-gen";

#[cfg(windows)]
pub const WORLDGEN_LIBRARY: &str = "rai_worldgen.dll";
#[cfg(not(windows))]
pub const WORLDGEN_LIBRARY: &str = "librai_worldgen.so";

const WORLDGEN_NAME: &str = "World Generator";
const WORLDGEN_VERSION: &str = "0.0.1";
const WORLDGEN_CAPABILITIES: &[&str] = &["worldgen"];

#[cfg(windows)]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/worldgen-v0.0.1/rai-worldgen-0.0.1-win-x64.zip";
#[cfg(not(windows))]
const WORLDGEN_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/worldgen-v0.0.1/rai-worldgen-0.0.1-linux-x64.zip";

/// Must match the published `rai-worldgen-0.0.1-win-x64.zip` artifact.
const WORLDGEN_SHA256: Option<&str> =
    Some("d5102c1770c3f294e3e16892ea2f32453186928f92bfe7587862cc76169b9c79");
const WORLDGEN_SIZE: u64 = 275_531;

pub const TEXTURE_UPSCALE_ID: &str = "texture-upscale";

#[cfg(windows)]
pub const TEXTURE_UPSCALE_LIBRARY: &str = "rai_ai_upscale.dll";
#[cfg(not(windows))]
pub const TEXTURE_UPSCALE_LIBRARY: &str = "librai_ai_upscale.so";

const TEXTURE_UPSCALE_NAME: &str = "AI Texture Upscale";
const TEXTURE_UPSCALE_VERSION: &str = "0.0.1";
const TEXTURE_UPSCALE_CAPABILITIES: &[&str] = &["texture-upscale"];

#[cfg(windows)]
const TEXTURE_UPSCALE_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/ai-upscale-v0.0.1/rai-texture-upscale-0.0.1-win-x64.zip";
#[cfg(not(windows))]
const TEXTURE_UPSCALE_URL: &str = "https://github.com/K3yr0nym0us/RAI-ENGINE/releases/download/ai-upscale-v0.0.1/rai-texture-upscale-0.0.1-linux-x64.zip";

/// Must match the published `rai-texture-upscale-0.0.1-win-x64.zip` artifact
/// (see `scripts/publish-ai-upscale.ps1`). `None` on Linux until that
/// artifact is published, which disables on-demand installation there.
#[cfg(windows)]
const TEXTURE_UPSCALE_SHA256: Option<&str> =
    Some("cf37c13a40b09512c879ac004a14e1a190fe79215cdb5585f318f13ebd0d6ac3");
#[cfg(not(windows))]
const TEXTURE_UPSCALE_SHA256: Option<&str> = None;
const TEXTURE_UPSCALE_SIZE: u64 = 3_834_061;

/// Release metadata for the official Texture Upscale plugin.
///
/// # Panics
/// Never panics; kept total like [`worldgen_release`].
#[must_use]
pub fn texture_upscale_release() -> PluginRelease {
    PluginRelease {
        id: TEXTURE_UPSCALE_ID,
        name: TEXTURE_UPSCALE_NAME,
        version: TEXTURE_UPSCALE_VERSION,
        api_version: rai_plugin_api::PLUGIN_API_VERSION,
        capabilities: TEXTURE_UPSCALE_CAPABILITIES,
        library: TEXTURE_UPSCALE_LIBRARY,
        url: TEXTURE_UPSCALE_URL,
        sha256: TEXTURE_UPSCALE_SHA256,
        size: TEXTURE_UPSCALE_SIZE,
    }
}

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
