//! Textures the user loaded into a category of the texture library. Each has an
//! id and owns `textures/user/<id>/` in the project: its image and everything
//! made from it live there, so deleting the texture is deleting that folder and
//! every path into it.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rai_engine_core::texture_refs::{self, USER_TEXTURES_DIR, refers_to};
use serde_json::{Value, json};

use crate::editor::app::EditorApp;
use crate::editor::assets::AssetKind;
use crate::editor::project_state::ProjectState;

/// Categories of the engine manifest, shared by the textures the user loads.
pub(crate) const CATEGORIES: [&str; 6] = ["wood", "stone", "masonry", "metal", "ground", "organic"];
/// Larger images do not fit the 2D atlas, so 2D projects keep a smaller copy.
const MAX_SIDE_2D: u32 = 2048;
const ID_PREFIX: &str = "tex_";

/// An id names a folder that gets deleted and the manifest is untrusted, so
/// only what `new_id` can produce is listed.
fn is_texture_id(id: &str) -> bool {
    id.strip_prefix(ID_PREFIX).is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserTexture {
    pub id: String,
    /// Display only.
    pub name: String,
    pub path: String,
    pub category: String,
}

impl UserTexture {
    pub fn folder(&self) -> String {
        format!("{USER_TEXTURES_DIR}/{}", self.id)
    }
}

pub(crate) fn list(state: &ProjectState) -> Vec<UserTexture> {
    state
        .textures
        .iter()
        .filter_map(|value| {
            let field = |key: &str| value.get(key)?.as_str().map(str::to_string);
            Some(UserTexture {
                id: field("id").filter(|id| is_texture_id(id))?,
                name: field("name")?,
                path: field("path")?,
                category: field("category")?,
            })
        })
        .collect()
}

pub(crate) fn find(state: &ProjectState, id: &str) -> Option<UserTexture> {
    list(state).into_iter().find(|texture| texture.id == id)
}

/// A folder name no texture of this session or project has used.
fn new_id(project: &Path) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis());
    let root = project.join(USER_TEXTURES_DIR);
    let mut counter = 0u32;
    loop {
        let id = format!("{ID_PREFIX}{millis:x}_{counter}");
        if !root.join(&id).exists() {
            return id;
        }
        counter += 1;
    }
}

/// Copies an image file into the project and lists it in a category.
pub(crate) fn add(
    app: &mut EditorApp,
    source: &Path,
    category: &str,
) -> Result<UserTexture, String> {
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
    let project = app
        .extract_dir
        .clone()
        .ok_or_else(|| "no project folder".to_string())?;
    let id = new_id(&project);
    let folder = project.join(USER_TEXTURES_DIR).join(&id);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let shrink = !app.cli.context.is_3d() && image.width().max(image.height()) > MAX_SIDE_2D;
    let extension = if shrink { "png" } else { extension.as_str() };
    let file = folder.join(format!("image.{extension}"));
    let written = if shrink {
        image
            .thumbnail(MAX_SIDE_2D, MAX_SIDE_2D)
            .save(&file)
            .map_err(|error| error.to_string())
    } else {
        std::fs::copy(source, &file)
            .map(drop)
            .map_err(|error| error.to_string())
    };
    if let Err(error) = written {
        discard_folder(&folder);
        return Err(error);
    }
    let texture = UserTexture {
        id,
        name,
        path: file.to_string_lossy().into_owned(),
        category: category.to_string(),
    };
    app.project_state.textures.push(json!({
        "id": texture.id,
        "name": texture.name,
        "path": texture.path,
        "category": texture.category,
    }));
    Ok(texture)
}

pub(crate) fn discard_folder(folder: &Path) {
    if folder.is_dir()
        && let Err(error) = std::fs::remove_dir_all(folder)
    {
        log::warn!("[textures] {}: {error}", folder.display());
    }
}

/// Names of what the editor knows that draws with this texture. The engine
/// reports the live scenes (`user_texture_users`).
pub(crate) fn users(app: &EditorApp, texture: &UserTexture) -> Vec<String> {
    let folder = texture.folder();
    let mut state = app.project_state.clone();
    state.textures.clear();
    let mut found: Vec<String> = state
        .documents_mut()
        .into_iter()
        .flat_map(|value| texture_refs::users(value, &folder))
        .collect();
    found.retain(|name| !name.is_empty());
    found.sort();
    found.dedup();
    found
}

/// Deletes a texture: every reference goes back to its default and its session
/// files are removed. The project folder loses them with the next save, so a
/// save that fails leaves it whole. The image it was loaded from is not the
/// project's to delete.
pub(crate) fn delete(app: &mut EditorApp, id: &str) -> Result<(), String> {
    if app.preview_playing {
        return Err("stop play before deleting a texture".into());
    }
    let texture = find(&app.project_state, id).ok_or_else(|| format!("unknown texture: {id}"))?;
    let folder = texture.folder();
    app.send_engine(json!({ "cmd": "purge_user_texture", "folder": folder, "apply": true }));

    app.project_state
        .textures
        .retain(|value| value.get("id").and_then(Value::as_str) != Some(id));
    forget_references(&mut app.project_state, &folder);
    for entry in &mut app.worldgen.panel.biome_texture_overrides {
        entry.take_if(|path| refers_to(path, &folder));
    }
    app.background_path.take_if(|path| refers_to(path, &folder));
    if refers_to(&app.left_sidebar.box_shape_tool.texture_path, &folder) {
        app.left_sidebar.box_shape_tool.texture_path.clear();
    }
    let resources: Vec<Value> = [
        ("remove_background_asset", &app.assets.backgrounds),
        ("remove_sprite", &app.assets.sprites),
        ("remove_hud_image", &app.assets.hud_images),
    ]
    .into_iter()
    .flat_map(|(command, entries)| {
        entries
            .iter()
            .filter(|entry| refers_to(&entry.path, &folder))
            .filter_map(move |entry| Some(json!({ "cmd": command, "id": entry.id.as_ref()? })))
    })
    .collect();
    for command in resources {
        app.send_engine(command);
    }
    if let Some(session) = app.extract_dir.clone() {
        app.discard_session_folder(session.join(&folder));
    }
    Ok(())
}

fn forget_references(state: &mut ProjectState, folder: &str) {
    for value in state.documents_mut() {
        texture_refs::scrub(value, folder);
    }
    for list in [&mut state.backgrounds, &mut state.hud_images] {
        list.retain(|asset| {
            !asset
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|path| refers_to(path, folder))
        });
    }
    for entry in &mut state.worldgen_biome_textures {
        entry.take_if(|path| refers_to(path, folder));
    }
    state
        .worldgen_mud_texture
        .take_if(|path| refers_to(path, folder));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::cli::Cli;

    #[test]
    fn textures_with_the_same_name_are_told_apart_and_deleted_by_id() {
        let root = std::env::temp_dir().join(format!("rai-textures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("art")).unwrap();
        let source = root.join("art").join("wall.png");
        image::RgbaImage::new(2, 2).save(&source).unwrap();
        let mut app = EditorApp::new(Cli::default());
        app.extract_dir = Some(root.join("project"));

        let first = add(&mut app, &source, "stone").unwrap();
        let second = add(&mut app, &source, "stone").unwrap();
        assert_eq!(first.name, second.name);
        assert_ne!(first.id, second.id);

        for texture in [&first, &second] {
            app.project_state.blueprints.push(json!({
                "name": "Box",
                "box_shape": { "texture_path": texture.path },
            }));
        }
        delete(&mut app, &first.id).unwrap();

        assert_eq!(list(&app.project_state), std::slice::from_ref(&second));
        assert!(!Path::new(&first.path).exists());
        assert!(Path::new(&second.path).is_file());
        assert!(source.is_file(), "the picked file is not the project's");
        assert!(users(&app, &first).is_empty());
        assert_eq!(users(&app, &second), ["Box"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ids_that_are_not_a_texture_folder_are_neither_listed_nor_deleted() {
        let root = std::env::temp_dir().join(format!("rai-texture-ids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let session = root.join("project");
        std::fs::create_dir_all(session.join(USER_TEXTURES_DIR).join("tex_1_0")).unwrap();
        let mut app = EditorApp::new(Cli::default());
        app.extract_dir = Some(session.clone());
        let unsafe_ids = [
            "",
            ".",
            "..",
            "../..",
            "tex_",
            "tex_1/..",
            "tex_1\\..\\..",
            "tex_..",
            "C:\\",
            "/",
            "wall_1",
        ];
        for id in unsafe_ids {
            app.project_state.textures =
                vec![json!({ "id": id, "name": "x", "path": "x.png", "category": "stone" })];
            assert!(list(&app.project_state).is_empty(), "{id:?}");
            assert!(delete(&mut app, id).is_err(), "{id:?}");
            assert!(session.join(USER_TEXTURES_DIR).join("tex_1_0").is_dir());
        }
        assert!(app.pending_engine.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_project_folder_loses_a_deleted_texture_only_by_saving() {
        let root = std::env::temp_dir().join(format!("rai-texture-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("wall.png");
        image::RgbaImage::new(2, 2).save(&source).unwrap();
        let session = root.join("session");
        let project = root.join("Game");
        let mut app = EditorApp::new(Cli::default());
        app.extract_dir = Some(session.clone());
        app.project_state.scenes = vec![json!({ "id": 1, "name": "Level", "entities": [] })];
        app.project_state.active_scene_id = Some(1);
        let texture = add(&mut app, &source, "stone").unwrap();
        let scene = json!({
            "world": { "world_width": 10.0, "world_height": 10.0, "world_depth": 10.0,
                       "world_radius": 5.0, "grid_visible": true, "grid_cell_size": 1.0,
                       "gravity": 9.81, "target_fps": 60 },
            "entities": [], "sprites": [], "models": [], "sounds": [], "backgrounds": []
        });
        let save = |app: &EditorApp| {
            crate::editor::save::write_save(
                &scene,
                &app.project_state,
                "2D",
                "top-down",
                crate::editor::save::SaveTarget::Project(&project),
                Some(&session),
            )
            .unwrap();
        };
        let saved = project.join(texture.folder()).join("image.png");
        save(&app);
        assert!(saved.is_file());

        delete(&mut app, &texture.id).unwrap();
        assert!(saved.is_file(), "not before the save");
        assert!(!session.join(texture.folder()).exists());

        save(&app);
        assert!(!saved.exists());
        assert!(!session.join(texture.folder()).exists(), "not resurrected");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_delete_during_a_save_waits_for_it_and_saves_again() {
        let root = std::env::temp_dir().join(format!("rai-texture-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("wall.png");
        image::RgbaImage::new(2, 2).save(&source).unwrap();
        let mut app = EditorApp::new(Cli::default());
        app.extract_dir = Some(root.join("session"));
        app.project_dir = Some(root.join("Game"));
        app.status = crate::editor::app::EditorStatus::Ready;
        let texture = add(&mut app, &source, "stone").unwrap();
        let running = app.begin_save(true).unwrap();

        delete(&mut app, &texture.id).unwrap();
        app.request_save();
        assert!(Path::new(&texture.path).is_file(), "the save reads it");

        app.complete_save(Err("conflict".into()));
        assert!(!Path::new(&texture.path).exists());
        assert!(
            app.pending_save
                .as_ref()
                .is_some_and(|save| save.id != running)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
