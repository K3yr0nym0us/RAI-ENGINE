//! Reading a project folder into a session directory, and crash recovery.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use serde_json::Value;

use super::write::record_baseline;
use super::{
    FOLDER_FORMAT_VERSION, LOCAL_DIR, MANIFEST_FILE, MARKER_FILE, MAX_TEXT_BYTES, paths, scripts,
};

const JOURNAL_FILE: &str = "commit.json";

/// Reads the project in `root`: copies its assets into `session`, writes the
/// assembled `manifest.json` there and returns it.
pub fn read_project(root: &Path, session: &Path) -> Result<Value, String> {
    recover_pending(root)?;
    let marker = read_marker(root)?;
    let files = string_list(&marker, "files")?;
    let scene_files = string_list(&marker, "scenes")?;
    let mut manifest = marker
        .get("project")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(|| format!("{MARKER_FILE} no describe un proyecto"))?;

    let mut load = |relative: &str| -> Result<String, String> {
        read_text(&paths::resolve(root, relative)?).map(|text| text.replace("\r\n", "\n"))
    };
    let mut scenes = Vec::with_capacity(scene_files.len());
    for relative in &scene_files {
        let mut scene = parse(relative, &load(relative)?)?;
        scripts::inline(&mut scene, &mut load)?;
        scenes.push(scene);
    }
    scripts::inline(&mut manifest, &mut load)?;
    if let Some(project) = manifest.as_object_mut() {
        project.insert("scenes".into(), Value::Array(scenes));
    }

    for relative in &files {
        if relative.starts_with("scenes/") || relative.starts_with("scripts/") {
            continue;
        }
        let source = paths::resolve(root, relative)?;
        if !source.is_file() {
            log::warn!("[proyecto] falta el archivo {relative}");
            continue;
        }
        let target = session.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("no se pudo crear {}: {error}", parent.display()))?;
        }
        fs::copy(&source, &target)
            .map_err(|error| format!("no se pudo copiar {relative}: {error}"))?;
    }

    let bytes = crate::save_format::encode(&manifest)?;
    fs::write(session.join(MANIFEST_FILE), bytes)
        .map_err(|error| format!("no se pudo escribir el manifiesto: {error}"))?;
    let mut tracked = files;
    tracked.push(MARKER_FILE.to_string());
    record_baseline(session, root, &tracked)?;
    Ok(manifest)
}

/// Settings of the project (type, game style, ...) without loading it.
pub fn read_header(root: &Path) -> Result<Value, String> {
    let marker = read_marker(root)?;
    let mut header = marker
        .get("project")
        .cloned()
        .ok_or_else(|| format!("{MARKER_FILE} no describe un proyecto"))?;
    if let (Some(header), Some(files)) = (header.as_object_mut(), marker.get("files")) {
        header.insert("files".into(), files.clone());
    }
    Ok(header)
}

fn read_marker(root: &Path) -> Result<Value, String> {
    let path = paths::resolve(root, MARKER_FILE)?;
    let marker = parse(MARKER_FILE, &read_text(&path)?)?;
    match marker.get("format").and_then(Value::as_u64) {
        Some(FOLDER_FORMAT_VERSION) => Ok(marker),
        other => Err(format!(
            "formato de proyecto no soportado: {other:?} (se esperaba {FOLDER_FORMAT_VERSION})"
        )),
    }
}

fn string_list(marker: &Value, key: &str) -> Result<Vec<String>, String> {
    marker
        .get(key)
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or_else(|| format!("{MARKER_FILE} no tiene la lista '{key}'"))
}

fn parse(name: &str, text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|error| format!("{name} no es JSON válido: {error}"))
}

fn read_text(path: &Path) -> Result<String, String> {
    let failed = |error: std::io::Error| format!("no se pudo leer {}: {error}", path.display());
    let file = File::open(path).map_err(failed)?;
    let mut text = String::new();
    file.take(MAX_TEXT_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(failed)?;
    if text.len() as u64 > MAX_TEXT_BYTES {
        return Err(format!("{} es demasiado grande", path.display()));
    }
    Ok(text)
}

/// Writes the journal of a save whose files are already staged, then applies it.
pub(super) fn commit_journal(root: &Path, journal: &Value) -> Result<(), String> {
    let local = root.join(LOCAL_DIR);
    let temporary = local.join("commit.rai-tmp");
    let failed = |error: std::io::Error| format!("no se pudo registrar el guardado: {error}");
    let mut file = File::create(&temporary).map_err(failed)?;
    file.write_all(journal.to_string().as_bytes())
        .map_err(failed)?;
    file.sync_all().map_err(failed)?;
    drop(file);
    fs::rename(&temporary, local.join(JOURNAL_FILE)).map_err(failed)?;
    recover_pending(root)
}

/// Finishes a committed save that was interrupted; an uncommitted one is
/// discarded and the previous project stays.
pub fn recover_pending(root: &Path) -> Result<(), String> {
    let local = root.join(LOCAL_DIR);
    if fs::symlink_metadata(&local).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("{LOCAL_DIR} no puede ser un enlace simbólico"));
    }
    let journal_path = local.join(JOURNAL_FILE);
    let pending = local.join("pending");
    if !journal_path.is_file() {
        let _ = fs::remove_dir_all(&pending);
        return Ok(());
    }
    let journal = parse(JOURNAL_FILE, &read_text(&journal_path)?)?;
    let moves: Vec<(String, String)> = journal
        .get("moves")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or_else(|| "registro de guardado dañado".to_string())?;
    let delete = string_list(&journal, "delete")?;

    for (staged, relative) in &moves {
        // Staged names are indices; anything else is not ours.
        if staged.parse::<usize>().is_err() {
            return Err("registro de guardado dañado".to_string());
        }
        let source = pending.join(staged);
        if !source.is_file() {
            continue;
        }
        let target = paths::resolve(root, relative)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("no se pudo crear {}: {error}", parent.display()))?;
        }
        replace(&source, &target)
            .map_err(|error| format!("no se pudo reemplazar {relative}: {error}"))?;
    }
    for relative in &delete {
        let target = paths::resolve(root, relative)?;
        if target.is_file() {
            fs::remove_file(&target)
                .map_err(|error| format!("no se pudo borrar {relative}: {error}"))?;
            remove_empty_parents(root, &target);
        }
    }
    fs::remove_file(&journal_path)
        .map_err(|error| format!("no se pudo cerrar el guardado: {error}"))?;
    let _ = fs::remove_dir_all(&pending);
    Ok(())
}

/// Antivirus and indexers hold new files open for a moment on Windows.
fn replace(source: &Path, target: &Path) -> std::io::Result<()> {
    // A read-only target stays protected instead of being renamed over.
    if fs::metadata(target).is_ok_and(|meta| meta.permissions().readonly()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "es de solo lectura",
        ));
    }
    let mut attempt = 1;
    loop {
        match fs::rename(source, target) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && attempt < 20 =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn remove_empty_parents(root: &Path, file: &Path) {
    let mut parent = file.parent();
    while let Some(dir) = parent.filter(|dir| *dir != root && dir.starts_with(root)) {
        if fs::remove_dir(dir).is_err() {
            break;
        }
        parent = dir.parent();
    }
}
