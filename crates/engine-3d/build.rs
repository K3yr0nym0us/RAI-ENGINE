//! Compila los shaders GLSL 3D a SPIR-V con `glslc`.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const SHADERS: &[(&str, &str)] = &[
    ("shaders/rt/primary.rgen", "primary.rgen.spv"),
    ("shaders/rt/reflect.rgen", "reflect.rgen.spv"),
    ("shaders/rt/primary.rmiss", "primary.rmiss.spv"),
    ("shaders/rt/primary.rchit", "primary.rchit.spv"),
    ("shaders/bvh/trace.comp", "bvh.comp.spv"),
    ("shaders/raster/forward.vert", "forward.vert.spv"),
    ("shaders/raster/forward.frag", "forward.frag.spv"),
    ("shaders/raster/shadow.vert", "shadow.vert.spv"),
    ("shaders/raster/gizmo.vert", "gizmo.vert.spv"),
    ("shaders/raster/gizmo.frag", "gizmo.frag.spv"),
    ("shaders/raster/hud.vert", "hud.vert.spv"),
    ("shaders/raster/hud.frag", "hud.frag.spv"),
    ("shaders/raster/fullscreen.vert", "fullscreen.vert.spv"),
    ("shaders/raster/taa.frag", "taa.frag.spv"),
    ("shaders/raster/ssr.frag", "ssr.frag.spv"),
    ("shaders/raster/temporal.frag", "temporal.frag.spv"),
    ("shaders/raster/denoise.frag", "denoise.frag.spv"),
    ("shaders/raster/composite.frag", "composite.frag.spv"),
    ("shaders/raster/skinned.vert", "skinned.vert.spv"),
    (
        "shaders/raster/shadow_skinned.vert",
        "shadow_skinned.vert.spv",
    ),
    ("shaders/raster/hud_inst.vert", "hud_inst.vert.spv"),
    ("shaders/raster/hud_inst.frag", "hud_inst.frag.spv"),
    ("shaders/raster/present.frag", "present.frag.spv"),
    ("shaders/raster/depth_only.frag", "depth_only.frag.spv"),
    ("shaders/raster/sky.frag", "sky.frag.spv"),
    ("shaders/raster/sky_bg.frag", "sky_bg.frag.spv"),
    ("shaders/particles/spawn_sim.comp", "spawn_sim.comp.spv"),
    (
        "shaders/particles/build_indirect.comp",
        "build_indirect.comp.spv",
    ),
    ("shaders/particles/render.vert", "particle_render.vert.spv"),
    ("shaders/particles/render.frag", "particle_render.frag.spv"),
    ("shaders/particles/wboit.frag", "particle_wboit.frag.spv"),
    (
        "shaders/particles/wboit_resolve.frag",
        "particle_wboit_resolve.frag.spv",
    ),
    (
        "shaders/particles/volume_splat.comp",
        "volume_splat.comp.spv",
    ),
    (
        "shaders/particles/volume_density.comp",
        "volume_density.comp.spv",
    ),
    (
        "shaders/particles/volume_light.comp",
        "volume_light.comp.spv",
    ),
];

fn main() {
    // intel_tex_2 0.5.0 links a prebuilt C++ static archive (ispc_texcomp_astc)
    // but does not link libstdc++ on Linux, causing undefined __gxx_personality_v0.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
    compile_shaders(SHADERS);
}

fn compile_shaders(shaders: &[(&str, &str)]) {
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

    for (src, out_name) in shaders {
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
