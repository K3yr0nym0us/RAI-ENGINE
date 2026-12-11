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
//! Scale mapping: editor tiers grow ×2 per level while `realesrgan-x4plus`
//! is natively ×4. The CLI `-s` accepts 2/3/4, so for a requested ×2 tier
//! `-s 2` is passed (the model still runs its ×4 network and the CLI crops
//! the output to the requested scale). The returned image may therefore be
//! larger than the requested tier size when the ratio is not integral; the
//! editor fits it to the exact tier afterwards (documented there).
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

/// Preferred model (photo/general textures).
const MODEL_PHOTO: &str = "realesrgan-x4plus";
/// Anime-tuned alternative shipped in the bundle.
const MODEL_ANIME: &str = "realesrgan-x4plus-anime";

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

/// CLI scale (2/3/4, or 1 = passthrough) closest to the requested ratio.
#[must_use]
pub fn choose_scale(src_width: u32, src_height: u32, dst_width: u32, dst_height: u32) -> u32 {
    let ratio_x = dst_width as f32 / src_width.max(1) as f32;
    let ratio_y = dst_height as f32 / src_height.max(1) as f32;
    let ratio = ratio_x.max(ratio_y);
    let rounded = ratio.round() as i64;
    rounded.clamp(1, 4) as u32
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
            fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
        }
        // Any address inside this module identifies it.
        let module = upscale_rgba as *const () as *mut c_void;
        let mut buffer = vec![0u16; 1024];
        // # Safety: `buffer` is writable; the module handle comes from our
        // own function address inside the loaded plugin library.
        let written =
            unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) }
                as usize;
        if written == 0 || written >= buffer.len() {
            return None;
        }
        buffer.truncate(written);
        let path = PathBuf::from(String::from_utf16_lossy(&buffer));
        path.parent().map(Path::to_path_buf)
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
    let mut searched = Vec::new();
    if let Ok(override_dir) = std::env::var("RAI_REAL_ESRGAN_DIR") {
        let dir = PathBuf::from(&override_dir);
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
    if let Some(dir) = module_dir() {
        searched.push(dir.join("real-esrgan"));
        if let Some(bundle) = bundle_from_dir(&dir.join("real-esrgan")) {
            return finish(bundle);
        }
        searched.push(dir.clone());
        if let Some(bundle) = bundle_from_dir(&dir) {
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

/// Picks the model name: env override first, then the photo model, then the
/// anime model. Errors when neither shipped model is present.
pub fn choose_model(models_dir: &Path) -> Result<String, String> {
    if let Ok(wanted) = std::env::var("RAI_REAL_ESRGAN_MODEL")
        && !wanted.trim().is_empty()
    {
        let wanted = wanted.trim().to_string();
        if models_dir.join(format!("{wanted}.param")).is_file() {
            return Ok(wanted);
        }
        return Err(format!(
            "el modelo Real-ESRGAN «{wanted}» no está en {}",
            models_dir.display()
        ));
    }
    for candidate in [MODEL_PHOTO, MODEL_ANIME] {
        if models_dir.join(format!("{candidate}.param")).is_file() {
            return Ok(candidate.to_string());
        }
    }
    Err(format!(
        "no hay modelos Real-ESRGAN en {} (se esperaba {MODEL_PHOTO}.param)",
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

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, ProcError> {
    let buffer = image::ImageBuffer::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| ProcError::Failed("los píxeles no coinciden con las dimensiones".into()))?;
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|error| {
            ProcError::Failed(format!("no se pudo codificar la entrada PNG: {error}"))
        })?;
    Ok(out)
}

fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), ProcError> {
    let image = image::load_from_memory(bytes).map_err(|error| {
        ProcError::Failed(format!("no se pudo leer la salida del modelo: {error}"))
    })?;
    let (w, h) = (image.width(), image.height());
    Ok((image.to_rgba8().into_raw(), w, h))
}

/// Runs the bundled Real-ESRGAN binary over one texture.
///
/// Returns the enhanced pixels with their **actual** dimensions (the CLI
/// scale may overshoot the requested tier; the editor fits it afterwards).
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
    let scale = choose_scale(
        params.src_width,
        params.src_height,
        params.dst_width,
        params.dst_height,
    );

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

    let args = build_args(
        input,
        output,
        scale,
        params.tile_side,
        &bundle.models_dir,
        model,
    );
    let mut child = Command::new(&bundle.exe)
        .args(&args)
        .current_dir(input.parent().unwrap_or_else(|| Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            ProcError::Failed(format!(
                "no se pudo ejecutar {}: {error}",
                bundle.exe.display()
            ))
        })?;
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
    let bytes = std::fs::read(output)
        .map_err(|error| ProcError::Failed(format!("Real-ESRGAN no produjo salida: {error}")))?;
    decode_png(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_mapping_matches_the_tier_ratios() {
        // 512 -> 1024 tier (x2), 512 -> 2048 (x4), non-integral ratios.
        assert_eq!(choose_scale(512, 512, 1024, 1024), 2);
        assert_eq!(choose_scale(512, 512, 4096, 4096), 4);
        assert_eq!(choose_scale(600, 300, 1024, 512), 2);
        assert_eq!(choose_scale(2000, 1000, 4096, 2048), 2);
        assert_eq!(choose_scale(100, 100, 409, 409), 4);
        assert_eq!(choose_scale(4096, 4096, 4096, 4096), 1);
        assert_eq!(choose_scale(1024, 512, 512, 256), 1);
    }

    #[test]
    fn args_carry_scale_tile_models_and_png_format_without_gpu_pin() {
        let args = build_args(
            Path::new("in.png"),
            Path::new("out.png"),
            2,
            256,
            Path::new("models"),
            MODEL_PHOTO,
        );
        let joined = args.join(" ");
        assert!(joined.contains("-s 2"), "{joined}");
        assert!(joined.contains("-t 256"), "{joined}");
        assert!(joined.contains(&format!("-n {MODEL_PHOTO}")), "{joined}");
        assert!(joined.contains("-f png"), "{joined}");
        assert!(
            !args.iter().any(|a| a == "-g"),
            "GPU selection stays automatic"
        );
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
            std::fs::write(models.join("realesrgan-x4plus.param"), b"fake").expect("param");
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
            assert_eq!((w, h), (4, 4));
            assert_eq!(pixels, src);
        }
        unsafe { std::env::remove_var("RAI_REAL_ESRGAN_DIR") };
        let _ = std::fs::remove_dir_all(&base);
    }
}
