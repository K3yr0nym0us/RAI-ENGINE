//! Writing a staged project into its folder.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::read::{commit_journal, read_header, recover_pending};
use super::{FOLDER_FORMAT_VERSION, LOCAL_DIR, MANIFEST_FILE, MARKER_FILE, paths, scripts};

/// Content of the files as last read or written by this session, kept beside
/// the extracted project. It tells apart "changed here" from "changed outside".
const BASELINE_FILE: &str = ".rai-baseline.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WriteReport {
    /// Files that make up the project.
    pub files: usize,
    pub bytes: u64,
    /// Files actually created, replaced or removed.
    pub changed: usize,
}

enum Output {
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// Writes the project staged in `staging` (a `manifest.json` document plus its
/// assets) into `root`. `session` is the extracted directory of the open
/// project, where the baseline lives.
///
/// A file edited outside since the baseline is left alone when the project did
/// not change it, and fails the whole save when both changed it.
pub fn write_project(
    staging: &Path,
    root: &Path,
    session: Option<&Path>,
) -> Result<WriteReport, String> {
    fs::create_dir_all(root)
        .map_err(|error| format!("no se pudo crear {}: {error}", root.display()))?;
    recover_pending(root)?;

    let outputs = outputs(staging)?;
    let mut baseline = session.map_or_else(BTreeMap::new, |dir| load_baseline(dir, root));

    let mut report = WriteReport::default();
    let mut writes: Vec<(&String, &Output)> = Vec::new();
    let mut conflicts: Vec<&String> = Vec::new();
    let mut fresh = BTreeMap::new();
    for (relative, output) in &outputs {
        let target = paths::resolve(root, relative)?;
        let (hash, length) = match output {
            Output::Bytes(bytes) => (hash_bytes(relative, bytes), bytes.len() as u64),
            Output::File(source) => hash_file(relative, source)?,
        };
        report.files += 1;
        report.bytes += length;
        fresh.insert(relative.clone(), hash);
        if fs::metadata(&target).is_ok_and(|meta| meta.permissions().readonly()) {
            return Err(format!("{relative} es de solo lectura"));
        }
        if !target.is_file() {
            writes.push((relative, output));
            continue;
        }
        let disk = hash_file(relative, &target)?.0;
        if disk == hash {
            continue;
        }
        match baseline.get(relative) {
            Some(known) if *known == hash => {}
            Some(known) if *known != disk => conflicts.push(relative),
            _ => writes.push((relative, output)),
        }
    }
    if !conflicts.is_empty() {
        let names: Vec<&str> = conflicts.iter().map(|path| path.as_str()).collect();
        return Err(format!(
            "estos archivos cambiaron fuera del editor y también en él; vuelve a abrir el proyecto: {}",
            names.join(", ")
        ));
    }

    let removed = obsolete(root, &outputs)?;
    report.changed = writes.len() + removed.len();
    if report.changed > 0 {
        ensure_local_files(root)?;
        commit(root, &writes, &removed)?;
    }
    if let Some(dir) = session {
        baseline = fresh;
        save_baseline(dir, root, &baseline)?;
    }
    Ok(report)
}

/// Files listed by the previous save that this one no longer produces.
fn obsolete(root: &Path, outputs: &BTreeMap<String, Output>) -> Result<Vec<String>, String> {
    if !root.join(MARKER_FILE).is_file() {
        return Ok(Vec::new());
    }
    // An unreadable marker (e.g. a merge conflict) must not be overwritten.
    let previous = read_header(root)?;
    let mut removed = Vec::new();
    let listed = previous.get("files").and_then(Value::as_array);
    for relative in listed.into_iter().flatten().filter_map(Value::as_str) {
        if !outputs.contains_key(relative) && paths::resolve(root, relative)?.is_file() {
            removed.push(relative.to_string());
        }
    }
    Ok(removed)
}

/// Every file of the project: the text documents and the staged assets.
fn outputs(staging: &Path) -> Result<BTreeMap<String, Output>, String> {
    let raw = fs::read(staging.join(MANIFEST_FILE))
        .map_err(|error| format!("no se pudo leer el manifiesto: {error}"))?;
    let mut manifest = crate::save_format::decode_value(&raw)?;
    let Some(project) = manifest.as_object_mut() else {
        return Err("el manifiesto no es un objeto".to_string());
    };
    let mut outputs = BTreeMap::new();
    let mut sources = BTreeMap::new();
    let scenes = match project.remove("scenes") {
        Some(Value::Array(scenes)) => scenes,
        _ => Vec::new(),
    };
    let mut scene_files = Vec::with_capacity(scenes.len());
    let mut taken = BTreeSet::new();
    for (index, mut scene) in scenes.into_iter().enumerate() {
        let mut id = scene
            .get("id")
            .and_then(Value::as_u64)
            .unwrap_or(index as u64 + 1);
        while !taken.insert(id) {
            id += 1;
        }
        let name = format!("scene-{id}");
        scripts::externalize(&mut scene, &name, &mut sources);
        let relative = format!("scenes/{name}.json");
        outputs.insert(relative.clone(), Output::Bytes(to_text(&scene)?));
        scene_files.push(Value::String(relative));
    }
    scripts::externalize(&mut manifest, "project", &mut sources);
    for (relative, source) in sources {
        outputs.insert(relative, Output::Bytes(source.into_bytes()));
    }

    let mut assets = Vec::new();
    collect(staging, staging, &mut assets)?;
    for (relative, path) in assets {
        if relative != MANIFEST_FILE {
            outputs.insert(relative, Output::File(path));
        }
    }

    let mut files: Vec<&String> = outputs.keys().collect();
    files.sort();
    let mut marker = Map::new();
    marker.insert("format".into(), json!(FOLDER_FORMAT_VERSION));
    marker.insert("files".into(), json!(files));
    marker.insert("scenes".into(), Value::Array(scene_files));
    marker.insert("project".into(), manifest);
    let marker = to_text(&Value::Object(marker))?;
    outputs.insert(MARKER_FILE.to_string(), Output::Bytes(marker));
    Ok(outputs)
}

fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("no se pudo leer {}: {error}", dir.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("no se pudo leer {}: {error}", dir.display()))?
            .path();
        if path.is_dir() {
            collect(&path, root, out)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("ruta fuera del staging: {}", path.display()))?;
        out.push((relative.to_string_lossy().replace('\\', "/"), path));
    }
    Ok(())
}

/// Pretty JSON with sorted keys, so equal documents give equal bytes.
fn to_text(value: &Value) -> Result<Vec<u8>, String> {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                Value::Object(
                    keys.into_iter()
                        .map(|key| (key.clone(), sorted(&map[key])))
                        .collect(),
                )
            }
            other => other.clone(),
        }
    }
    let mut bytes = serde_json::to_vec_pretty(&sorted(value))
        .map_err(|error| format!("no se pudo serializar el proyecto: {error}"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Stages the changed files, records the journal and applies it.
fn commit(root: &Path, writes: &[(&String, &Output)], removed: &[String]) -> Result<(), String> {
    let pending = root.join(LOCAL_DIR).join("pending");
    let _ = fs::remove_dir_all(&pending);
    fs::create_dir_all(&pending)
        .map_err(|error| format!("no se pudo crear {}: {error}", pending.display()))?;
    let mut moves = Vec::with_capacity(writes.len());
    for (index, (relative, output)) in writes.iter().enumerate() {
        let name = index.to_string();
        let staged = pending.join(&name);
        stage(output, &staged)
            .map_err(|error| format!("no se pudo escribir {relative}: {error}"))?;
        moves.push(json!([name, relative]));
    }
    commit_journal(root, &json!({ "moves": moves, "delete": removed }))
}

fn stage(output: &Output, staged: &Path) -> std::io::Result<()> {
    let mut file = File::create(staged)?;
    match output {
        Output::Bytes(bytes) => file.write_all(bytes)?,
        Output::File(source) => {
            std::io::copy(&mut File::open(source)?, &mut file)?;
        }
    }
    file.sync_all()
}

/// Git setup files, written once and then owned by the user.
fn ensure_local_files(root: &Path) -> Result<(), String> {
    let local = root.join(LOCAL_DIR);
    fs::create_dir_all(&local)
        .map_err(|error| format!("no se pudo crear {}: {error}", local.display()))?;
    for (path, content) in [
        (local.join(".gitignore"), "*\n"),
        (root.join(".gitignore"), ".rai/\n*.rai-tmp\n"),
        (
            root.join(".gitattributes"),
            "*.json text eol=lf\n*.rhai text eol=lf\n*.raiasset binary\n",
        ),
    ] {
        if fs::symlink_metadata(&path).is_err() {
            fs::write(&path, content)
                .map_err(|error| format!("no se pudo escribir {}: {error}", path.display()))?;
        }
    }
    Ok(())
}

/// Line endings of text files are not content: git may rewrite them.
fn is_text(relative: &str) -> bool {
    relative.ends_with(".json") || relative.ends_with(".rhai")
}

fn hash_bytes(relative: &str, bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    if is_text(relative) {
        for part in bytes.split(|byte| *byte == b'\r') {
            hasher.write(part);
        }
    } else {
        hasher.write(bytes);
    }
    hasher.finish()
}

fn hash_file(relative: &str, path: &Path) -> Result<(u64, u64), String> {
    let failed = |error: std::io::Error| format!("no se pudo leer {}: {error}", path.display());
    let mut file = File::open(path).map_err(failed)?;
    if is_text(relative) {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(failed)?;
        return Ok((hash_bytes(relative, &bytes), bytes.len() as u64));
    }
    let mut hasher = DefaultHasher::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut length = 0u64;
    loop {
        // Fill whole chunks: the hash must not depend on short reads.
        let mut filled = 0;
        while filled < buffer.len() {
            let read = file.read(&mut buffer[filled..]).map_err(failed)?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        if filled == 0 {
            return Ok((hasher.finish(), length));
        }
        hasher.write(&buffer[..filled]);
        length += filled as u64;
    }
}

fn load_baseline(session: &Path, root: &Path) -> BTreeMap<String, u64> {
    let read = || -> Option<BTreeMap<String, u64>> {
        let raw = fs::read(session.join(BASELINE_FILE)).ok()?;
        let value: Value = serde_json::from_slice(&raw).ok()?;
        if value.get("root")?.as_str()? != root.to_string_lossy() {
            return None;
        }
        serde_json::from_value(value.get("files")?.clone()).ok()
    };
    read().unwrap_or_default()
}

fn save_baseline(session: &Path, root: &Path, files: &BTreeMap<String, u64>) -> Result<(), String> {
    let value = json!({ "root": root.to_string_lossy(), "files": files });
    fs::write(session.join(BASELINE_FILE), value.to_string())
        .map_err(|error| format!("no se pudo registrar el estado del proyecto: {error}"))
}

/// Records what was just read from disk as the baseline of this session.
pub(super) fn record_baseline(session: &Path, root: &Path, files: &[String]) -> Result<(), String> {
    let mut hashes = BTreeMap::new();
    for relative in files {
        let path = paths::resolve(root, relative)?;
        if path.is_file() {
            hashes.insert(relative.clone(), hash_file(relative, &path)?.0);
        }
    }
    save_baseline(session, root, &hashes)
}
