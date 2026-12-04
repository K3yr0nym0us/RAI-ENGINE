//! Compila los shaders GLSL 2D a SPIR-V con `glslc`.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const SHADERS: &[(&str, &str)] = &[
    ("shaders/2d/shader.vert", "2d_shader.vert.spv"),
    ("shaders/2d/shader.frag", "2d_shader.frag.spv"),
    (
        "shaders/2d/shader_screen_hud.vert",
        "2d_shader_screen_hud.vert.spv",
    ),
    (
        "shaders/2d/shader_screen_hud.frag",
        "2d_shader_screen_hud.frag.spv",
    ),
    ("shaders/2d/gizmo.vert", "2d_gizmo.vert.spv"),
    ("shaders/2d/gizmo.frag", "2d_gizmo.frag.spv"),
    ("shaders/2d/scene_blit.vert", "2d_scene_blit.vert.spv"),
    ("shaders/2d/scene_blit.frag", "2d_scene_blit.frag.spv"),
];

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let shader_root = manifest_dir.join("../..");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let glslc = find_glslc().unwrap_or_else(|| {
        panic!(
            "No se encontró glslc.\n\
             Instala el Vulkan SDK (https://vulkan.lunarg.com/) y abre una terminal nueva,\n\
             o define la variable VULKAN_SDK apuntando a la raíz del SDK\n\
             (Windows: %VULKAN_SDK%\\Bin\\glslc.exe; Linux: $VULKAN_SDK/bin/glslc)."
        );
    });

    for (src, out_name) in SHADERS {
        let source = native_path(shader_root.join(src));
        let output = native_path(out_dir.join(out_name));
        println!("cargo:rerun-if-changed={}", source.display());
        let status = Command::new(&glslc)
            .arg("--target-env=vulkan1.3")
            .arg(source.as_os_str())
            .arg("-o")
            .arg(output.as_os_str())
            .status()
            .unwrap_or_else(|error| {
                panic!("No se pudo ejecutar glslc para {src}: {error}");
            });
        if !status.success() {
            panic!("glslc falló al compilar {src}");
        }
    }
}

/// Converts MSYS/WSL paths (`/mnt/c/...`) to Windows paths before invoking glslc.
fn native_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix("/mnt/") {
        let mut chars = rest.chars();
        if let (Some(drive), Some('/')) = (chars.next(), chars.next()) {
            return PathBuf::from(format!(
                "{}:/{}",
                drive.to_ascii_uppercase(),
                chars.as_str()
            ));
        }
    }
    path
}

fn find_glslc() -> Option<PathBuf> {
    if let Some(path) = which_in_path("glslc.exe").or_else(|| which_in_path("glslc")) {
        return Some(path);
    }
    if let Ok(sdk) = env::var("VULKAN_SDK") {
        let candidate = Path::new(&sdk).join("Bin").join("glslc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
        let candidate = Path::new(&sdk).join("bin").join("glslc");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let root = Path::new(r"C:\VulkanSDK");
    let entries = std::fs::read_dir(root).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("Bin").join("glslc.exe"))
        .filter(|path| path.is_file())
        .collect();
    versions.sort();
    versions.pop()
}

fn which_in_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}
