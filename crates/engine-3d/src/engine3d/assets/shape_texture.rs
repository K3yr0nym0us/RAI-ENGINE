use std::path::{Path, PathBuf};

use rai_engine_core::assets::{BakeInput, SourceExt, TextureCompressionProfile};

/// Result of importing an external shape texture into a project.
#[derive(Debug, Clone)]
pub struct ImportedShapeTexture {
    /// Project-relative path to the base .raiasset (or the file name under textures/shapes).
    pub relative_path: String,
    /// Absolute path to the base .raiasset written on disk.
    pub base_path: PathBuf,
}

/// Imports an external image as a shape texture asset:
/// copies source into project by baking RGBA tiers (512/1024/2048/4096) as .raiasset files.
/// The base file is the 4096 tier (also written as `<name>.raiasset`).
pub fn import_shape_texture_raiasset(
    source: &Path,
    project_extract_dir: &Path,
) -> Result<ImportedShapeTexture, String> {
    let base_name = sanitize_stem(
        source
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("shape_texture"),
    );
    import_as(source, project_extract_dir, &base_name)
}

/// Copies a library material into the project the first time it is used and
/// returns its project-relative path. Later uses, also on machines without the
/// library, reuse that copy.
pub fn import_library_texture(
    material: &rai_engine_core::texture_library::Material,
    project_extract_dir: &Path,
) -> Result<String, String> {
    let base_name = format!("lib_{}", material.id);
    let relative = format!("textures/shapes/{base_name}.raiasset");
    // The base file is written last, so its presence means the import finished.
    if project_extract_dir.join(&relative).is_file() {
        return Ok(relative);
    }
    let source = material
        .color_path()
        .ok_or_else(|| "library image not downloaded".to_string())?;
    import_as(&source, project_extract_dir, &base_name).map(|imported| imported.relative_path)
}

fn import_as(
    source: &Path,
    project_extract_dir: &Path,
    base_name: &str,
) -> Result<ImportedShapeTexture, String> {
    let img = rai_engine_core::assets::image_decode::decode_image_file(source)
        .ok_or_else(|| "invalid image or out of limits".to_string())?
        .to_rgba8();
    let (width, height) = img.dimensions();
    let (source_size, source_mtime_secs) = std::fs::metadata(source)
        .map(|meta| {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (meta.len(), mtime)
        })
        .unwrap_or((0, 0));

    let dst_dir = project_extract_dir.join("textures").join("shapes");
    std::fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;

    let (file_name, dst) = unique_raiasset_name(&dst_dir, base_name);

    let tiers: [u16; 4] = [512, 1024, 2048, 4096];
    for tier in tiers {
        let (tw, th, pixels) =
            downscale_rgba_to_max_side(img.as_raw(), width, height, u32::from(tier));
        let texture = rai_engine_core::assets::compress_rtex_image(
            &pixels,
            tw,
            th,
            TextureCompressionProfile::Bc7Alpha,
        )?;
        let input = BakeInput {
            category: 0,
            source_ext: SourceExt::Unknown,
            source_size,
            source_mtime_secs,
            source_sha256: None,
            bake_tier: tier,
            textures: vec![texture],
            materials: Vec::new(),
            editor_parts: Vec::new(),
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        let tier_path = shape_texture_tier_path(&dst, u32::from(tier));
        rai_engine_core::assets::write_raiasset_atomic(&tier_path, &input)
            .map_err(|e| e.to_string())?;
        if tier == 4096 {
            rai_engine_core::assets::write_raiasset_atomic(&dst, &input)
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(ImportedShapeTexture {
        relative_path: format!("textures/shapes/{file_name}"),
        base_path: dst,
    })
}

fn sanitize_stem(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        out.push_str("shape_texture");
    }
    out
}

fn unique_raiasset_name(dir: &Path, base_name: &str) -> (String, PathBuf) {
    let mut file_name = format!("{base_name}.raiasset");
    let mut dst = dir.join(&file_name);
    let mut counter = 1u32;
    while dst.exists() {
        file_name = format!("{base_name}_{counter}.raiasset");
        dst = dir.join(&file_name);
        counter += 1;
    }
    (file_name, dst)
}

fn shape_texture_tier_path(base: &Path, side: u32) -> PathBuf {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("texture");
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}_t{side}.raiasset"))
}

fn downscale_rgba_to_max_side(
    rgba: &[u8],
    width: u32,
    height: u32,
    max_side: u32,
) -> (u32, u32, Vec<u8>) {
    let w = width.max(1);
    let h = height.max(1);
    let max_dim = w.max(h);
    if max_dim <= max_side {
        return (w, h, rgba.to_vec());
    }
    let scale = max_side as f32 / max_dim as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    // Averages the source pixels; nearest sampling aliases photographic detail.
    match image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, rgba) {
        Some(view) => (nw, nh, image::imageops::thumbnail(&view, nw, nh).into_raw()),
        None => (w, h, rgba.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_material_is_reused_once_it_is_in_the_project() {
        let dir = std::env::temp_dir().join(format!("rai-lib-texture-{}", std::process::id()));
        let shapes = dir.join("textures").join("shapes");
        std::fs::create_dir_all(&shapes).unwrap();
        std::fs::write(shapes.join("lib_brick.raiasset"), b"copy").unwrap();
        let brick = rai_engine_core::texture_library::material_for_reference("library:brick")
            .expect("brick material");

        // Works without the downloaded library, as on another machine.
        let path = import_library_texture(brick, &dir).unwrap();

        assert_eq!(path, "textures/shapes/lib_brick.raiasset");
        assert_eq!(std::fs::read_dir(&shapes).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
