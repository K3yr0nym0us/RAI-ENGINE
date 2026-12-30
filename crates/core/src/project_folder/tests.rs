use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::*;

struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("rai-folder-{tag}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manifest(script: &str) -> Value {
    json!({
        "type": "3D",
        "blueprints": [{ "id": "bp", "visualScriptRhai": "fn a() {}" }],
        "playerUiButtons": [{ "id": "go", "script_rhai": "fn click() {}" }],
        "scenes": [{
            "id": 1,
            "entities": [{
                "id": 7,
                "value": 0.1_f32,
                "scripts": [{ "name": "move.rhai", "source": script }],
                "controls": { "keyboard_mouse": { "A": { "name": "a", "source": "fn b() {}" } } }
            }]
        }]
    })
}

fn stage(dir: &Path, manifest: &Value, asset: Option<&[u8]>) {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    let bytes = crate::save_format::encode(manifest).unwrap();
    fs::write(dir.join("manifest.json"), bytes).unwrap();
    if let Some(asset) = asset {
        fs::create_dir_all(dir.join("sounds")).unwrap();
        fs::write(dir.join("sounds/hit.wav"), asset).unwrap();
    }
}

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                out.push((name.replace('\\', "/"), fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn delete_project_removes_only_project_folders() {
    let temp = Temp::new("delete");
    let project = temp.0.join("Game");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join(MARKER_FILE), "{}").unwrap();
    let plain = temp.dir("Plain");
    assert!(delete_project(&plain).is_err());
    assert!(plain.is_dir());
    delete_project(&project).unwrap();
    assert!(!project.exists());
    assert!(temp.0.is_dir());
}

#[test]
fn rename_project_moves_the_folder_and_rejects_conflicts() {
    let temp = Temp::new("rename");
    let project = temp.dir("Old Name");
    fs::write(project.join(MARKER_FILE), "{}").unwrap();
    let renamed = rename_project(&project, "New Game").unwrap();
    assert_eq!(renamed, temp.0.join("New Game"));
    assert!(!project.exists());
    assert!(is_project_dir(&renamed));
    assert_eq!(rename_project(&renamed, "New Game").unwrap(), renamed);
    assert!(rename_project(&renamed, "").is_err());
    assert!(rename_project(&renamed, "../escape").is_err());

    let taken = temp.dir("Taken");
    fs::write(taken.join(MARKER_FILE), "{}").unwrap();
    assert!(rename_project(&renamed, "Taken").is_err());
    assert!(is_project_dir(&renamed));
    assert!(is_project_dir(&taken));
}

#[test]
fn layout_round_trip_and_deterministic_output() {
    let temp = Temp::new("roundtrip");
    let staging = temp.dir("staging");
    let root = temp.0.join("Game");
    let session = temp.dir("session");
    stage(&staging, &manifest("fn tick() {\n}"), Some(b"RIFF"));
    write_project(&staging, &root, Some(&session)).unwrap();

    let names: Vec<String> = snapshot(&root).into_iter().map(|file| file.0).collect();
    for expected in [
        ".gitignore",
        "project.rai.json",
        "scenes/scene-1.json",
        "sounds/hit.wav",
        "scripts/scene-1/entities/7/move.rhai",
    ] {
        assert!(names.contains(&expected.to_string()), "{names:?}");
    }
    assert!(is_project_dir(&root));
    assert_eq!(project_root(&root.join(MARKER_FILE)), Some(root.clone()));
    let marker = fs::read_to_string(root.join(MARKER_FILE)).unwrap();
    assert!(!marker.contains("fn click"));

    let before = snapshot(&root);
    let report = write_project(&staging, &root, Some(&session)).unwrap();
    assert_eq!(report.changed, 0);
    assert_eq!(snapshot(&root), before);

    let opened = temp.dir("opened");
    let read = read_project(&root, &opened).unwrap();
    assert_eq!(read, manifest("fn tick() {\n}"));
    assert_eq!(fs::read(opened.join("sounds/hit.wav")).unwrap(), b"RIFF");

    // Saving what was just read changes nothing.
    stage(&staging, &read, Some(b"RIFF"));
    assert_eq!(
        write_project(&staging, &root, Some(&opened))
            .unwrap()
            .changed,
        0
    );
}

#[test]
fn removed_content_is_deleted_and_user_files_stay() {
    let temp = Temp::new("remove");
    let staging = temp.dir("staging");
    let root = temp.0.join("Game");
    stage(&staging, &manifest("fn a() {}"), Some(b"RIFF"));
    write_project(&staging, &root, None).unwrap();
    fs::write(root.join("notes.txt"), "mine").unwrap();

    stage(&staging, &json!({ "type": "3D", "scenes": [] }), None);
    write_project(&staging, &root, None).unwrap();
    assert!(!root.join("sounds").exists());
    assert!(!root.join("scripts").exists());
    assert!(!root.join("scenes").exists());
    assert_eq!(fs::read_to_string(root.join("notes.txt")).unwrap(), "mine");
}

#[test]
fn external_edits_are_kept_or_reported_never_overwritten() {
    let temp = Temp::new("external");
    let staging = temp.dir("staging");
    let root = temp.0.join("Game");
    let session = temp.dir("session");
    stage(&staging, &manifest("fn a() {}"), None);
    write_project(&staging, &root, Some(&session)).unwrap();
    let script = root.join("scripts/scene-1/entities/7/move.rhai");
    fs::write(&script, "fn outside() {}").unwrap();

    write_project(&staging, &root, Some(&session)).unwrap();
    assert_eq!(fs::read_to_string(&script).unwrap(), "fn outside() {}");

    stage(&staging, &manifest("fn inside() {}"), None);
    let error = write_project(&staging, &root, Some(&session)).unwrap_err();
    assert!(error.contains("move.rhai"), "{error}");
    assert_eq!(fs::read_to_string(&script).unwrap(), "fn outside() {}");
}

#[test]
fn crlf_checkouts_are_not_rewritten() {
    let temp = Temp::new("crlf");
    let staging = temp.dir("staging");
    let root = temp.0.join("Game");
    stage(&staging, &manifest("fn a() {\n}"), None);
    write_project(&staging, &root, None).unwrap();
    let scene = root.join("scenes/scene-1.json");
    let crlf = fs::read_to_string(&scene).unwrap().replace('\n', "\r\n");
    fs::write(&scene, &crlf).unwrap();
    assert_eq!(write_project(&staging, &root, None).unwrap().changed, 0);
}

#[test]
fn interrupted_commits_roll_forward_and_staging_alone_is_discarded() {
    let temp = Temp::new("recover");
    let root = temp.dir("Game");
    let pending = root.join(".rai/pending");
    fs::create_dir_all(&pending).unwrap();
    fs::write(root.join("old.json"), "old").unwrap();
    fs::write(pending.join("0"), "new").unwrap();
    recover_pending(&root).unwrap();
    assert!(!pending.exists());

    fs::create_dir_all(&pending).unwrap();
    fs::write(pending.join("0"), "new").unwrap();
    fs::write(
        root.join(".rai/commit.json"),
        r#"{"moves":[["0","scenes/scene-1.json"]],"delete":["old.json"]}"#,
    )
    .unwrap();
    recover_pending(&root).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("scenes/scene-1.json")).unwrap(),
        "new"
    );
    assert!(!root.join("old.json").exists());
    assert!(!root.join(".rai/commit.json").exists());
}

#[test]
fn paths_outside_the_project_are_refused() {
    let temp = Temp::new("escape");
    let root = temp.dir("Game");
    for path in [
        "../x",
        "/x",
        "C:/x",
        "a/../../x",
        r"a\x",
        ".git/config",
        ".GIT./x",
        ".rai/x",
    ] {
        let marker = json!({ "format": 1, "files": [path], "scenes": [], "project": {} });
        fs::write(root.join(MARKER_FILE), marker.to_string()).unwrap();
        let error = read_project(&root, &temp.dir("session")).unwrap_err();
        assert!(error.contains("ruta no permitida"), "{path}: {error}");
    }
}

#[test]
fn lists_only_project_folders() {
    let temp = Temp::new("list");
    let projects = temp.dir("projects");
    temp.dir("projects/plain");
    let staging = temp.dir("staging");
    stage(&staging, &manifest("fn a() {}"), None);
    write_project(&staging, &projects.join("Beta"), None).unwrap();
    write_project(&staging, &projects.join("alpha"), None).unwrap();
    let found: Vec<(String, String)> = list_projects(&projects)
        .into_iter()
        .map(|project| (project.name, project.project_type))
        .collect();
    assert_eq!(
        found,
        [("alpha".into(), "3D".into()), ("Beta".into(), "3D".into())]
    );
}

fn round_trip(tag: &str, document: &Value) -> Value {
    let temp = Temp::new(tag);
    let staging = temp.0.join("staging");
    stage(&staging, document, None);
    let project = temp.dir("project");
    write_project(&staging, &project, None).unwrap();
    read_project(&project, &temp.dir("session")).unwrap()
}

#[test]
fn interface_screens_and_selections_survive_the_round_trip() {
    let mut document = manifest("fn a() {}");
    document["playerUiScreens"] = json!([{ "id": "hud", "scene_id": 2 }, { "id": "shared" }]);
    document["menuUiScreens"] = json!([{ "id": "pause", "scene_id": 1 }]);
    document["beltUiScreens"] = json!([{ "id": "belt", "scene_id": 1 }]);
    document["lifeUiScreens"] = json!([{ "id": "life" }]);
    document["uiSelections"] =
        json!([{ "scene_id": 1, "hud": "shared", "belt": "belt", "life": "life" }]);
    let loaded = round_trip("interface", &document);
    for key in [
        "playerUiScreens",
        "menuUiScreens",
        "beltUiScreens",
        "lifeUiScreens",
        "uiSelections",
    ] {
        assert_eq!(loaded[key], document[key], "{key}");
    }
}

#[test]
fn deleted_content_stays_deleted_after_reopening() {
    let temp = Temp::new("deleted");
    let staging = temp.0.join("staging");
    let project = temp.dir("project");
    let session = temp.dir("session");
    let mut document = manifest("fn a() {}");
    document["menuUiScreens"] = json!([{ "id": "pause" }]);
    document["interactionTooltips"] = json!([{ "id": "tip", "script": "fn t() {}" }]);
    stage(&staging, &document, Some(b"sound"));
    write_project(&staging, &project, Some(&session)).unwrap();

    for key in [
        "menuUiScreens",
        "interactionTooltips",
        "blueprints",
        "playerUiButtons",
    ] {
        document[key] = json!([]);
    }
    document["scenes"][0]["entities"] = json!([]);
    stage(&staging, &document, None);
    write_project(&staging, &project, Some(&session)).unwrap();

    let loaded = read_project(&project, &temp.dir("reopened")).unwrap();
    for key in [
        "menuUiScreens",
        "interactionTooltips",
        "blueprints",
        "playerUiButtons",
    ] {
        assert_eq!(loaded[key], json!([]), "{key}");
    }
    assert_eq!(loaded["scenes"][0]["entities"], json!([]));
    let files: Vec<String> = snapshot(&project)
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert!(
        !files.iter().any(|path| path.ends_with(".rhai")),
        "{files:?}"
    );
    assert!(
        !files.iter().any(|path| path.ends_with("hit.wav")),
        "{files:?}"
    );
}
