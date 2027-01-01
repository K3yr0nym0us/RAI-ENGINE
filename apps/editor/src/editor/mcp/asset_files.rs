use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::caps;

const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 100;

fn allowed_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "gltf"
            | "glb"
            | "obj"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "tga"
            | "bmp"
            | "ktx2"
            | "hdr"
            | "wav"
            | "mp3"
            | "ogg"
            | "flac"
            | "ttf"
            | "otf"
            | "ttc"
    )
}

fn kind_for_extension(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "gltf" | "glb" | "obj" => "model",
        "png" | "jpg" | "jpeg" | "webp" | "tga" | "bmp" | "ktx2" | "hdr" => "image",
        "wav" | "mp3" | "ogg" | "flac" => "sound",
        "ttf" | "otf" | "ttc" => "font",
        _ => "other",
    }
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Value>, truncated: &mut bool) {
    if out.len() >= MAX_ENTRIES {
        *truncated = true;
        return;
    }
    if depth > MAX_DEPTH {
        *truncated = true;
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= MAX_ENTRIES {
            *truncated = true;
            return;
        }
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            // Skip hidden/system-ish dirs.
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            walk(&path, depth + 1, out, truncated);
            if *truncated && out.len() >= MAX_ENTRIES {
                return;
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !allowed_extension(ext) {
            continue;
        }
        let rel_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        out.push(json!({
            "path": path.to_string_lossy().to_string(),
            "name": rel_name,
            "extension": ext.to_ascii_lowercase(),
            "kind": kind_for_extension(ext),
        }));
    }
}

pub(crate) fn list_asset_files(dir: &str) -> Result<Value, String> {
    let dir = dir.trim();
    if dir.is_empty() {
        return Err("list_asset_files requires a non-empty 'dir'".into());
    }
    let root = PathBuf::from(dir);
    if !root.exists() {
        return Err(format!("directory does not exist: {dir}"));
    }
    if !root.is_dir() {
        return Err(format!("not a directory: {dir}"));
    }
    let mut files = Vec::new();
    let mut truncated = false;
    walk(&root, 0, &mut files, &mut truncated);
    let mut out = json!({
        "dir": root.to_string_lossy().to_string(),
        "count": files.len(),
        "truncated": truncated,
        "files": files,
    });
    if truncated {
        caps::add_hint(&mut out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{allowed_extension, kind_for_extension};

    #[test]
    fn allows_expected_asset_extensions() {
        assert!(allowed_extension("glb"));
        assert!(allowed_extension("PNG"));
        assert!(allowed_extension("wav"));
        assert!(allowed_extension("ttf"));
        assert!(!allowed_extension("fbx"));
        assert!(!allowed_extension("rs"));
        assert!(!allowed_extension("exe"));
    }

    #[test]
    fn kind_maps_extensions() {
        assert_eq!(kind_for_extension("gltf"), "model");
        assert_eq!(kind_for_extension("jpg"), "image");
        assert_eq!(kind_for_extension("ogg"), "sound");
        assert_eq!(kind_for_extension("otf"), "font");
        assert_eq!(kind_for_extension("fbx"), "other");
    }
}
