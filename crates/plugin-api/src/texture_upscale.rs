//! Texture upscale capability ABI.
//!
//! The plugin receives a decoded RGBA8 texture, a target size and a tile
//! budget (derived by the host from the detected VRAM) and returns the
//! upscaled RGBA8 pixels. Ownership follows the worldgen rule: the plugin
//! allocated the output buffer, so the plugin frees it through
//! [`TextureUpscaleApiV1::free_output`].
//!
//! The backend inside the plugin is interchangeable: a neural model or a
//! classic filter implement this same table. The host never assumes which
//! backend produced the pixels.
//!
//! Honesty note: the first shipped backend is classic (Lanczos resampling +
//! unsharp sharpening), not a neural network. Nothing in this ABI promises
//! learned inference; the capability name is `texture-upscale`.

use std::ffi::c_void;

/// Version of the texture-upscale ABI.
pub const ABI_VERSION: u32 = 1;

/// Hard ceiling for any texture dimension handled by this capability.
pub const MAX_DIMENSION: u32 = 4096;

/// Standard texture tier sides, ascending. A target tier is always one of
/// these sides (per-axis, preserving the source aspect ratio clamp).
pub const TIER_SIDES: [u32; 4] = [512, 1024, 2048, 4096];

/// Upscale operation status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    /// Success: `out` holds the upscaled pixels.
    Ok = 0,
    /// Null argument or invalid handle.
    NullArgument = 1,
    /// Dimensions out of range (zero, above [`MAX_DIMENSION`], length mismatch).
    InvalidDimensions = 2,
    /// The cancel flag was raised; no output is produced.
    Cancelled = 3,
    /// Panic caught at the FFI boundary.
    InternalPanic = 4,
    /// Output allocation failed.
    OutOfMemory = 5,
}

impl From<Status> for i32 {
    fn from(status: Status) -> Self {
        status as i32
    }
}

/// Progress callback: `(userdata, percent 0..=100)`.
pub type ProgressFn = unsafe extern "C" fn(*mut c_void, u32);

/// Parameters of one upscale call. Passed through a pointer so new fields
/// can be appended without breaking older plugins (they zero-fill tail
/// fields when the host pre-initializes the struct).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UpscaleParams {
    /// Source width in texels.
    pub src_width: u32,
    /// Source height in texels.
    pub src_height: u32,
    /// Target width in texels (1..=[`MAX_DIMENSION`]). Backends whose
    /// native scale overshoots (e.g. a ×4 neural model for a ×2 tier) may
    /// return a larger image; the host/editor fits it to this size.
    pub dst_width: u32,
    /// Target height in texels (1..=[`MAX_DIMENSION`]).
    pub dst_height: u32,
    /// Tile budget in texels per tile side. The backend processes the image
    /// in `tile_side x tile_side` output tiles so its working set stays
    /// bounded on low-VRAM machines.
    pub tile_side: u32,
    /// Unsharp-mask strength x100 (0 = off). Backends may ignore it.
    pub sharpen_x100: i32,
    /// Optional progress callback (percent by processed output rows). Must be
    /// invoked synchronously before `upscale` returns; the host owns
    /// `progress_userdata` only for the duration of that call.
    pub progress: Option<ProgressFn>,
    /// Opaque pointer forwarded to `progress`.
    pub progress_userdata: *mut c_void,
    /// Optional cancel flag: `0` = run, non-zero = cancel. Checked between
    /// tiles. Null means "never cancel".
    pub cancelled: *const u32,
}

impl UpscaleParams {
    /// Zeroed parameters for a request.
    #[must_use]
    pub const fn new(src_width: u32, src_height: u32, dst_width: u32, dst_height: u32) -> Self {
        Self {
            src_width,
            src_height,
            dst_width,
            dst_height,
            tile_side: 512,
            sharpen_x100: 35,
            progress: None,
            progress_userdata: std::ptr::null_mut(),
            cancelled: std::ptr::null(),
        }
    }
}

/// Output buffer owned by the plugin. Freed with
/// [`TextureUpscaleApiV1::free_output`]. `len` is in bytes (`width*height*4`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UpscaleOutput {
    /// RGBA8 pixels, row-major, no padding.
    pub data: *mut u8,
    /// Length of `data` in bytes.
    pub len: usize,
    /// Actual output width in texels (may differ from the requested target).
    pub width: u32,
    /// Actual output height in texels.
    pub height: u32,
}

impl UpscaleOutput {
    /// Empty output.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            data: std::ptr::null_mut(),
            len: 0,
            width: 0,
            height: 0,
        }
    }
}

/// Function table exported by a texture-upscale plugin.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct TextureUpscaleApiV1 {
    /// Must equal [`ABI_VERSION`].
    pub abi_version: u32,
    /// Upscales `rgba` (`src_width*src_height*4` bytes) per `params`, writing
    /// the result into `out`.
    pub upscale:
        unsafe extern "C" fn(*const u8, usize, *const UpscaleParams, *mut UpscaleOutput) -> i32,
    /// Frees an output produced by `upscale` (single allocator rule). The host
    /// calls it exactly once for every output whose `data` is non-null,
    /// including outputs left behind by a failed `upscale` call.
    pub free_output: unsafe extern "C" fn(*const UpscaleOutput),
    /// Copies the last error as UTF-8 into `buffer`; returns bytes written.
    pub last_error: unsafe extern "C" fn(*mut u8, usize) -> usize,
    /// Backend family name (UTF-8, static): e.g. `Real-ESRGAN ncnn-Vulkan
    /// (bundle)`. The host surfaces this string verbatim.
    pub backend_name: unsafe extern "C" fn(*mut u8, usize) -> usize,
}

/// Next standard tier side strictly above `current_side`, or `None` when the
/// source already reaches the 4096 ceiling.
#[must_use]
pub const fn next_tier_side(current_side: u32) -> Option<u32> {
    let mut i = 0;
    while i < TIER_SIDES.len() {
        if TIER_SIDES[i] > current_side {
            return Some(TIER_SIDES[i]);
        }
        i += 1;
    }
    None
}

/// Smallest standard tier side that covers `side` (any origin → that tier or
/// the ceiling when above it).
#[must_use]
pub const fn tier_covering(side: u32) -> u32 {
    let mut i = 0;
    while i < TIER_SIDES.len() {
        if TIER_SIDES[i] >= side {
            return TIER_SIDES[i];
        }
        i += 1;
    }
    MAX_DIMENSION
}

/// Tile side (texels) derived from a VRAM budget in MiB.
///
/// Conservative on small cards: unknown/zero VRAM and anything up to 6 GiB
/// gets 256-texel tiles, mid cards 512, large cards 1024. The classic CPU
/// backend tiles its working set with the same budget; a future GPU/neural
/// backend uses it as its VRAM tile budget.
#[must_use]
pub const fn tile_side_for_vram_mb(vram_mb: u64) -> u32 {
    if vram_mb > 10240 {
        1024
    } else if vram_mb > 2048 {
        // Includes the 2 GiB..10 GiB band (4 GiB cards included).
        if vram_mb > 6144 { 512 } else { 256 }
    } else {
        256
    }
}

/// Validates one upscale request host-side (before any FFI call).
///
/// # Errors
/// Returns the offending [`Status`] description suffix for diagnostics.
pub fn validate_request(rgba_len: usize, params: &UpscaleParams) -> Result<(), &'static str> {
    if params.src_width == 0
        || params.src_height == 0
        || params.dst_width == 0
        || params.dst_height == 0
    {
        return Err("zero dimension");
    }
    if params.src_width > MAX_DIMENSION
        || params.src_height > MAX_DIMENSION
        || params.dst_width > MAX_DIMENSION
        || params.dst_height > MAX_DIMENSION
    {
        return Err("dimension above the 4096 ceiling");
    }
    let expected = (u64::from(params.src_width) * u64::from(params.src_height) * 4) as usize;
    if rgba_len != expected {
        return Err("rgba length does not match source dimensions");
    }
    if params.tile_side == 0 {
        return Err("tile side must be greater than zero");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_progression_climbs_to_the_4k_ceiling() {
        assert_eq!(next_tier_side(0), Some(512));
        assert_eq!(next_tier_side(511), Some(512));
        assert_eq!(next_tier_side(512), Some(1024));
        assert_eq!(next_tier_side(1024), Some(2048));
        assert_eq!(next_tier_side(2048), Some(4096));
        assert_eq!(next_tier_side(4096), None);
        assert_eq!(next_tier_side(8192), None);
        assert_eq!(tier_covering(1), 512);
        assert_eq!(tier_covering(600), 1024);
        assert_eq!(tier_covering(4096), 4096);
        assert_eq!(tier_covering(9000), 4096);
    }

    #[test]
    fn tile_budget_is_conservative_on_4gb_cards() {
        assert_eq!(tile_side_for_vram_mb(0), 256);
        assert_eq!(tile_side_for_vram_mb(4096), 256);
        assert_eq!(tile_side_for_vram_mb(6144), 256);
        assert_eq!(tile_side_for_vram_mb(8192), 512);
        assert_eq!(tile_side_for_vram_mb(16384), 1024);
        assert_eq!(tile_side_for_vram_mb(65536), 1024);
    }

    #[test]
    fn request_validation_rejects_bad_shapes() {
        let ok = UpscaleParams::new(64, 32, 128, 64);
        assert!(validate_request(64 * 32 * 4, &ok).is_ok());
        assert!(validate_request(10, &ok).is_err());
        let too_big = UpscaleParams::new(64, 32, 8192, 64);
        assert!(validate_request(64 * 32 * 4, &too_big).is_err());
        let zero = UpscaleParams::new(0, 32, 128, 64);
        assert!(validate_request(0, &zero).is_err());
    }
}
