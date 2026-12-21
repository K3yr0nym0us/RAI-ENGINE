use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::resolve::{
    load_project_from_extract_dir, resolve_build_payload_dir, resolve_project_root,
};

fn manifest_dir(tag: &str, manifest: Value) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rai-load-2d-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create manifest test directory");
    let bytes = rai_engine_core::save_format::encode(&manifest).expect("encode manifest");
    std::fs::write(dir.join("manifest.json"), bytes).expect("write manifest test file");
    dir
}

fn build_root_dir(tag: &str, build_json: Value, with_payload_manifest: bool) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("rai-build-2d-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(dir.join("game")).expect("create build test directory");
    std::fs::write(
        dir.join("build.json"),
        serde_json::to_string_pretty(&build_json).expect("build.json válido"),
    )
    .expect("write build test file");
    if with_payload_manifest {
        std::fs::write(dir.join("game").join("manifest.json"), b"RAISAVE\0")
            .expect("write payload manifest");
    }
    dir
}

#[test]
fn build_root_resolves_its_payload_dir() {
    let dir = build_root_dir(
        "match",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "game" }),
        true,
    );
    assert_eq!(
        resolve_build_payload_dir(&dir, "2D"),
        Some(dir.join("game")),
        "la raíz de build debe desembalar a su payload"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn build_root_rejects_wrong_engine_traversal_and_missing_payload() {
    let wrong_engine = build_root_dir(
        "engine",
        json!({ "formatVersion": 1, "engine": "3D", "payload": "game" }),
        true,
    );
    assert_eq!(resolve_build_payload_dir(&wrong_engine, "2D"), None);

    let traversal = build_root_dir(
        "traversal",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "../fuera" }),
        true,
    );
    assert_eq!(resolve_build_payload_dir(&traversal, "2D"), None);

    let missing = build_root_dir(
        "missing",
        json!({ "formatVersion": 1, "engine": "2D", "payload": "game" }),
        false,
    );
    assert_eq!(resolve_build_payload_dir(&missing, "2D"), None);

    for dir in [wrong_engine, traversal, missing] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn plain_extract_dir_passes_through_unchanged() {
    let dir = manifest_dir(
        "plain",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
        }),
    );
    assert_eq!(resolve_project_root(&dir.to_string_lossy(), "2D"), dir);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn project_loader_rejects_the_legacy_json_manifest() {
    let dir = manifest_dir(
        "legacy",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
        }),
    );
    std::fs::write(dir.join("manifest.json"), b"{\"type\":\"2D\"}")
        .expect("write legacy json manifest");
    let error = load_project_from_extract_dir(&dir.to_string_lossy())
        .expect_err("el manifiesto JSON anterior debe rechazarse");
    assert!(error.contains("JSON anterior"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn embedded_demo_loads_without_legacy_compatibility() {
    let dir = crate::engine2d::bundled_demo::ensure_bundled_demo_2d_extract_dir()
        .expect("extract embedded demo");
    let project = load_project_from_extract_dir(&dir.to_string_lossy())
        .expect("embedded demo must load with the clean contract");

    assert_eq!(project.r#type, "2D");
    assert_eq!(project.i18n.default_language.to_string(), "en");
    assert_eq!(project.i18n.fallback_language.to_string(), "en");
}

#[test]
fn project_loader_rejects_legacy_or_missing_i18n_manifests() {
    let valid = manifest_dir(
        "valid",
        json!({
            "type": "2D",
            "gameStyle": "platformer",
            "i18n": {
                "defaultLanguage": "en",
                "fallbackLanguage": "en",
                "catalogPaths": []
            }
        }),
    );
    assert!(load_project_from_extract_dir(&valid.to_string_lossy()).is_ok());
    let _ = std::fs::remove_dir_all(valid);

    for (tag, manifest) in [
        (
            "version",
            json!({
                "type": "2D",
                "gameStyle": "platformer",
                "version": 1,
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        ),
        (
            "language",
            json!({
                "type": "2D",
                "gameStyle": "platformer",
                "language": "es",
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        ),
        (
            "missing",
            json!({ "type": "2D", "gameStyle": "platformer" }),
        ),
        (
            "null",
            json!({ "type": "2D", "gameStyle": "platformer", "i18n": null }),
        ),
    ] {
        let dir = manifest_dir(tag, manifest);
        assert!(
            load_project_from_extract_dir(&dir.to_string_lossy()).is_err(),
            "el manifiesto {tag} debe rechazarse"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
