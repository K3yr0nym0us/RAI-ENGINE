//! `library:<id>` in 2D: the engine's textures are 4K, larger than the sprite
//! atlas can take, so the project gets a small copy that is saved with it.

use std::path::Path;

use rai_engine_core::texture_library::{self, Material};

/// Side of the copy drawn by the 2D engine.
const SIDE: u32 = 1024;

/// Turns a library reference into the absolute path of its project copy. Any
/// other path, and a material that cannot be prepared, is returned as is.
pub(crate) fn resolve_library_path(path: String) -> String {
    let Some(material) = texture_library::material_for_reference(&path) else {
        return path;
    };
    let Some(project) = rai_engine_core::startup_config::extract_dir() else {
        log::warn!("[textures] sin carpeta de proyecto para {path}");
        return path;
    };
    match prepare(material, Path::new(&project)) {
        Ok(copy) => copy,
        Err(error) => {
            log::warn!("[textures] {}: {error}", material.id);
            path
        }
    }
}

fn prepare(material: &Material, project: &Path) -> Result<String, String> {
    let target = project.join(material.image_path_2d());
    if !target.is_file() {
        let source = material
            .color_path()
            .ok_or_else(|| "library image is missing".to_string())?;
        let image = rai_engine_core::assets::image_decode::decode_image_file(&source)
            .ok_or_else(|| "library image cannot be decoded".to_string())?
            .thumbnail(SIDE, SIDE);
        let folder = target.parent().ok_or_else(|| "no folder".to_string())?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        // Renamed into place so a half written file is never picked up.
        let partial = target.with_extension("part");
        image
            .save_with_format(&partial, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        std::fs::rename(&partial, &target).map_err(|error| error.to_string())?;
    }
    Ok(target.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_texture_gets_a_copy_that_fits_the_atlas() {
        let project = std::env::temp_dir().join(format!("rai-lib2d-{}", std::process::id()));
        let material = texture_library::material_for_reference("library:brick").expect("brick");
        let copy = prepare(material, &project).expect("copy");
        let (width, height) = image::image_dimensions(&copy).expect("png");
        assert!(width.max(height) <= SIDE);
        assert!(width < crate::engine2d::texture::TextureAtlas::SIZE);
        assert_eq!(prepare(material, &project).expect("reused"), copy);
        let _ = std::fs::remove_dir_all(project);
    }

    #[test]
    fn other_paths_are_left_alone() {
        assert_eq!(resolve_library_path("a/b.png".to_string()), "a/b.png");
    }
}
