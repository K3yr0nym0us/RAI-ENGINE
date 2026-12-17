//! Loads the real AI Texture Upscale plugin through the generic entrypoint.
//!
//! The upscale round-trip runs only when the bundled Real-ESRGAN binary is
//! resolvable (next to the plugin DLL under `real-esrgan/`, or via
//! `RAI_REAL_ESRGAN_DIR`); CI without the bundle still validates loading,
//! the capability gate and the honest backend name.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use rai_plugin_api::TEXTURE_UPSCALE_ABI_VERSION;
use rai_plugin_host::{LoadedTextureUpscale, UpscaleRequest};

fn dll_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("RAI_TEXTURE_UPSCALE_DLL") {
        let path = PathBuf::from(path);
        return path.exists().then_some(path);
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library = if cfg!(windows) {
        "rai_ai_upscale.dll"
    } else {
        "librai_ai_upscale.so"
    };
    [
        workspace.join("target-ci/debug").join(library),
        workspace.join("target-debug/debug").join(library),
        workspace.join("target-release/release").join(library),
    ]
    .into_iter()
    .find(|path| path.exists())
}

fn bundle_exe(dll: &std::path::Path) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "realesrgan-ncnn-vulkan.exe"
    } else {
        "realesrgan-ncnn-vulkan"
    };
    if let Ok(dir) = std::env::var("RAI_REAL_ESRGAN_DIR") {
        let base = PathBuf::from(&dir);
        for candidate in [base.join(exe_name), base.join("real-esrgan").join(exe_name)] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let dir = dll.parent()?;
    [dir.join("real-esrgan").join(exe_name), dir.join(exe_name)]
        .into_iter()
        .find(|candidate| candidate.is_file())
}

#[test]
fn texture_upscale_plugin_loads_and_reports_the_real_backend() {
    let Some(path) = dll_path() else {
        eprintln!("ai-upscale cdylib not built; run `cargo build -p rai-ai-upscale` first");
        return;
    };
    let plugin = LoadedTextureUpscale::load(&path).expect("texture-upscale plugin must load");
    assert_eq!(plugin.api.abi_version, TEXTURE_UPSCALE_ABI_VERSION);
    assert_eq!(plugin.plugin_id, "texture-upscale");
    assert!(
        plugin.backend_name().contains("Real-ESRGAN"),
        "backend name must identify the neural runtime: {}",
        plugin.backend_name()
    );

    if bundle_exe(&path).is_none() {
        eprintln!("bundled Real-ESRGAN binary not present; skipping the upscale round-trip");
        return;
    }
    // 64x64 -> 128x128 next-tier request over the real bundled x2 binary.
    let mut src = Vec::new();
    for y in 0..64u32 {
        for x in 0..64u32 {
            src.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, 120, 128]);
        }
    }
    let cancel = AtomicBool::new(false);
    let out = plugin
        .upscale(
            &UpscaleRequest {
                rgba: &src,
                src_width: 64,
                src_height: 64,
                dst_width: 128,
                dst_height: 128,
                tile_side: 256,
                sharpen_x100: 0,
            },
            &cancel,
            &|_| {},
        )
        .expect("upscale over the bundled binary must succeed");
    assert_eq!((out.width, out.height), (128, 128));
    assert_eq!(out.pixels.len(), (out.width * out.height * 4) as usize);
    assert!(
        out.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 128),
        "source alpha must be scaled and restored onto the RGB model output"
    );
    assert!(
        !out.pixels.iter().all(|b| *b == out.pixels[0]),
        "output must not be blank"
    );

    // Pack simulation: a second texture (48x32 -> x2 tier 96x64) processed
    // right after the first, like sequential pack sub-jobs in the editor.
    let mut src2 = Vec::new();
    for y in 0..32u32 {
        for x in 0..48u32 {
            src2.extend_from_slice(&[90, (x * 5) as u8, (y * 8) as u8, 255]);
        }
    }
    let out2 = plugin
        .upscale(
            &UpscaleRequest {
                rgba: &src2,
                src_width: 48,
                src_height: 32,
                dst_width: 96,
                dst_height: 64,
                tile_side: 256,
                sharpen_x100: 0,
            },
            &cancel,
            &|_| {},
        )
        .expect("second pack texture must succeed");
    assert_eq!((out2.width, out2.height), (96, 64));
    assert_eq!(out2.pixels.len(), (96 * 64 * 4) as usize);
    assert!(
        !out2.pixels.iter().all(|b| *b == out2.pixels[0]),
        "output must not be blank"
    );
}
