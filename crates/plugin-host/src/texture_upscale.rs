//! Texture-upscale plugin loading through the generic plugin descriptor.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use rai_plugin_api::{TextureUpscaleApiV1, UpscaleOutput, UpscaleParams, texture_upscale};

use crate::loader::LoadedPlugin;

/// Enhanced pixels with their actual dimensions (a ×4-native backend may
/// overshoot the requested tier size; the caller fits it).
pub struct UpscalePixels {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A host-side upscale request.
pub struct UpscaleRequest<'a> {
    /// Decoded RGBA8 source pixels (`src_width * src_height * 4` bytes).
    pub rgba: &'a [u8],
    /// Source width in texels.
    pub src_width: u32,
    /// Source height in texels.
    pub src_height: u32,
    /// Target width in texels (1..=4096).
    pub dst_width: u32,
    /// Target height in texels (1..=4096).
    pub dst_height: u32,
    /// Tile side budget derived from the detected VRAM.
    pub tile_side: u32,
    /// Unsharp strength x100.
    pub sharpen_x100: i32,
}

/// State shared with the plugin for the duration of one call: the plugin
/// writes progress percentages and reads the cancel flag between tiles.
/// The cancel cell is refreshed from the caller's `AtomicBool` on every
/// progress callback, which is exactly the tile-boundary granularity the
/// ABI promises.
struct CallbackState<'a> {
    cancelled: AtomicU32,
    caller_cancelled: &'a AtomicBool,
    on_progress: &'a (dyn Fn(u32) + Sync),
}

unsafe extern "C" fn progress_callback(userdata: *mut c_void, percent: u32) {
    if userdata.is_null() {
        return;
    }
    // # Safety: the host owns the state for the duration of the call and the
    // userdata pointer is forwarded verbatim from `UpscaleParams`.
    let state = unsafe { &*userdata.cast::<CallbackState<'_>>() };
    state.cancelled.store(
        u32::from(state.caller_cancelled.load(Ordering::Relaxed)),
        Ordering::Relaxed,
    );
    (state.on_progress)(percent.min(100));
}

/// A loaded texture-upscale plugin with its copied function table.
pub struct LoadedTextureUpscale {
    _plugin: LoadedPlugin,
    /// Copied function table. Valid while `_plugin` keeps the library alive.
    pub api: TextureUpscaleApiV1,
    pub plugin_id: String,
    pub plugin_version: String,
}

impl LoadedTextureUpscale {
    /// Loads a texture-upscale plugin through `rai_plugin_entry_v1`.
    ///
    /// # Errors
    /// Returns a readable error for missing symbols, ABI mismatches or a
    /// plugin without the texture-upscale capability.
    pub fn load(path: &Path) -> Result<Self, String> {
        let plugin = LoadedPlugin::load(path).map_err(|error| error.to_string())?;
        let Some(api) = plugin.texture_upscale() else {
            return Err(format!(
                "plugin {} does not expose the texture-upscale capability",
                plugin.id
            ));
        };
        Ok(Self {
            plugin_id: plugin.id.clone(),
            plugin_version: plugin.version.clone(),
            _plugin: plugin,
            api,
        })
    }

    /// Backend family name reported by the plugin (e.g. `Real-ESRGAN
    /// ncnn-Vulkan (bundle)`). Surfaced verbatim to the UI.
    #[must_use]
    pub fn backend_name(&self) -> String {
        let mut buffer = [0u8; 128];
        // # Safety: the plugin writes into a local fixed-size buffer.
        let written = unsafe { (self.api.backend_name)(buffer.as_mut_ptr(), buffer.len()) };
        let text = std::str::from_utf8(&buffer[..written.min(buffer.len() - 1)])
            .unwrap_or("unknown")
            .trim_end_matches('\0');
        if text.is_empty() {
            "unknown".to_string()
        } else {
            text.to_string()
        }
    }

    /// Reads the last plugin error.
    #[must_use]
    pub fn last_error_text(&self) -> String {
        let mut buffer = [0u8; 512];
        // # Safety: the plugin writes into a local fixed-size buffer.
        let written = unsafe { (self.api.last_error)(buffer.as_mut_ptr(), buffer.len()) };
        std::str::from_utf8(&buffer[..written.min(buffer.len() - 1)])
            .unwrap_or("unreadable plugin error")
            .trim_end_matches('\0')
            .to_string()
    }

    /// Runs one upscale, copying the plugin-owned output into host memory.
    ///
    /// `on_progress` receives the percentages the plugin reports between
    /// tiles; `cancelled` is mirrored into the plugin-visible flag on each
    /// report.
    ///
    /// # Errors
    /// Dimension/length validation failures, plugin status codes and bad
    /// output shapes are returned as readable errors.
    pub fn upscale(
        &self,
        request: &UpscaleRequest<'_>,
        cancelled: &AtomicBool,
        on_progress: &(dyn Fn(u32) + Sync),
    ) -> Result<UpscalePixels, String> {
        let params = UpscaleParams {
            src_width: request.src_width,
            src_height: request.src_height,
            dst_width: request.dst_width,
            dst_height: request.dst_height,
            tile_side: request.tile_side,
            sharpen_x100: request.sharpen_x100,
            progress: Some(progress_callback),
            progress_userdata: std::ptr::null_mut(),
            cancelled: std::ptr::null(),
        };
        texture_upscale::validate_request(request.rgba.len(), &params)
            .map_err(|why| format!("invalid upscale request: {why}"))?;

        let state = CallbackState {
            cancelled: AtomicU32::new(u32::from(cancelled.load(Ordering::Relaxed))),
            caller_cancelled: cancelled,
            on_progress,
        };
        let mut params = params;
        params.progress_userdata = std::ptr::addr_of!(state).cast_mut().cast::<c_void>();
        params.cancelled = std::ptr::addr_of!(state.cancelled).cast::<u32>();

        let mut out = UpscaleOutput::empty();
        // # Safety: `params` describes `request.rgba` (validated above) and
        // both stay alive for the call; `out` is writable contract memory.
        let status = unsafe {
            (self.api.upscale)(request.rgba.as_ptr(), request.rgba.len(), &params, &mut out)
        };
        if status != 0 {
            let name = status_name(status);
            let detail = self.last_error_text();
            return Err(if detail.is_empty() {
                format!("texture-upscale plugin failed: {name}")
            } else {
                format!("texture-upscale plugin failed: {name}: {detail}")
            });
        }
        self.copy_output(&out)
    }

    /// Copies a plugin output buffer and frees it through the plugin table
    /// (single-allocator rule), validating the reported shape first.
    fn copy_output(&self, out: &UpscaleOutput) -> Result<UpscalePixels, String> {
        if out.data.is_null() || out.width == 0 || out.height == 0 {
            return Err("texture-upscale plugin returned an empty output".to_string());
        }
        let expected = (u64::from(out.width) * u64::from(out.height) * 4) as usize;
        if out.len != expected {
            return Err(format!(
                "texture-upscale plugin returned {len} bytes, expected {expected}",
                len = out.len
            ));
        }
        // # Safety: the plugin promises `len` valid bytes at `data` until freed.
        let pixels = unsafe { std::slice::from_raw_parts(out.data, out.len) }.to_vec();
        // # Safety: `out` came from this plugin's `upscale` call above.
        unsafe { (self.api.free_output)(out) };
        Ok(UpscalePixels {
            pixels,
            width: out.width,
            height: out.height,
        })
    }
}

fn status_name(code: i32) -> &'static str {
    match code {
        0 => "Ok",
        1 => "NullArgument",
        2 => "InvalidDimensions",
        3 => "Cancelled",
        4 => "InternalPanic",
        5 => "OutOfMemory",
        _ => "UnknownStatus",
    }
}
