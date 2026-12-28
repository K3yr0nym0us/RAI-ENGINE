//! Textures the user loaded into a category of the texture library. The list is
//! saved with the project (`textures` in the manifest) and saving copies the
//! files into it, like the sounds.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetKind;
use crate::editor::project_state::ProjectState;

/// Categories of the engine manifest, shared by the textures the user loads.
pub(crate) const CATEGORIES: [&str; 6] = ["wood", "stone", "masonry", "metal", "ground", "organic"];
/// Larger images do not fit the 2D atlas, so 2D projects keep a smaller copy.
const MAX_SIDE_2D: u32 = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserTexture {
    pub name: String,
    pub path: String,
    pub category: String,
}

pub(crate) fn list(state: &ProjectState) -> Vec<UserTexture> {
    state
        .textures
        .iter()
        .filter_map(|value| {
            let field = |key: &str| value.get(key)?.as_str().map(str::to_string);
            Some(UserTexture {
                name: field("name")?,
                path: field("path")?,
                category: field("category")?,
            })
        })
        .collect()
}

/// Loads an image file into a category; the same file is not listed twice.
pub(crate) fn add(app: &mut EditorApp, source: &Path, category: &str) -> Result<String, String> {
    if !CATEGORIES.contains(&category) {
        return Err(format!(
            "category must be one of: {}",
            CATEGORIES.join(", ")
        ));
    }
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !AssetKind::Background
        .extensions()
        .contains(&extension.as_str())
    {
        return Err(format!("not an image file: {}", source.display()));
    }
    let image = rai_engine_core::assets::image_decode::decode_image_file(source)
        .ok_or_else(|| format!("invalid image or out of limits: {}", source.display()))?;
    let name = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("texture")
        .to_string();
    let mut file = source.to_path_buf();
    if !app.cli.context.is_3d() && image.width().max(image.height()) > MAX_SIDE_2D {
        let project = app
            .extract_dir
            .as_ref()
            .ok_or_else(|| "no project folder".to_string())?;
        file = free_path(&project.join("textures").join("user"), &name);
        image
            .thumbnail(MAX_SIDE_2D, MAX_SIDE_2D)
            .save(&file)
            .map_err(|error| error.to_string())?;
    }
    let path = file.to_string_lossy().into_owned();
    if !list(&app.project_state)
        .iter()
        .any(|texture| texture.path == path)
    {
        app.project_state
            .textures
            .push(json!({ "name": name, "path": path, "category": category }));
    }
    Ok(path)
}

/// A PNG path in `folder` that no file uses yet.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    if let Err(error) = std::fs::create_dir_all(folder) {
        log::warn!("[textures] {}: {error}", folder.display());
    }
    let mut path = folder.join(format!("{name}.png"));
    let mut counter = 1u32;
    while path.exists() {
        path = folder.join(format!("{name}_{counter}.png"));
        counter += 1;
    }
    path
}

/// Takes a texture off the library; its file is left where it is.
pub(crate) fn remove(app: &mut EditorApp, path: &str) {
    app.project_state
        .textures
        .retain(|value| value.get("path").and_then(Value::as_str) != Some(path));
    if app.left_sidebar.box_shape_tool.texture_path == path {
        app.left_sidebar.box_shape_tool.texture_path.clear();
    }
}

/// `(name, category)` of what draws with this texture: figures and blueprints,
/// and scenes that use it as background.
pub(crate) fn usage(app: &EditorApp, path: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for scene in &app.project_state.scenes {
        let scene_name = scene
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        collect(scene, scene_name, path, &mut found);
    }
    for blueprint in &app.project_state.blueprints {
        collect(blueprint, "", path, &mut found);
    }
    let selected = app
        .selected_entity
        .as_ref()
        .and_then(|entity| Some((entity, entity.box_shape.as_ref()?)));
    if let Some((entity, shape)) = selected
        && shape
            .get("texture_path")
            .and_then(Value::as_str)
            .is_some_and(|reference| refers_to(reference, path))
    {
        found.push((entity.name.clone(), "object".to_string()));
    }
    found.sort();
    found.dedup();
    found
}

/// Records the closest named object around every reference to `path`.
fn collect(value: &Value, owner: &str, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            let owner = map.get("name").and_then(Value::as_str).unwrap_or(owner);
            for child in map.values() {
                collect(child, owner, path, found);
            }
        }
        Value::Array(list) => {
            for child in list {
                collect(child, owner, path, found);
            }
        }
        Value::String(text) if refers_to(text, path) => {
            found.push((owner.to_string(), "object".to_string()));
        }
        _ => {}
    }
}

/// A reference is the file itself, the copy saving packs under another folder,
/// or the image a figure imported (`textures/shapes/<stem>.raiasset`).
fn refers_to(reference: &str, texture: &str) -> bool {
    let file = |value: &str| {
        value
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(value)
            .to_string()
    };
    let (reference_file, texture_file) = (file(reference), file(texture));
    if reference_file == texture_file {
        return true;
    }
    if !reference.replace('\\', "/").contains("textures/shapes/") {
        return false;
    }
    let stem: String = texture_file
        .rsplit_once('.')
        .map_or(texture_file.as_str(), |(stem, _)| stem)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    reference_file == format!("{stem}.raiasset")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_copy_still_counts_as_using_the_texture() {
        let texture = "C:/art/old wall.png";
        assert!(refers_to("C:/art/old wall.png", texture));
        assert!(refers_to("hud-images/old wall.png", texture));
        assert!(refers_to("textures/shapes/old_wall.raiasset", texture));
        assert!(!refers_to("textures/shapes/wall.raiasset", texture));
        assert!(!refers_to("models/old_wall.raiasset", texture));
    }
}
