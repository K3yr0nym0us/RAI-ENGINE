//! Texture-upscale plugin loading through the generic plugin descriptor.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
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
    callback_failed: AtomicBool,
    caller_cancelled: &'a AtomicBool,
    on_progress: &'a (dyn Fn(u32) + Sync),
}

unsafe extern "C" fn progress_callback(userdata: *mut c_void, percent: u32) {
    if userdata.is_null() {
        return;
    }
    // # Safety: the host owns the boxed state for the whole synchronous
    // `upscale` call and forwards this pointer verbatim in `UpscaleParams`.
    // Plugins must only invoke the callback before returning from `upscale`;
    // invoking it later would outlive the box and violate the ABI contract.
    let state = unsafe { &*userdata.cast::<CallbackState<'_>>() };
    if state.callback_failed.load(Ordering::Relaxed) {
        state.cancelled.store(1, Ordering::Relaxed);
        return;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        state.cancelled.store(
            u32::from(state.caller_cancelled.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
        (state.on_progress)(percent.min(100));
    }));
    if result.is_err() {
        // Never let a host panic unwind across the C ABI boundary: stop the
        // work at the next tile boundary and skip further callbacks.
        state.callback_failed.store(true, Ordering::Relaxed);
        state.cancelled.store(1, Ordering::Relaxed);
    }
}

/// Drop guard owning a plugin-allocated output for the duration of the call.
/// Frees the output exactly once on every exit path (validation errors, plugin
/// failures and success) when the plugin actually populated a buffer.
struct OwnedUpscaleOutput {
    free_output: unsafe extern "C" fn(*const UpscaleOutput),
    output: UpscaleOutput,
}

impl OwnedUpscaleOutput {
    fn new(free_output: unsafe extern "C" fn(*const UpscaleOutput)) -> Self {
        Self {
            free_output,
            output: UpscaleOutput::empty(),
        }
    }
}

impl Drop for OwnedUpscaleOutput {
    fn drop(&mut self) {
        if !self.output.data.is_null() {
            // # Safety: `upscale` wrote this output and the plugin ABI requires
            // the host to free plugin-owned buffers through `free_output`.
            unsafe { (self.free_output)(&self.output) };
        }
    }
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
        let text = plugin_text(&buffer, written).unwrap_or("unknown");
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
        plugin_text(&buffer, written)
            .unwrap_or("unreadable plugin error")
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

        // Box the state so the plugin-visible pointers stay stable for the
        // duration of the call and are released only after it returns.
        let state = Box::new(CallbackState {
            cancelled: AtomicU32::new(u32::from(cancelled.load(Ordering::Relaxed))),
            callback_failed: AtomicBool::new(false),
            caller_cancelled: cancelled,
            on_progress,
        });
        let mut params = params;
        params.progress_userdata = std::ptr::from_ref(&*state).cast_mut().cast::<c_void>();
        params.cancelled = std::ptr::from_ref(&state.cancelled).cast::<u32>();

        let mut guard = OwnedUpscaleOutput::new(self.api.free_output);
        // # Safety: `params` describes `request.rgba` (validated above) and
        // both stay alive for the call; `guard.output` is writable contract
        // memory and the guard frees any plugin allocation on every path.
        let status = unsafe {
            (self.api.upscale)(
                request.rgba.as_ptr(),
                request.rgba.len(),
                &params,
                &mut guard.output,
            )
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
        Self::copy_output(&guard.output)
    }

    /// Copies a plugin output buffer, validating the reported shape first.
    /// The caller's [`OwnedUpscaleOutput`] guard frees the plugin buffer
    /// exactly once after this returns (success or error).
    fn copy_output(out: &UpscaleOutput) -> Result<UpscalePixels, String> {
        if out.data.is_null() || out.width == 0 || out.height == 0 {
            return Err("texture-upscale plugin returned an empty output".to_string());
        }
        let expected = expected_output_len(out.width, out.height).ok_or_else(|| {
            format!(
                "texture-upscale plugin returned oversized dimensions {width}x{height}",
                width = out.width,
                height = out.height
            )
        })?;
        if out.len != expected {
            return Err(format!(
                "texture-upscale plugin returned {len} bytes, expected {expected}",
                len = out.len
            ));
        }
        // # Safety: the plugin promises `len` valid bytes at `data` until freed;
        // `expected_output_len` guarantees `len <= isize::MAX`.
        let pixels = unsafe { std::slice::from_raw_parts(out.data, out.len) }.to_vec();
        Ok(UpscalePixels {
            pixels,
            width: out.width,
            height: out.height,
        })
    }
}

/// Computes the expected RGBA8 byte length with checked arithmetic. Returns
/// `None` when the dimensions overflow or exceed the slice size limit.
fn expected_output_len(width: u32, height: u32) -> Option<usize> {
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(4)?;
    let len = usize::try_from(bytes).ok()?;
    if isize::try_from(len).is_err() {
        return None;
    }
    Some(len)
}

/// Decodes the NUL-terminated UTF-8 text a plugin wrote into a fixed buffer,
/// clamping the reported length to the buffer and stopping at the first NUL.
fn plugin_text(buffer: &[u8], written: usize) -> Option<&str> {
    let bytes = &buffer[..written.min(buffer.len())];
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end]).ok()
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    static FREE_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn count_free(_out: *const UpscaleOutput) {
        FREE_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn progress_callback_swallows_host_panics_and_requests_cancel() {
        let caller_cancelled = AtomicBool::new(false);
        let state = Box::new(CallbackState {
            cancelled: AtomicU32::new(0),
            callback_failed: AtomicBool::new(false),
            caller_cancelled: &caller_cancelled,
            on_progress: &|_| panic!("progress handler failed"),
        });
        let userdata = std::ptr::from_ref(&*state).cast_mut().cast::<c_void>();
        // # Safety: `userdata` points to the live boxed state above.
        unsafe { progress_callback(userdata, 50) };
        assert_eq!(state.cancelled.load(Ordering::Relaxed), 1);
        assert!(state.callback_failed.load(Ordering::Relaxed));
        // Later callbacks keep the cancel flag raised and skip the handler.
        // # Safety: `userdata` still points to the live boxed state.
        unsafe { progress_callback(userdata, 75) };
        assert_eq!(state.cancelled.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn owned_output_frees_only_non_null_outputs_once() {
        FREE_CALLS.store(0, Ordering::Relaxed);
        drop(OwnedUpscaleOutput::new(count_free));
        assert_eq!(FREE_CALLS.load(Ordering::Relaxed), 0);

        {
            let mut guard = OwnedUpscaleOutput::new(count_free);
            guard.output = UpscaleOutput {
                data: std::ptr::NonNull::<u8>::dangling().as_ptr(),
                len: 4,
                width: 1,
                height: 1,
            };
        }
        assert_eq!(FREE_CALLS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn output_length_and_plugin_text_validate_bounds() {
        assert_eq!(expected_output_len(2, 3), Some(24));
        assert_eq!(expected_output_len(u32::MAX, u32::MAX), None);
        assert_eq!(expected_output_len(0, 4), Some(0));

        let buffer = *b"ok\0stale";
        assert_eq!(plugin_text(&buffer, 2), Some("ok"));
        assert_eq!(plugin_text(&buffer, 6), Some("ok"));
        assert_eq!(plugin_text(&buffer, usize::MAX), Some("ok"));
        assert_eq!(plugin_text(&buffer[..2], 2), Some("ok"));
    }
}
