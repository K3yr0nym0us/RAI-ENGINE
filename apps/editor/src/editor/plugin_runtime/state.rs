use std::path::{Path, PathBuf};

use serde_json::Value;

use super::ASSISTANT_ID;
use super::paths::{bundled_opencode_exe, resolved_opencode_exe};
use rai_plugin_host::{TEXTURE_UPSCALE_ID, WORLDGEN_ID};

// ---------------------------------------------------------------------------
// Estado en disco
// ---------------------------------------------------------------------------

pub(super) fn host() -> rai_plugin_host::PluginHost {
    rai_plugin_host::PluginHost::new(super::user_data_dir())
}

pub fn read_state() -> Value {
    host().read_state()
}

pub fn write_state(state: &Value) -> Result<(), String> {
    host().write_state(state)
}

pub fn worldgen_library_path() -> Option<String> {
    host()
        .library_path(WORLDGEN_ID)
        .map(|path| path.to_string_lossy().into_owned())
}

pub fn texture_upscale_library_path() -> Option<PathBuf> {
    host().library_path(TEXTURE_UPSCALE_ID)
}

/// Whether the texture-upscale plugin is installed and enabled.
pub fn texture_upscale_ready() -> bool {
    let state = host().read_state();
    state
        .get("enabled")
        .and_then(Value::as_array)
        .is_some_and(|enabled| {
            enabled
                .iter()
                .any(|id| id.as_str() == Some(TEXTURE_UPSCALE_ID))
        })
        && texture_upscale_library_path().is_some()
}

/// Indica si el catálogo puede ofrecer instalación on-demand en esta plataforma.
/// El asistente no es entrada del catálogo: el binario se instala junto al
/// editor en tiempo de build (build-dist / run.mjs); el runtime no descarga.
pub fn plugin_install_available(plugin_id: &str) -> bool {
    match plugin_id {
        WORLDGEN_ID => rai_plugin_host::worldgen_release().is_available(),
        TEXTURE_UPSCALE_ID => rai_plugin_host::texture_upscale_release().is_available(),
        _ => false,
    }
}

pub fn preferences(plugin_id: &str) -> Value {
    host().preferences(plugin_id)
}

pub fn update_preferences(plugin_id: &str, patch: Value) {
    host().update_preferences(plugin_id, patch);
}

pub(super) fn is_installed(id: &str) -> bool {
    // The assistant counts as installed whenever a runtime resolves, even
    // before any state record exists (fresh packaged install).
    if id == ASSISTANT_ID {
        return resolved_opencode_exe().is_some();
    }
    let state = read_state();
    let Some(record) = state
        .get("installed")
        .and_then(|installed| installed.get(id))
    else {
        return false;
    };
    if id == WORLDGEN_ID {
        return record
            .get("libraryPath")
            .and_then(Value::as_str)
            .is_some_and(|path| Path::new(path).is_file());
    }
    record
        .get("opencodePath")
        .and_then(Value::as_str)
        .is_some_and(|path| Path::new(path).is_file())
        && record
            .get("workspaceDir")
            .and_then(Value::as_str)
            .is_some_and(|path| Path::new(path).is_dir())
}

pub(super) fn is_enabled(id: &str) -> bool {
    // Bundled/user runtime presence alone enables the assistant; the
    // persisted enabled list only gates catalog plugins.
    if id == ASSISTANT_ID {
        return is_installed(id);
    }
    is_installed(id)
        && (id == WORLDGEN_ID
            || read_state()
                .get("enabled")
                .and_then(Value::as_array)
                .is_some_and(|list| list.iter().any(|value| value.as_str() == Some(id))))
}

/// Whether an OpenCode runtime resolves (bundled next to the editor first,
/// then the legacy user-data copy). This is the settings popup's
/// "runtime available" signal; no install step exists anymore.
pub fn assistant_installed() -> bool {
    is_installed(ASSISTANT_ID)
}

/// Whether the resolved runtime is the copy bundled with the packaged
/// editor. Bundled copies are never uninstalled from the editor.
pub fn assistant_bundled() -> bool {
    bundled_opencode_exe().is_file()
}

/// Returns the installed library path for a plugin id, if present.
pub fn library_path_for(plugin_id: &str) -> Option<std::path::PathBuf> {
    host().library_path(plugin_id)
}
