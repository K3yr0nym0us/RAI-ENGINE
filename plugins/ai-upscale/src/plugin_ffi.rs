//! C ABI facade of the texture-upscale plugin (`rai_ai_upscale.dll`).
//!
//! Single-allocator rule like worldgen: the plugin allocates the output
//! buffer and frees it through `free_output`. All logic runs behind
//! `catch_unwind`. The backend is the bundled Real-ESRGAN ncnn-Vulkan
//! binary invoked as a subprocess (see [`crate::processor`]); there is no
//! classic-filter fallback — a missing runtime fails the job clearly.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use rai_plugin_api::texture_upscale::{
    ABI_VERSION, Status, TextureUpscaleApiV1, UpscaleOutput, UpscaleParams,
};
use rai_plugin_api::{
    PLUGIN_API_VERSION, PLUGIN_CAPABILITY_TEXTURE_UPSCALE, PluginDescriptorV1, PluginStatus,
    PluginStr,
};

use crate::processor::{BACKEND_NAME, ProcError, upscale_rgba};

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_error(message: String) {
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = message;
    }
}

fn copy_text(text: &str, buffer: *mut u8, cap: usize) -> usize {
    if buffer.is_null() || cap == 0 {
        return text.len();
    }
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap - 1);
    // # Safety: the host guarantees `cap` writable bytes at `buffer`.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, n);
        *buffer.add(n) = 0;
    }
    n
}

/// # Safety
/// `buffer`/`cap` follow [`copy_text`] contract.
pub unsafe extern "C" fn tu_last_error(buffer: *mut u8, cap: usize) -> usize {
    let message = LAST_ERROR
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or_default();
    copy_text(&message, buffer, cap)
}

/// # Safety
/// `buffer`/`cap` follow [`copy_text`] contract.
pub unsafe extern "C" fn tu_backend_name(buffer: *mut u8, cap: usize) -> usize {
    copy_text(BACKEND_NAME, buffer, cap)
}

/// # Safety
/// `rgba` must point to `len` readable bytes matching `params` source
/// dimensions; `params` and `out` must be valid for the call.
pub unsafe extern "C" fn tu_upscale(
    rgba: *const u8,
    len: usize,
    params: *const UpscaleParams,
    out: *mut UpscaleOutput,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // # Safety: contract pointers validated just below.
        let params_ref = unsafe { params.as_ref() }.ok_or(Status::NullArgument)?;
        let out_ref = unsafe { out.as_mut() }.ok_or(Status::NullArgument)?;
        *out_ref = UpscaleOutput::empty();
        if rgba.is_null() {
            return Err(Status::NullArgument);
        }
        let expected =
            (u64::from(params_ref.src_width) * u64::from(params_ref.src_height) * 4) as usize;
        if len != expected {
            return Err(Status::InvalidDimensions);
        }
        // # Safety: the host promises `len` readable bytes at `rgba`.
        let src = unsafe { std::slice::from_raw_parts(rgba, len) };
        let progress_userdata = params_ref.progress_userdata;
        let progress = params_ref.progress;
        let cancelled_ptr = params_ref.cancelled;
        let (pixels, width, height) = upscale_rgba(
            src,
            params_ref,
            &|percent| {
                if let Some(callback) = progress {
                    // # Safety: userdata is forwarded verbatim from the host.
                    unsafe { callback(progress_userdata, percent) };
                }
            },
            &|| {
                !cancelled_ptr.is_null()
                    // # Safety: the contract points to an `AtomicU32`-compatible
                    // cell the host keeps alive for the call.
                    && unsafe { &*cancelled_ptr.cast::<std::sync::atomic::AtomicU32>() }
                        .load(std::sync::atomic::Ordering::Relaxed)
                        != 0
            },
        )
        .map_err(|error| match error {
            ProcError::Cancelled => Status::Cancelled,
            ProcError::Failed(message) => {
                set_error(message);
                Status::InternalPanic
            }
        })?;
        let boxed = pixels.into_boxed_slice();
        let byte_len = boxed.len();
        out_ref.data = Box::leak(boxed).as_mut_ptr();
        out_ref.len = byte_len;
        out_ref.width = width;
        out_ref.height = height;
        Ok(())
    }));
    match result {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(status)) => {
            if status == Status::InternalPanic {
                // `set_error` already recorded the readable message.
            } else {
                set_error(format!("{status:?}"));
            }
            status as i32
        }
        Err(panic) => {
            set_error(format!("panic en tu_upscale: {}", panic_message(&panic)));
            Status::InternalPanic as i32
        }
    }
}

/// # Safety
/// `out` must come from [`tu_upscale`] of this same DLL, freed exactly once.
pub unsafe extern "C" fn tu_free_output(out: *const UpscaleOutput) {
    // # Safety: contract pointer from this DLL.
    let Some(out_ref) = (unsafe { out.as_ref() }) else {
        return;
    };
    if out_ref.data.is_null() || out_ref.len == 0 {
        return;
    }
    let slice = std::ptr::slice_from_raw_parts_mut(out_ref.data, out_ref.len);
    // # Safety: allocated by `Box::leak` in `tu_upscale` with the same length.
    drop(unsafe { Box::from_raw(slice) });
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic desconocido".to_string()
    }
}

static TEXTURE_UPSCALE_API: TextureUpscaleApiV1 = TextureUpscaleApiV1 {
    abi_version: ABI_VERSION,
    upscale: tu_upscale,
    free_output: tu_free_output,
    last_error: tu_last_error,
    backend_name: tu_backend_name,
};

/// Generic plugin entrypoint used by `rai-plugin-host`.
///
/// # Safety
/// `out` must point to writable memory for one `PluginDescriptorV1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rai_plugin_entry_v1(out: *mut PluginDescriptorV1) -> i32 {
    if out.is_null() {
        return PluginStatus::NullArgument as i32;
    }
    let descriptor = PluginDescriptorV1 {
        api_version: PLUGIN_API_VERSION,
        capabilities: PLUGIN_CAPABILITY_TEXTURE_UPSCALE,
        id: PluginStr::from_bytes(b"texture-upscale"),
        name: PluginStr::from_bytes(b"AI Texture Upscale"),
        version: PluginStr::from_bytes(b"0.0.2"),
        worldgen: std::ptr::null(),
        texture_upscale: &TEXTURE_UPSCALE_API,
        ui_modal: std::ptr::null(),
        worldgen_water: std::ptr::null(),
    };
    // # Safety: caller guarantees writable memory for one descriptor.
    unsafe { out.write(descriptor) };
    PluginStatus::Ok as i32
}
