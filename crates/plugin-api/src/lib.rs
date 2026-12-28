//! Stable C ABI for RAI-ENGINE plugins.
//!
//! A plugin is a dynamic library that exports [`PLUGIN_ENTRY_SYMBOL`] and fills
//! a [`PluginDescriptorV1`]. The host checks the API version and capabilities
//! before calling any capability-specific function pointer.
//!
//! The types in this crate must stay C-compatible: no Rust `String`, `Vec`,
//! trait objects or generic types cross the plugin boundary.

use std::ffi::c_void;

pub mod catalog;
pub mod texture_upscale;
pub mod ui_modal;
pub mod worldgen;
pub mod worldgen_limits;
pub mod worldgen_water;

pub use catalog::{CATALOG, PluginCatalogEntry};
pub use texture_upscale::{
    ABI_VERSION as TEXTURE_UPSCALE_ABI_VERSION, MAX_DIMENSION as TEXTURE_UPSCALE_MAX_DIMENSION,
    Status as TextureUpscaleStatus, TextureUpscaleApiV1, UpscaleOutput, UpscaleParams,
};
pub use ui_modal::{
    ABI_VERSION as UI_MODAL_ABI_VERSION, MAX_MODALS as UI_MODAL_MAX_MODALS,
    MAX_RESPONSE_BYTES as UI_MODAL_MAX_RESPONSE_BYTES, MAX_TEXT_BYTES as UI_MODAL_MAX_TEXT_BYTES,
    Status as UiModalStatus, UI_MODAL_FLAG_RESIZABLE, UiModalApiV1, UiModalDescriptorV1,
};
pub use worldgen::{
    ABI_VERSION as WORLDGEN_ABI_VERSION, CHUNK_SIZE as WORLDGEN_CHUNK_SIZE,
    Status as WorldgenStatus, WgChunkTextures, WgMeshBuffers, WgPlacement, WgScatterPlacements,
    WorldgenApiV1,
};
pub use worldgen_water::{
    ABI_VERSION as WORLDGEN_WATER_ABI_VERSION, MAX_COLUMNS as WORLDGEN_WATER_MAX_COLUMNS, WgWater,
    WgWaterColumn, WorldgenWaterApiV1,
};

/// Version of the generic plugin API implemented by this crate.
pub const PLUGIN_API_VERSION: u32 = 1;

/// Symbol the host resolves before reading [`PluginDescriptorV1`].
pub const PLUGIN_ENTRY_SYMBOL: &[u8] = b"rai_plugin_entry_v1\0";

/// Capability bit: the plugin exposes [`WorldgenApiV1`].
pub const PLUGIN_CAPABILITY_WORLDGEN: u64 = 1 << 0;

/// Capability bit: the plugin exposes [`TextureUpscaleApiV1`].
pub const PLUGIN_CAPABILITY_TEXTURE_UPSCALE: u64 = 1 << 1;

/// Capability bit: the plugin exposes [`UiModalApiV1`].
pub const PLUGIN_CAPABILITY_UI_MODAL: u64 = 1 << 2;

/// Capability bit: the worldgen plugin also exposes [`WorldgenWaterApiV1`].
pub const PLUGIN_CAPABILITY_WORLDGEN_WATER: u64 = 1 << 3;

/// Return codes for [`PluginEntryFn`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PluginStatus {
    /// Descriptor filled successfully.
    Ok = 0,
    /// The host passed a null descriptor pointer.
    NullArgument = 1,
    /// The plugin does not implement the host's API version.
    InvalidApiVersion = 2,
    /// An internal panic was caught at the boundary.
    InternalPanic = 3,
    /// The plugin does not support the requested operation.
    Unsupported = 4,
}

/// Upper bound for descriptor strings accepted from a plugin.
pub const MAX_PLUGIN_STRING_BYTES: usize = 4096;

/// UTF-8 string owned by the plugin and valid while the library is loaded.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PluginStr {
    pub ptr: *const u8,
    pub len: usize,
}

impl PluginStr {
    /// Builds a descriptor string from a static byte slice.
    #[must_use]
    pub const fn from_bytes(bytes: &'static [u8]) -> Self {
        Self {
            ptr: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    /// Reads the string as UTF-8.
    ///
    /// Returns `None` for a null pointer, an empty string, a length above
    /// [`MAX_PLUGIN_STRING_BYTES`], an overflowing address range or invalid
    /// UTF-8.
    ///
    /// # Safety
    ///
    /// `ptr` and `len` must describe a readable byte range owned by the loaded
    /// plugin that stays alive for the lifetime of the library. The returned
    /// `'static` borrow is only valid while the plugin library remains loaded;
    /// the host copies descriptor strings immediately after loading.
    #[must_use]
    pub unsafe fn as_str(&self) -> Option<&'static str> {
        if self.ptr.is_null() || self.len == 0 || self.len > MAX_PLUGIN_STRING_BYTES {
            return None;
        }
        (self.ptr as usize).checked_add(self.len)?;
        // # Safety: caller guarantees the range belongs to the loaded plugin;
        // null/empty, length and address-overflow checks keep the request sane.
        let bytes = unsafe { std::slice::from_raw_parts(self.ptr, self.len) };
        std::str::from_utf8(bytes).ok()
    }
}

/// Descriptor written by `rai_plugin_entry_v1`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PluginDescriptorV1 {
    /// Must equal [`PLUGIN_API_VERSION`].
    pub api_version: u32,
    /// Bitmask of `PLUGIN_CAPABILITY_*` values.
    pub capabilities: u64,
    /// Stable plugin identifier (`world-gen`, ...).
    pub id: PluginStr,
    /// Human-readable name.
    pub name: PluginStr,
    /// Plugin version string.
    pub version: PluginStr,
    /// Worldgen API when [`PLUGIN_CAPABILITY_WORLDGEN`] is set; otherwise null.
    pub worldgen: *const WorldgenApiV1,
    /// Texture-upscale API when [`PLUGIN_CAPABILITY_TEXTURE_UPSCALE`] is set;
    /// otherwise null.
    ///
    /// Appended additively (after `worldgen`): the host pre-initializes the
    /// descriptor with [`PluginDescriptorV1::empty`] before calling the
    /// entrypoint, so plugins built against the previous layout leave this
    /// tail field null and keep loading. That is why `PLUGIN_API_VERSION`
    /// stays at 1 and the new table carries its own
    /// [`TEXTURE_UPSCALE_ABI_VERSION`] instead of breaking the published
    /// worldgen 0.0.1 plugin.
    pub texture_upscale: *const TextureUpscaleApiV1,
    /// UI modal API when [`PLUGIN_CAPABILITY_UI_MODAL`] is set; otherwise null.
    ///
    /// Appended additively after `texture_upscale` (same backward-compat rule:
    /// old plugins leave it null because the host pre-initializes the
    /// descriptor).
    pub ui_modal: *const UiModalApiV1,
    /// Water of generated worlds when
    /// [`PLUGIN_CAPABILITY_WORLDGEN_WATER`] is set; otherwise null. Appended
    /// additively, so published worldgen plugins keep loading (without water).
    pub worldgen_water: *const WorldgenWaterApiV1,
}

impl PluginDescriptorV1 {
    /// Empty descriptor, used by the host before calling the plugin entrypoint.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            api_version: 0,
            capabilities: 0,
            id: PluginStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            name: PluginStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            version: PluginStr {
                ptr: std::ptr::null(),
                len: 0,
            },
            worldgen: std::ptr::null(),
            texture_upscale: std::ptr::null(),
            ui_modal: std::ptr::null(),
            worldgen_water: std::ptr::null(),
        }
    }
}

/// Signature of `rai_plugin_entry_v1`.
///
/// # Safety
///
/// `out` must point to writable memory for one [`PluginDescriptorV1`].
pub type PluginEntryFn = unsafe extern "C" fn(*mut PluginDescriptorV1) -> i32;

/// Opaque world handle shared by the worldgen API.
pub type WorldHandle = *mut c_void;
/// Read-only opaque world handle.
pub type WorldHandleConst = *const c_void;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_str_rejects_invalid_descriptor_strings() {
        let null = PluginStr {
            ptr: std::ptr::null(),
            len: 0,
        };
        assert!(unsafe { null.as_str() }.is_none());

        let empty = PluginStr::from_bytes(b"");
        assert!(unsafe { empty.as_str() }.is_none());

        let oversized = PluginStr {
            ptr: b"x".as_ptr(),
            len: MAX_PLUGIN_STRING_BYTES + 1,
        };
        assert!(unsafe { oversized.as_str() }.is_none());

        let invalid_utf8 = PluginStr::from_bytes(&[0xff, 0xfe]);
        assert!(unsafe { invalid_utf8.as_str() }.is_none());

        let valid = PluginStr::from_bytes(b"texture-upscale");
        assert_eq!(unsafe { valid.as_str() }, Some("texture-upscale"));
    }
}
