//! Host-side wrapper for the plugin UI-modal capability.

use rai_plugin_api::{
    UI_MODAL_ABI_VERSION, UI_MODAL_MAX_MODALS, UI_MODAL_MAX_RESPONSE_BYTES, UiModalApiV1,
    UiModalDescriptorV1, UiModalStatus,
};

use crate::loader::LoadedPlugin;

/// One modal declared by a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginModalInfo {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
}

/// A loaded plugin exposing the UI-modal capability.
pub struct LoadedUiModalPlugin {
    _plugin: LoadedPlugin,
    /// Copied function table. Valid while `_plugin` keeps the library alive.
    pub api: UiModalApiV1,
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_version: String,
}

impl LoadedUiModalPlugin {
    /// Loads a plugin and validates the UI-modal capability.
    ///
    /// # Errors
    /// Returns a readable error for missing symbols, ABI mismatches or a plugin
    /// without the UI-modal capability.
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let plugin = LoadedPlugin::load(path).map_err(|error| error.to_string())?;
        let Some(api) = plugin.ui_modal() else {
            return Err(format!(
                "plugin {} does not expose the ui-modal capability",
                plugin.id
            ));
        };
        if api.abi_version != UI_MODAL_ABI_VERSION {
            return Err(format!(
                "ui-modal ABI mismatch: host expects v{UI_MODAL_ABI_VERSION}, plugin is v{}",
                api.abi_version
            ));
        }
        Ok(Self {
            plugin_id: plugin.id.clone(),
            plugin_name: plugin.name.clone(),
            plugin_version: plugin.version.clone(),
            _plugin: plugin,
            api,
        })
    }

    /// Returns declared modal descriptors.
    #[must_use]
    pub fn modals(&self) -> Vec<PluginModalInfo> {
        // # Safety: no arguments; plugin returns a count.
        let count = unsafe { (self.api.modal_count)() }.min(UI_MODAL_MAX_MODALS);
        let mut out = Vec::with_capacity(count as usize);
        for index in 0..count {
            let mut desc = UiModalDescriptorV1::empty();
            // # Safety: `desc` points to writable memory for one descriptor.
            let status = unsafe { (self.api.modal_get)(index, &mut desc) };
            if status != 0 {
                continue;
            }
            let Some(id) = read_plugin_str(desc.id_ptr, desc.id_len) else {
                continue;
            };
            let Some(title) = read_plugin_str(desc.title_ptr, desc.title_len) else {
                continue;
            };
            out.push(PluginModalInfo {
                id,
                title,
                width: desc.width,
                height: desc.height,
                resizable: (desc.flags & rai_plugin_api::UI_MODAL_FLAG_RESIZABLE) != 0,
            });
        }
        out
    }

    /// Sends an event to a modal and returns the UTF-8 JSON response.
    ///
    /// # Errors
    /// Returns a readable error when the plugin reports an error or returns
    /// invalid UTF-8.
    pub fn event(&self, modal_id: &str, event: &str, payload_json: &str) -> Result<String, String> {
        let mut buffer = vec![0u8; rai_plugin_api::UI_MODAL_MAX_TEXT_BYTES];
        loop {
            // # Safety: all pointers/lengths refer to valid buffers for this call.
            let rc = unsafe {
                (self.api.modal_event)(
                    modal_id.as_ptr(),
                    modal_id.len(),
                    event.as_ptr(),
                    event.len(),
                    payload_json.as_ptr(),
                    payload_json.len(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                )
            };
            if rc >= 0 {
                let written = usize::try_from(rc)
                    .map_err(|_| "plugin returned an invalid modal response length".to_string())?;
                if written > buffer.len() {
                    return Err(
                        "plugin returned a modal response longer than its buffer".to_string()
                    );
                }
                return String::from_utf8(buffer[..written].to_vec())
                    .map_err(|_| "plugin returned invalid UTF-8".to_string());
            }
            // `checked_neg` keeps a malicious `i64::MIN` status from overflowing.
            let code = rc
                .checked_neg()
                .ok_or_else(|| "plugin returned an invalid modal status".to_string())?;
            if code == i64::from(UiModalStatus::BufferTooSmall as i32) {
                if buffer.len() >= UI_MODAL_MAX_RESPONSE_BYTES {
                    return Err("plugin modal response is too large".to_string());
                }
                let next_len = buffer
                    .len()
                    .saturating_mul(2)
                    .min(UI_MODAL_MAX_RESPONSE_BYTES);
                buffer.resize(next_len, 0);
                continue;
            }
            let error = self.last_error_text();
            return Err(if error.is_empty() {
                format!("plugin modal event failed with status {code}")
            } else {
                error
            });
        }
    }

    /// Reads the last plugin error.
    #[must_use]
    pub fn last_error_text(&self) -> String {
        let mut buffer = [0u8; 512];
        // # Safety: the plugin writes into a local fixed-size buffer.
        let written = unsafe { (self.api.last_error)(buffer.as_mut_ptr(), buffer.len()) };
        let n = written.min(buffer.len().saturating_sub(1));
        std::str::from_utf8(&buffer[..n])
            .unwrap_or("unreadable plugin error")
            .trim_end_matches('\0')
            .to_string()
    }
}

fn read_plugin_str(ptr: *const u8, len: usize) -> Option<String> {
    if ptr.is_null() || len == 0 || len > rai_plugin_api::MAX_PLUGIN_STRING_BYTES {
        return None;
    }
    // # Safety: pointer/len come from a plugin descriptor valid while loaded.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}
