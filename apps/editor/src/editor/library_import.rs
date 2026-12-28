//! Imported sprites, fonts, HUD images and backgrounds each get an id and own
//! `library/<id>/` in the project, so every path to their file names the
//! resource by id: two files with the same name never collide.

use std::path::Path;

use rai_engine_core::resource_id::new_resource_id;
use rai_engine_core::texture_refs::{LIBRARY_DIR, owned_rel};
use serde_json::Value;

/// Gives a new library load command its id and project copy. Commands that
/// already carry an id, or point inside an owned folder, are left alone.
pub(crate) fn adopt(project: Option<&Path>, command: &mut Value) {
    let prefix = match command.get("cmd").and_then(Value::as_str) {
        Some("load_sprite") => "spr",
        Some("load_font") => "fnt",
        Some("load_hud_image") => "img",
        Some("load_background_asset") => "bg",
        _ => return,
    };
    if command.get("id").is_some_and(|id| !id.is_null()) {
        return;
    }
    let Some(path) = command.get("path").and_then(Value::as_str) else {
        return;
    };
    let source = Path::new(path);
    let (Some(project), Some(file_name)) = (project, source.file_name()) else {
        return;
    };
    if owned_rel(path).is_some() || !source.is_file() {
        return;
    }
    let id = new_resource_id(prefix);
    let folder = project.join(LIBRARY_DIR).join(&id);
    let file = folder.join(file_name);
    if let Err(error) = std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(source, &file))
    {
        log::warn!("[recursos] no se pudo copiar {path}: {error}");
        return;
    }
    command["path"] = Value::from(file.to_string_lossy().into_owned());
    command["id"] = Value::from(id);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn files_with_the_same_name_get_their_own_folder() {
        let root = std::env::temp_dir().join(new_resource_id("library_import_test"));
        let project = root.join("project");
        let mut loaded = Vec::new();
        for folder in ["a", "b"] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("font.ttf"), folder).unwrap();
            let mut command = json!({
                "cmd": "load_font",
                "path": dir.join("font.ttf").to_string_lossy(),
                "name": "font",
            });
            adopt(Some(&project), &mut command);
            loaded.push(command);
        }
        assert_ne!(loaded[0]["id"], loaded[1]["id"]);
        for (command, content) in loaded.iter().zip(["a", "b"]) {
            let path = command["path"].as_str().unwrap();
            let id = command["id"].as_str().unwrap();
            assert_eq!(
                owned_rel(path),
                Some(format!("{LIBRARY_DIR}/{id}/font.ttf"))
            );
            assert_eq!(std::fs::read_to_string(path).unwrap(), content);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
