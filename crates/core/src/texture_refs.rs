//! References to the textures a user loads. Each one owns a project folder
//! (`textures/user/<id>/`) holding its image and everything made from it, so a
//! path anywhere inside that folder is a reference to the texture.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Project folder of the user's textures.
pub const USER_TEXTURES_DIR: &str = "textures/user";

/// Project folder of the imported library resources (sprites, fonts, HUD
/// images and backgrounds), one `library/<id>/` each.
pub const LIBRARY_DIR: &str = "library";

/// Id prefixes of the resources that own a folder under [`LIBRARY_DIR`].
pub const LIBRARY_ID_PREFIXES: [&str; 4] = ["spr_", "fnt_", "img_", "bg_"];

fn rel_from(path: &str, root: &str) -> Option<String> {
    // Scripts and other text that mention a path are not a path themselves.
    if path.contains(['\n', '"', '\'']) {
        return None;
    }
    let path = path.replace('\\', "/");
    let start = path.find(&format!("{root}/"))?;
    if start != 0 && !path[..start].ends_with('/') {
        return None;
    }
    // Manifests are untrusted: the result is joined to a project folder, so it
    // may not climb out of it or restart from a root or drive.
    let rel = &path[start..];
    let escapes = rel.split('/').any(|part| {
        matches!(part, "" | "." | "..")
            || matches!(part.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
    });
    (!escapes).then(|| rel.to_string())
}

/// Project-relative path of a user texture file, from any form of its path.
pub fn user_texture_rel(path: &str) -> Option<String> {
    rel_from(path, USER_TEXTURES_DIR)
}

/// Project-relative path of a file inside a folder a resource owns (a user
/// texture or a library resource), from any form of its path.
pub fn owned_rel(path: &str) -> Option<String> {
    user_texture_rel(path).or_else(|| {
        let rel = rel_from(path, LIBRARY_DIR)?;
        let id = rel.split('/').nth(1)?;
        LIBRARY_ID_PREFIXES
            .iter()
            .any(|prefix| id.starts_with(prefix))
            .then_some(rel)
    })
}

/// Folder (`textures/user/<id>`) of the texture a path belongs to.
pub fn user_texture_folder(path: &str) -> Option<String> {
    let rel = user_texture_rel(path)?;
    let (folder, _) = rel.rsplit_once('/')?;
    (folder.len() > USER_TEXTURES_DIR.len()).then(|| folder.to_string())
}

pub fn refers_to(path: &str, folder: &str) -> bool {
    user_texture_folder(path).is_some_and(|found| found == folder)
}

/// Names of the closest named objects around every reference to `folder`.
pub fn users(value: &Value, folder: &str) -> Vec<String> {
    fn walk(value: &Value, owner: &str, folder: &str, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                let owner = map.get("name").and_then(Value::as_str).unwrap_or(owner);
                for child in map.values() {
                    walk(child, owner, folder, found);
                }
            }
            Value::Array(list) => {
                for child in list {
                    walk(child, owner, folder, found);
                }
            }
            Value::String(text) if refers_to(text, folder) => found.push(owner.to_string()),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(value, "", folder, &mut found);
    found.sort();
    found.dedup();
    found
}

/// Clears every reference to `folder`. A list item that is the image (its
/// `path`: an entity, a resource or a frame) goes with it; any other field goes
/// back to its default. Returns whether anything changed.
pub fn scrub(value: &mut Value, folder: &str) -> bool {
    let is_ref = |value: &Value| value.as_str().is_some_and(|text| refers_to(text, folder));
    let mut changed = false;
    match value {
        Value::Array(list) => {
            let before = list.len();
            list.retain(|item| !item.get("path").is_some_and(is_ref));
            changed |= list.len() != before;
            for item in list {
                if is_ref(item) {
                    *item = Value::Null;
                    changed = true;
                } else {
                    changed |= scrub(item, folder);
                }
            }
        }
        Value::Object(map) => {
            let before = map.len();
            map.retain(|_, item| !is_ref(item));
            changed |= map.len() != before;
            for item in map.values_mut() {
                changed |= scrub(item, folder);
            }
        }
        _ => {}
    }
    changed
}

/// [`scrub`] on a typed value; it is left as it was if it cannot be rebuilt.
pub fn scrub_typed<T: Serialize + DeserializeOwned>(item: &mut T, folder: &str) -> bool {
    let Ok(mut value) = serde_json::to_value(&*item) else {
        return false;
    };
    if !scrub(&mut value, folder) {
        return false;
    }
    match serde_json::from_value(value) {
        Ok(clean) => {
            *item = clean;
            true
        }
        Err(error) => {
            log::error!("[textures] no se pudo quitar {folder}: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FOLDER: &str = "textures/user/wall_1";

    #[test]
    fn only_paths_inside_the_folder_are_references() {
        assert!(refers_to("textures/user/wall_1/wall.raiasset", FOLDER));
        assert!(refers_to(
            "C:\\game\\textures\\user\\wall_1\\wall.png",
            FOLDER
        ));
        assert!(!refers_to("textures/user/wall_10/wall.png", FOLDER));
        assert!(!refers_to("textures/shapes/wall.raiasset", FOLDER));
        assert!(!refers_to(
            "load(\"textures/user/wall_1/wall.png\")",
            FOLDER
        ));
    }

    #[test]
    fn library_resources_own_a_folder_named_by_their_id() {
        assert_eq!(
            owned_rel("C:\\game\\library\\fnt_1\\Inter.ttf").as_deref(),
            Some("library/fnt_1/Inter.ttf")
        );
        assert_eq!(owned_rel("C:/Users/me/library/fonts/Inter.ttf"), None);
    }

    #[test]
    fn paths_that_leave_the_owned_folder_are_rejected() {
        for path in [
            "textures/user/../../secret.png",
            "library/fnt_1/..\\..\\..\\secret.ttf",
            "textures/user//etc/passwd",
            "textures/user/C:/secret.png",
            "library/fnt_1/./Inter.ttf",
        ] {
            assert_eq!(owned_rel(path), None, "{path}");
        }
        // Only the returned part is checked, not the absolute prefix.
        assert_eq!(
            owned_rel("/games/demo/../demo/textures/user/wall_1/a..b.png").as_deref(),
            Some("textures/user/wall_1/a..b.png")
        );
    }

    #[test]
    fn scrubbing_leaves_no_reference_behind() {
        let image = "textures/user/wall_1/wall.png";
        let mut scene = json!({
            "name": "Level",
            "backgroundPath": image,
            "entities": [
                { "name": "Poster", "path": image },
                { "name": "Box", "path": "[Box]", "box_shape": { "texture_path": image } },
            ],
            "biomes": [null, image],
        });
        assert_eq!(users(&scene, FOLDER), ["Box", "Level", "Poster"]);
        assert!(scrub(&mut scene, FOLDER));
        assert_eq!(
            scene,
            json!({
                "name": "Level",
                "entities": [{ "name": "Box", "path": "[Box]", "box_shape": {} }],
                "biomes": [null, null],
            })
        );
        assert!(!scrub(&mut scene, FOLDER));
    }
}
