//! Real-ESRGAN backend: super-resolution by the bundled
//! `real-esrgan-ncnn-vulkan` binary (upstream
//! <https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan>, portable build from
//! <https://github.com/xinntao/Real-ESRGAN> release v0.2.5.0).
//!
//! The plugin never fakes enhancement: it writes the source texture as a
//! temporary PNG, invokes the bundled ncnn-Vulkan CLI as a subprocess with
//! `-i/-o/-s/-t/-m/-n/-f` and returns whatever the neural model produced.
//! If the binary or its models are missing the job fails with a clear
//! message; there is no classic-filter fallback.
//!
//! Bundle resolution (no ABI change needed): the plugin locates its own
//! DLL directory and looks for `real-esrgan/` underneath (the installed
//! layout), then the DLL directory itself, and finally the
//! `RAI_REAL_ESRGAN_DIR` override (dev/manual testing).
//!
//! Scale mapping: the bundled model is native ×2 (`realesr-animevideov3`
//! with files `realesr-animevideov3-x2.{param,bin}`), and the CLI runs it
//! with `-s 2`. Editor tiers grow ×2 (512 → 1024 → 2048 → 4096), so the
//! CLI produces the requested next tier directly; `fit_to_dst` only fits
//! non-standard requests whose target differs from 2× the source and is a
//! byte-exact no-op for standard next-tier requests. (The old x4plus
//! bundle had to run at `-s 4`: its sub-native scales crop the top-left
//! region of the ×4 output instead of downsampling it.)
//!
//! Progress is phase-based, not per-tile: 10 = input prepared, 50 = neural
//! inference running on the GPU (unknown duration), 100 = output read.
//! Cancellation kills the child process (subprocess cancellation, not
//! between-tile cooperation). A 15-minute timeout bounds runaway jobs.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rai_plugin_api::texture_upscale::{Status, UpscaleParams, validate_request};

/// Backend name reported through the ABI `backend_name` slot.
pub const BACKEND_NAME: &str = "Real-ESRGAN ncnn-Vulkan (bundle)";

/// Native ×2 model shipped in the bundle. The CLI appends `-x{scale}` to
/// this base name and loads `realesr-animevideov3-x2.{param,bin}`.
const MODEL_X2: &str = "realesr-animevideov3";

/// Hard timeout for one subprocess invocation.
const INFERENCE_TIMEOUT: Duration = Duration::from_secs(900);

/// Failure of the backend, classified for the FFI layer.
#[derive(Debug, PartialEq)]
pub enum ProcError {
    /// Caller cancelled; the child was killed.
    Cancelled,
    /// A readable, user-facing failure (missing runtime, CLI error, ...).
    Failed(String),
}

impl From<ProcError> for Status {
    fn from(error: ProcError) -> Self {
        match error {
            ProcError::Cancelled => Status::Cancelled,
            ProcError::Failed(_) => Status::InternalPanic,
        }
    }
}

/// Caps a large tile when the source holds a full square tile of that size.
///
/// Empirical matrix (RTX 3060 12 GB, bundled `realesrgan-ncnn-vulkan`,
/// scale 2, synthetic gradient+noise+shapes PNGs): square inputs
/// 1024² and 2048² with tile 1024 made ncnn exit 0 with an all-zero RGBA
/// output and `vkAllocateMemory failed -2` on stderr, while the same
/// inputs at tiles 512/256/0 succeeded, as did non-square workloads at
/// tile 1024 — including a 2048×512 input whose 4096×1024 output has the
/// same area as the failing 2048² output. The failing shape is therefore
/// a full square 1024×1024 tile, not output area alone; cap it to 512 up
/// front. The zero-output retry in `run_cli` stays as the safety net for
/// other GPUs/drivers and untested shapes.
#[must_use]
pub fn effective_tile_size(tile_side: u32, src_width: u32, src_height: u32) -> u32 {
    if tile_side >= 1024 && src_width >= 1024 && src_height >= 1024 {
        512
    } else {
        tile_side
    }
}

/// Tile sizes to attempt, in order, when an attempt yields all-zero
/// output: halve from the requested tile down to the 256 floor
/// (1024 → 512 → 256). A tile already at/below the floor is tried once.
#[must_use]
pub fn retry_tile_sequence(tile_side: u32) -> Vec<u32> {
    let mut sequence = Vec::new();
    let mut current = tile_side;
    loop {
        sequence.push(current);
        if current <= 256 {
            break;
        }
        current = (current / 2).max(256);
    }
    sequence
}

/// Native output scale of the bundled model. It matches the editor's ×2
/// tier progression, so the CLI writes the next tier directly.
pub const MODEL_NATIVE_SCALE: u32 = 2;

/// Fits native-scale CLI output to the exact requested size when they
/// differ (byte-exact passthrough when the native ×2 output already
/// matches the requested tier). The requested size preserves the source
/// aspect (editor tiers), so this is a uniform resample, never a stretch.
fn fit_to_dst(
    pixels: &[u8],
    width: u32,
    height: u32,
    dst_width: u32,
    dst_height: u32,
) -> Result<Vec<u8>, ProcError> {
    if width == dst_width && height == dst_height {
        return Ok(pixels.to_vec());
    }
    let buffer = image::ImageBuffer::from_raw(width, height, pixels.to_vec()).ok_or_else(|| {
        ProcError::Failed("la salida del modelo no coincide con sus dimensiones".into())
    })?;
    let resized = image::DynamicImage::ImageRgba8(buffer).resize_exact(
        dst_width,
        dst_height,
        image::imageops::FilterType::Triangle,
    );
    Ok(resized.to_rgba8().into_raw())
}

/// Resolved bundled runtime (exe + models directory).
#[derive(Debug, Clone)]
pub struct Bundle {
    pub exe: PathBuf,
    pub models_dir: PathBuf,
}

fn exe_file_name() -> &'static str {
    if cfg!(windows) {
        "realesrgan-ncnn-vulkan.exe"
    } else {
        "realesrgan-ncnn-vulkan"
    }
}

/// Directory containing the loaded plugin library (its own module path).
fn module_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        unsafe extern "system" {
            fn GetModuleHandleExW(
                flags: u32,
                module_name: *const c_void,
                module: *mut *mut c_void,
            ) -> i32;
            fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
        }
        // FROM_ADDRESS: an address inside the module identifies it.
        // UNCHANGED_REFCOUNT: we never release the handle; the module stays
        // loaded because we are executing code inside it.
        const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
        const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;
        let mut module: *mut c_void = std::ptr::null_mut();
        // # Safety: `upscale_rgba` lives in this loaded library and
        // `module` is writable contract memory for the out-handle.
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                upscale_rgba as *const () as *const c_void,
                &mut module,
            )
        };
        if found == 0 || module.is_null() {
            return None;
        }
        // `written >= size` means the path was truncated: retry growing
        // the buffer instead of giving up (long install paths).
        for size in [1024u32, 4096, 16_384, 32_768] {
            let mut buffer = vec![0u16; size as usize];
            // # Safety: `buffer` is writable and `module` is the real
            // HMODULE resolved above from our own function address.
            let written = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), size) } as usize;
            if written == 0 {
                return None;
            }
            if written < buffer.len() {
                buffer.truncate(written);
                let path = PathBuf::from(String::from_utf16_lossy(&buffer));
                return path.parent().map(Path::to_path_buf);
            }
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        use std::ffi::{CStr, c_char, c_void};
        #[repr(C)]
        struct DlInfo {
            dli_fname: *const c_char,
            dli_fbase: *mut c_void,
            dli_sname: *const c_char,
            dli_saddr: *mut c_void,
        }
        unsafe extern "C" {
            fn dladdr(addr: *const c_void, info: *mut DlInfo) -> i32;
        }
        let mut info = DlInfo {
            dli_fname: std::ptr::null(),
            dli_fbase: std::ptr::null_mut(),
            dli_sname: std::ptr::null(),
            dli_saddr: std::ptr::null_mut(),
        };
        // # Safety: `info` is writable contract memory for `dladdr`; the
        // address points inside this loaded library.
        let found = unsafe { dladdr(upscale_rgba as *const () as *const c_void, &mut info) };
        if found == 0 || info.dli_fname.is_null() {
            return None;
        }
        // # Safety: `dladdr` promises a valid C string in `dli_fname`.
        let text = unsafe { CStr::from_ptr(info.dli_fname) }
            .to_string_lossy()
            .into_owned();
        PathBuf::from(text).parent().map(Path::to_path_buf)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

fn bundle_from_dir(dir: &Path) -> Option<Bundle> {
    let exe = dir.join(exe_file_name());
    let models_dir = dir.join("models");
    exe.is_file().then_some(Bundle { exe, models_dir })
}

/// Resolves the bundled runtime. Order: `RAI_REAL_ESRGAN_DIR` override,
/// `<plugin dir>/real-esrgan`, `<plugin dir>`.
pub fn resolve_bundle() -> Result<Bundle, String> {
    let override_dir = std::env::var("RAI_REAL_ESRGAN_DIR").ok();
    let override_path = override_dir
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(Path::new);
    resolve_bundle_with(override_path, module_dir().as_deref())
}

/// Pure core of [`resolve_bundle`] over already-resolved inputs, so tests
/// can exercise the search order and the searched-dirs message without
/// mutating process-wide environment variables. A blank override is
/// ignored (never pushed into the searched list).
fn resolve_bundle_with(
    override_dir: Option<&Path>,
    module_dir: Option<&Path>,
) -> Result<Bundle, String> {
    let mut searched = Vec::new();
    if let Some(dir) = override_dir.filter(|dir| !dir.to_string_lossy().trim().is_empty()) {
        let dir = dir.to_path_buf();
        searched.push(dir.clone());
        if dir.is_file() {
            // The override points straight at the executable.
            let exe = dir;
            if let Some(parent) = exe.parent() {
                let models_dir = parent.join("models");
                return Ok(Bundle { exe, models_dir });
            }
        } else if let Some(bundle) = bundle_from_dir(&dir) {
            return finish(bundle);
        } else if let Some(bundle) = bundle_from_dir(&dir.join("real-esrgan")) {
            return finish(bundle);
        }
    }
    if let Some(dir) = module_dir {
        searched.push(dir.join("real-esrgan"));
        if let Some(bundle) = bundle_from_dir(&dir.join("real-esrgan")) {
            return finish(bundle);
        }
        searched.push(dir.to_path_buf());
        if let Some(bundle) = bundle_from_dir(dir) {
            return finish(bundle);
        }
    }
    Err(format!(
        "falta el runtime Real-ESRGAN: no se encontró {exe} junto al plugin (buscado en: {dirs}). \
         Reinstala el plugin Texture Upscale con su paquete completo.",
        exe = exe_file_name(),
        dirs = searched
            .iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn finish(bundle: Bundle) -> Result<Bundle, String> {
    if !bundle.models_dir.is_dir() {
        return Err(format!(
            "falta el directorio de modelos Real-ESRGAN junto al ejecutable ({}). \
             Reinstala el plugin Texture Upscale con su paquete completo.",
            bundle.models_dir.display()
        ));
    }
    Ok(bundle)
}

/// Returns the bundled native ×2 model base name when its files exist.
/// The CLI resolves `realesr-animevideov3` at `-s 2` to
/// `realesr-animevideov3-x2.{param,bin}`.
pub fn choose_model(models_dir: &Path) -> Result<String, String> {
    let param = format!("{MODEL_X2}-x{MODEL_NATIVE_SCALE}.param");
    if models_dir.join(&param).is_file() {
        return Ok(MODEL_X2.to_string());
    }
    Err(format!(
        "no hay modelo Real-ESRGAN x{MODEL_NATIVE_SCALE} en {} (se esperaba {param})",
        models_dir.display()
    ))
}

/// CLI arguments for one invocation (GPU left to the binary's default
/// auto-selection: `-g` is deliberately omitted).
#[must_use]
pub fn build_args(
    input: &Path,
    output: &Path,
    scale: u32,
    tile_side: u32,
    models_dir: &Path,
    model: &str,
) -> Vec<String> {
    vec![
        "-i".to_string(),
        input.display().to_string(),
        "-o".to_string(),
        output.display().to_string(),
        "-s".to_string(),
        scale.to_string(),
        "-t".to_string(),
        tile_side.to_string(),
        "-m".to_string(),
        models_dir.display().to_string(),
        "-n".to_string(),
        model.to_string(),
        "-f".to_string(),
        "png".to_string(),
    ]
}

static WORK_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Encodes the CLI input as RGB (no alpha channel). The bundled
/// `realesr-animevideov3` x2 model produces an all-zero image when given a
/// 4-channel RGBA PNG (including fully opaque textures), while RGB input
/// works. Alpha is restored over the enhanced output by [`restore_alpha`].
fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, ProcError> {
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    for pixel in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&pixel[..3]);
    }
    let buffer = image::ImageBuffer::from_raw(width, height, rgb)
        .ok_or_else(|| ProcError::Failed("los píxeles no coinciden con las dimensiones".into()))?;
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(buffer)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| {
            ProcError::Failed(format!("no se pudo codificar la entrada PNG: {error}"))
        })?;
    Ok(out)
}

/// Decodes the CLI's RGB PNG output to RGBA (alpha 255) and reports
/// whether every raw output byte was zero (the backend's failed-allocation
/// shape before alpha is restored).
fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32, bool), ProcError> {
    let image = image::load_from_memory(bytes).map_err(|error| {
        ProcError::Failed(format!("no se pudo leer la salida del modelo: {error}"))
    })?;
    let all_zero = image.as_bytes().iter().all(|&byte| byte == 0);
    let (w, h) = (image.width(), image.height());
    Ok((image.to_rgba8().into_raw(), w, h, all_zero))
}

/// Replaces the (opaque) output alpha with the source alpha scaled to the
/// final output dimensions, matching the CLI's separate alpha upscale.
fn restore_alpha(
    output_rgba: &mut [u8],
    out_width: u32,
    out_height: u32,
    src_rgba: &[u8],
    src_width: u32,
    src_height: u32,
) -> Result<(), ProcError> {
    let expected_out = (out_width as usize)
        .checked_mul(out_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| ProcError::Failed("dimensiones de salida inválidas".into()))?;
    if output_rgba.len() != expected_out {
        return Err(ProcError::Failed(
            "los píxeles de salida no coinciden con sus dimensiones".into(),
        ));
    }
    let alpha: Vec<u8> = src_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3])
        .collect();
    let buffer = image::GrayImage::from_raw(src_width, src_height, alpha).ok_or_else(|| {
        ProcError::Failed("el alfa de origen no coincide con sus dimensiones".into())
    })?;
    let scaled = image::imageops::resize(
        &buffer,
        out_width,
        out_height,
        image::imageops::FilterType::Triangle,
    );
    for (pixel, &alpha) in output_rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(scaled.as_raw().iter())
    {
        pixel[3] = alpha;
    }
    Ok(())
}

/// Runs the bundled Real-ESRGAN binary over one texture.
///
/// Returns the enhanced pixels at the exact requested dimensions (the CLI
/// runs at native ×2, so standard next-tier requests match directly and
/// are returned without resampling).
///
/// # Errors
/// `Failed` carries a user-facing message (missing runtime, CLI exit code
/// + stderr, timeout); `Cancelled` when the caller flag is raised.
pub fn upscale_rgba(
    src: &[u8],
    params: &UpscaleParams,
    on_progress: &dyn Fn(u32),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, u32, u32), ProcError> {
    validate_request(src.len(), params)
        .map_err(|why| ProcError::Failed(format!("invalid upscale request: {why}")))?;
    if is_cancelled() {
        return Err(ProcError::Cancelled);
    }
    let bundle = resolve_bundle().map_err(ProcError::Failed)?;
    let model = choose_model(&bundle.models_dir).map_err(ProcError::Failed)?;
    let scale = MODEL_NATIVE_SCALE;

    let counter = WORK_COUNTER.fetch_add(1, Ordering::Relaxed);
    let work_dir = std::env::temp_dir().join(format!(
        "rai-engine-texture-upscale-{}-{counter}",
        std::process::id()
    ));
    std::fs::create_dir_all(&work_dir)
        .map_err(|error| ProcError::Failed(format!("no se pudo crear el temporal: {error}")))?;
    let input = work_dir.join("input.png");
    let output = work_dir.join("output.png");
    let result = run_cli(
        &bundle,
        &model,
        scale,
        params,
        src,
        &input,
        &output,
        on_progress,
        is_cancelled,
    );
    let _ = std::fs::remove_dir_all(&work_dir);
    let (pixels, width, height) = result?;
    on_progress(100);
    Ok((pixels, width, height))
}

/// Windows `CREATE_NO_WINDOW` flag value (0 on other platforms).
fn no_window_creation_flags() -> u32 {
    if cfg!(windows) { 0x0800_0000 } else { 0 }
}

/// Suppresses console allocation for the bundled CLI child on Windows.
///
/// The CLI is a console-subsystem executable. When the plugin runs inside
/// the release editor/launcher (GUI subsystem, no console of their own),
/// Windows allocates a new console window for such a child unless this
/// flag is set; piped stdio is unaffected (output capture still works).
/// No-op on non-Windows platforms.
fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(no_window_creation_flags());
    }
    #[cfg(not(windows))]
    let _ = (cmd, no_window_creation_flags());
}

#[allow(clippy::too_many_arguments)]
fn run_cli(
    bundle: &Bundle,
    model: &str,
    scale: u32,
    params: &UpscaleParams,
    src: &[u8],
    input: &Path,
    output: &Path,
    on_progress: &dyn Fn(u32),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, u32, u32), ProcError> {
    std::fs::write(input, encode_png(src, params.src_width, params.src_height)?)
        .map_err(|error| ProcError::Failed(format!("no se pudo escribir la entrada: {error}")))?;
    on_progress(10); // Phase: input prepared.

    // ncnn-Vulkan can exit 0 with an all-zero image when a Vulkan
    // allocation fails inside the CLI (observed with a full 1024x1024
    // tile; see `effective_tile_size`). Retry those zero outputs with
    // smaller tiles before failing; cancellation, timeout, spawn and
    // non-zero exits are not retried.
    let tiles = retry_tile_sequence(effective_tile_size(
        params.tile_side,
        params.src_width,
        params.src_height,
    ));
    let source_pixels = src.as_chunks::<4>().0;
    let source_has_rgb = source_pixels
        .iter()
        .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0);
    let source_has_alpha = source_pixels.iter().any(|pixel| pixel[3] != 0);
    let mut zero_output: Option<(u32, u32)> = None;
    for tile in &tiles {
        let _ = std::fs::remove_file(output);
        let args = build_args(input, output, scale, *tile, &bundle.models_dir, model);
        let mut command = Command::new(&bundle.exe);
        command
            .args(&args)
            .current_dir(input.parent().unwrap_or_else(|| Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_no_window(&mut command);
        let mut child = command.spawn().map_err(|error| {
            ProcError::Failed(format!(
                "no se pudo ejecutar {}: {error}",
                bundle.exe.display()
            ))
        })?;
        // Same phase value on retries: progress never moves backwards.
        on_progress(50); // Phase: neural inference on the GPU (duration unknown).

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if is_cancelled() {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(ProcError::Cancelled);
                    }
                    if started.elapsed() > INFERENCE_TIMEOUT {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(ProcError::Failed(format!(
                            "Real-ESRGAN superó el tiempo límite de {} minutos",
                            INFERENCE_TIMEOUT.as_secs() / 60
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(error) => {
                    return Err(ProcError::Failed(format!(
                        "error esperando a Real-ESRGAN: {error}"
                    )));
                }
            }
        };
        let output_read = child.wait_with_output().ok();
        if !status.success() {
            let stderr = output_read
                .as_ref()
                .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                .unwrap_or_default();
            let tail: String = stderr
                .chars()
                .rev()
                .take(500)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            return Err(ProcError::Failed(format!(
                "Real-ESRGAN terminó con código {:?}: {}",
                status.code(),
                if tail.is_empty() {
                    "sin salida de error".to_string()
                } else {
                    tail
                }
            )));
        }
        let bytes = std::fs::read(output).map_err(|error| {
            ProcError::Failed(format!("Real-ESRGAN no produjo salida: {error}"))
        })?;
        let (pixels, width, height, output_is_zero) = decode_png(&bytes)?;
        // A legitimately all-black opaque source stays valid; any zero
        // output for a non-black or fully transparent source is the ncnn
        // allocation failure shape and triggers the smaller-tile retry.
        if output_is_zero && (source_has_rgb || !source_has_alpha) {
            zero_output = Some((width, height));
            continue;
        }
        // Native ×2 output matches standard next-tier requests and passes
        // through byte-for-byte; fit_to_dst only handles non-standard sizes.
        let mut fitted = fit_to_dst(&pixels, width, height, params.dst_width, params.dst_height)?;
        restore_alpha(
            &mut fitted,
            params.dst_width,
            params.dst_height,
            src,
            params.src_width,
            params.src_height,
        )?;
        return Ok((fitted, params.dst_width, params.dst_height));
    }
    let (width, height) = zero_output.unwrap_or_default();
    Err(ProcError::Failed(format!(
        "Real-ESRGAN produjo una imagen transparente negra ({width}x{height}, todo 0,0,0,0): \
         el backend no generó contenido para esta textura \
         (tiles probados: {})",
        tiles
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

/// `true` si cada píxel es `(0,0,0,0)`. Una salida así (observada en destino
/// cuadrado 2048/4096) deja el modelo negro/invisible al embeberla, así que
/// se trata como fallo del backend, no como resultado válido.
#[must_use]
pub fn pixels_are_all_transparent_black(rgba: &[u8]) -> bool {
    rgba.iter().all(|&byte| byte == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_transparent_black_detection_matches_the_zero_output_shape() {
        assert!(pixels_are_all_transparent_black(&vec![0u8; 4096]));
        assert!(pixels_are_all_transparent_black(&[]));
        // Un píxel con contenido (incluido alfa opaco negro) no es salida cero.
        let mut one = vec![0u8; 16];
        one[3] = 255;
        assert!(!pixels_are_all_transparent_black(&one));
        let mut rgb = vec![0u8; 16];
        rgb[0] = 1;
        assert!(!pixels_are_all_transparent_black(&rgb));
    }

    #[test]
    fn retry_tiles_halve_down_to_the_256_floor() {
        assert_eq!(retry_tile_sequence(1024), vec![1024, 512, 256]);
        assert_eq!(retry_tile_sequence(512), vec![512, 256]);
        assert_eq!(retry_tile_sequence(256), vec![256]);
        assert_eq!(retry_tile_sequence(128), vec![128]);
    }

    #[test]
    fn effective_tile_caps_only_full_square_large_tiles() {
        // Observed failures: tile 1024 over square sources >= 1024x1024.
        assert_eq!(effective_tile_size(1024, 1024, 1024), 512);
        assert_eq!(effective_tile_size(1024, 2048, 2048), 512);
        assert_eq!(effective_tile_size(2048, 4096, 4096), 512);
        // Observed successes at tile 1024: non-square sources.
        assert_eq!(effective_tile_size(1024, 1024, 512), 1024);
        assert_eq!(effective_tile_size(1024, 2048, 512), 1024);
        assert_eq!(effective_tile_size(1024, 512, 1024), 1024);
        // Smaller requested tiles pass through untouched.
        assert_eq!(effective_tile_size(512, 2048, 2048), 512);
        assert_eq!(effective_tile_size(256, 2048, 2048), 256);
    }

    #[test]
    fn cli_runs_at_native_model_scale() {
        // The bundled x2 model writes the next ×2 tier directly; the
        // processor no longer generates a ×4 image and downsamples it.
        assert_eq!(MODEL_NATIVE_SCALE, 2);
    }

    #[test]
    fn choose_model_requires_the_x2_model_file() {
        let base = std::env::temp_dir().join(format!("rai_tu_choose_{}", std::process::id()));
        let models = base.join("models");
        std::fs::create_dir_all(&models).expect("models");
        std::fs::write(models.join(format!("{MODEL_X2}.param")), b"fake").expect("param");
        let missing = choose_model(&models).expect_err("base-only model must be rejected");
        assert!(
            missing.contains(&format!("{MODEL_X2}-x2.param")),
            "{missing}"
        );
        std::fs::write(models.join(format!("{MODEL_X2}-x2.param")), b"fake").expect("x2 param");
        assert_eq!(choose_model(&models).expect("x2 model"), MODEL_X2);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn encode_decode_round_trip_preserves_non_square_pixels() {
        // 3x2 (w != h): a width/height swap in encode or decode would
        // scramble the distinct per-pixel values asserted here. The CLI
        // input is RGB (alpha 255), so the decoded RGBA matches this source.
        let mut src = Vec::with_capacity(3 * 2 * 4);
        for r in 0u8..6 {
            src.extend_from_slice(&[r.wrapping_mul(7), r.wrapping_mul(13), 200, 255]);
        }
        let png = encode_png(&src, 3, 2).expect("encode");
        assert_eq!(png[25], 2, "CLI input must be RGB (color type 2), not RGBA");
        let (pixels, w, h, all_zero) = decode_png(&png).expect("decode");
        assert_eq!((w, h), (3, 2));
        assert!(!all_zero);
        assert_eq!(pixels, src);
    }

    #[test]
    fn restore_alpha_scales_source_alpha_to_output() {
        // 2x2 source alpha quadrants; output is scaled to 4x4 with opaque
        // placeholder alpha replaced by the resized source alpha.
        let src = [
            [10u8, 20, 30, 0],
            [10, 20, 30, 255],
            [10, 20, 30, 128],
            [10, 20, 30, 255],
        ]
        .concat();
        let mut out = [1u8, 2, 3, 255].repeat(16);
        restore_alpha(&mut out, 4, 4, &src, 2, 2).expect("restore alpha");
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == [1, 2, 3])
        );
        assert!(
            out[3] < 64,
            "top-left keeps mostly transparent alpha: {:?}",
            out[3]
        );
        assert!(out[15] > 192, "bottom-right stays opaque: {:?}", out[15]);

        // Exact dimensions copy the alpha per pixel.
        let mut exact = [1u8, 2, 3, 255].repeat(4);
        restore_alpha(&mut exact, 2, 2, &src, 2, 2).expect("exact alpha");
        let alphas: Vec<u8> = exact.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        assert_eq!(alphas, vec![0, 255, 128, 255]);
    }

    #[test]
    fn fit_to_dst_preserves_quadrant_corners() {
        // 4x4 source, one solid color per 2x2 quadrant, fitted to 2x2:
        // every output pixel must keep its quadrant color (no transpose,
        // flip or bleed across the quadrant seams).
        let quadrants: [[u8; 4]; 4] = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let mut src = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4u32 {
            for x in 0..4u32 {
                let q = usize::try_from((y >= 2) as u32 * 2 + (x >= 2) as u32).expect("q");
                src.extend_from_slice(&quadrants[q]);
            }
        }
        let fitted = fit_to_dst(&src, 4, 4, 2, 2).expect("fit");
        assert_eq!(fitted.len(), 2 * 2 * 4);
        // Triangle resampling bleeds a little across the seams, so assert
        // each output pixel's dominant channel pattern instead of exact
        // bytes (order: TL red, TR green, BL blue, BR yellow).
        let px = |i: usize| &fitted[i * 4..i * 4 + 4];
        assert!(
            px(0)[0] > 150 && px(0)[0] > px(0)[1] && px(0)[0] > px(0)[2],
            "{:?}",
            px(0)
        );
        assert!(
            px(1)[1] > 150 && px(1)[1] > px(1)[0] && px(1)[1] > px(1)[2],
            "{:?}",
            px(1)
        );
        assert!(
            px(2)[2] > 150 && px(2)[2] > px(2)[0] && px(2)[2] > px(2)[1],
            "{:?}",
            px(2)
        );
        assert!(
            px(3)[0] > 150 && px(3)[1] > 150 && px(3)[2] < 80,
            "{:?}",
            px(3)
        );
    }

    #[test]
    fn fit_to_dst_keeps_wide_gradient_orientation() {
        // Wide 8x2 source (R increases with x, G with y) fitted to 4x1
        // (same 4:1 aspect): R must still increase with x and the single
        // row must average both source rows (G between the two row Gs),
        // never transpose into a tall gradient.
        let mut src = Vec::with_capacity(8 * 2 * 4);
        for y in 0..2u8 {
            for x in 0..8u8 {
                src.extend_from_slice(&[x * 36, y * 200, 128, 255]);
            }
        }
        let fitted = fit_to_dst(&src, 8, 2, 4, 1).expect("fit");
        assert_eq!(fitted.len(), 4 * 4);
        for x in 0..4usize {
            let px = &fitted[x * 4..x * 4 + 4];
            if x > 0 {
                assert!(
                    px[0] > fitted[(x - 1) * 4],
                    "R must increase with x at {x}: {fitted:?}"
                );
            }
            assert!((40..=220).contains(&px[1]), "G is a row average: {px:?}");
        }
        // Exact-size passthrough is a byte-exact copy.
        assert_eq!(fit_to_dst(&src, 8, 2, 8, 2).expect("fit"), src);
    }

    #[test]
    fn no_window_creation_flags_match_the_platform() {
        // CREATE_NO_WINDOW on Windows; no equivalent flag elsewhere.
        let expected = if cfg!(windows) { 0x0800_0000 } else { 0 };
        assert_eq!(no_window_creation_flags(), expected);
        // Applying must be safe without spawning anything.
        let mut cmd = Command::new("rai-no-such-exe");
        apply_no_window(&mut cmd);
    }

    #[test]
    fn args_carry_scale_tile_models_and_png_format_without_gpu_pin() {
        let args = build_args(
            Path::new("in.png"),
            Path::new("out.png"),
            MODEL_NATIVE_SCALE,
            256,
            Path::new("models"),
            MODEL_X2,
        );
        let joined = args.join(" ");
        assert!(joined.contains("-s 2"), "{joined}");
        assert!(joined.contains("-t 256"), "{joined}");
        assert!(joined.contains(&format!("-n {MODEL_X2}")), "{joined}");
        assert!(joined.contains("-f png"), "{joined}");
        assert!(
            !args.iter().any(|a| a == "-g"),
            "GPU selection stays automatic"
        );
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn module_dir_resolves_the_current_binary_directory() {
        // Regression: on Windows the module handle must come from
        // GetModuleHandleExW(FROM_ADDRESS), never from casting a function
        // address to HMODULE; on Linux dladdr already did this correctly.
        assert!(
            module_dir().is_some(),
            "the plugin must self-derive the directory containing its library"
        );
    }

    #[test]
    fn bundle_resolution_lists_the_searched_module_dir_when_missing() {
        let base = std::env::temp_dir().join(format!("rai_tu_search_{}", std::process::id()));
        let plugin_dir = base.join("plugin");
        std::fs::create_dir_all(&plugin_dir).expect("dir");

        // No override: candidates under the module dir must be listed.
        let error = resolve_bundle_with(None, Some(&plugin_dir)).expect_err("must fail");
        assert!(error.contains("falta el runtime Real-ESRGAN"), "{error}");
        assert!(
            error.contains(&plugin_dir.join("real-esrgan").display().to_string()),
            "{error}"
        );
        assert!(error.contains(&plugin_dir.display().to_string()), "{error}");
        assert!(!error.contains("(buscado en: )"), "{error}");

        // Blank overrides are ignored, never listed as an empty dir.
        for blank in [Path::new(""), Path::new("   ")] {
            let error = resolve_bundle_with(Some(blank), Some(&plugin_dir)).expect_err("must fail");
            assert!(!error.contains("(buscado en: )"), "{error}");
            assert!(error.contains(&plugin_dir.display().to_string()), "{error}");
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn bundle_resolution_finds_override_and_module_layouts() {
        let base = std::env::temp_dir().join(format!("rai_tu_layout_{}", std::process::id()));

        // Override dir wrapping the runtime: `<override>/real-esrgan/<exe>`.
        let override_dir = base.join("override");
        let override_runtime = override_dir.join("real-esrgan");
        std::fs::create_dir_all(override_runtime.join("models")).expect("models");
        std::fs::write(override_runtime.join(exe_file_name()), b"").expect("exe");
        let bundle =
            resolve_bundle_with(Some(&override_dir), None).expect("override layout resolves");
        assert_eq!(bundle.exe, override_runtime.join(exe_file_name()));
        assert_eq!(bundle.models_dir, override_runtime.join("models"));

        // Module dir layout: `<plugin>/real-esrgan/<exe>` (installed/dev seed).
        let plugin_dir = base.join("plugin");
        let module_runtime = plugin_dir.join("real-esrgan");
        std::fs::create_dir_all(module_runtime.join("models")).expect("models");
        std::fs::write(module_runtime.join(exe_file_name()), b"").expect("exe");
        let bundle = resolve_bundle_with(None, Some(&plugin_dir)).expect("module layout resolves");
        assert_eq!(bundle.exe, module_runtime.join(exe_file_name()));
        assert_eq!(bundle.models_dir, module_runtime.join("models"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_runtime_fails_clearly_and_fake_bundle_round_trips() {
        // One sequential test owns the process-wide env override.
        let base = std::env::temp_dir().join(format!("rai_tu_bundle_{}", std::process::id()));
        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).expect("dir");
        // SAFETY of the test itself: single test mutates this var and the
        // other tests in this module never resolve the bundle.
        unsafe { std::env::set_var("RAI_REAL_ESRGAN_DIR", &empty) };
        let src = [200u8, 40, 90, 255].repeat(16);
        let params = UpscaleParams::new(4, 4, 8, 8);
        let missing = upscale_rgba(&src, &params, &|_| {}, &|| false);
        assert!(
            matches!(&missing, Err(ProcError::Failed(msg)) if msg.contains("falta el runtime Real-ESRGAN")),
            "unexpected: {missing:?}"
        );

        #[cfg(unix)]
        {
            let bundle_dir = base.join("bundle");
            let models = bundle_dir.join("models");
            std::fs::create_dir_all(&models).expect("models");
            std::fs::write(
                models.join(format!("{MODEL_X2}-x{MODEL_NATIVE_SCALE}.param")),
                b"fake",
            )
            .expect("param");
            let exe = bundle_dir.join("realesrgan-ncnn-vulkan");
            std::fs::write(
                &exe,
                "#!/bin/sh\nin=\"\"; out=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    -i) in=\"$2\"; shift 2;;\n    -o) out=\"$2\"; shift 2;;\n    *) shift;;\n  esac\ndone\ncp \"$in\" \"$out\"\n",
            )
            .expect("fake exe");
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("chmod");
            unsafe { std::env::set_var("RAI_REAL_ESRGAN_DIR", &bundle_dir) };
            let (pixels, w, h) =
                upscale_rgba(&src, &params, &|_| {}, &|| false).expect("fake upscale");
            // The fake CLI echoes the 4x4 input, so the processor fits it
            // to the requested 8x8; the uniform color survives unchanged.
            assert_eq!((w, h), (8, 8));
            assert_eq!(pixels, [200u8, 40, 90, 255].repeat(64));
        }
        unsafe { std::env::remove_var("RAI_REAL_ESRGAN_DIR") };
        let _ = std::fs::remove_dir_all(&base);
    }
}
