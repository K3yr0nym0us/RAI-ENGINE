use std::path::Component;

use super::*;

pub fn file_size_label(path: &Path) -> String {
    fs::metadata(path)
        .map(|m| format!("{} bytes", m.len()))
        .unwrap_or_else(|_| "tamaño desconocido".to_string())
}

pub fn log_load_manifest_summary(project: &ProjectSaveData, extract_dir: &Path) {
    let model_count = project
        .resources
        .as_ref()
        .map(|r| r.models.len())
        .unwrap_or(0);
    log::info!(
        "[load-pack] {} {} | {} modelos, {} escenas, {} entidades",
        project.r#type,
        project.gameStyle,
        model_count,
        project.scenes.len(),
        project.entities.len()
    );
    if let Some(resources) = &project.resources {
        for res in &resources.models {
            let disk = resolve_manifest_asset_path(&res.asset, extract_dir, &res.id);
            if disk.is_file() {
                log::info!(
                    "[load-pack]   «{}» {} ({})",
                    res.name,
                    res.id,
                    file_size_label(&disk)
                );
            } else {
                log::error!(
                    "[load-pack]   «{}» {} .raiasset FALTANTE: {}",
                    res.name,
                    res.id,
                    disk.display()
                );
            }
        }
    }
}

pub fn load_project_from_extract_dir(extract_path: &str) -> Result<ProjectSaveData, String> {
    let extract_dir = Path::new(extract_path);
    if extract_dir.is_file() {
        return Err(
            "se esperaba directorio extraído, no archivo .save (Electron ya descomprimió)"
                .to_string(),
        );
    }
    if !extract_dir.is_dir() {
        return Err("directorio de proyecto no encontrado".to_string());
    }

    let manifest_path = extract_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Err("manifest.json no encontrado en directorio extraído".to_string());
    }

    let raw = fs::read(&manifest_path).map_err(|e| e.to_string())?;
    let manifest: serde_json::Value = rai_engine_core::save_format::decode_value(&raw)?;
    parse_project_manifest(manifest)
}

/// Rejects a manifest this engine would not be able to open.
pub fn validate_manifest(manifest: &serde_json::Value) -> Result<(), String> {
    parse_project_manifest(manifest.clone()).map(|_| ())
}

fn parse_project_manifest(manifest: serde_json::Value) -> Result<ProjectSaveData, String> {
    crate::i18n::validate_project_manifest(&manifest)?;
    let project: ProjectSaveData = serde_json::from_value(manifest).map_err(|e| e.to_string())?;
    if project.r#type.is_empty() || project.gameStyle.is_empty() {
        return Err("manifest.json inválido (falta type o gameStyle)".to_string());
    }

    Ok(project)
}

/// Nombre del manifiesto de build junto al ejecutable (formato en
/// `docs/yaml/build/Game_Build.yaml`).
const BUILD_MANIFEST_ENTRY: &str = "build.json";
/// Única versión de formato de build que este binario sabe abrir.
const BUILD_FORMAT_VERSION: u64 = 1;
/// Subcarpeta del payload cuando el manifiesto no la declara.
const BUILD_PAYLOAD_DEFAULT: &str = "game";

/// Si `candidate` es la raíz de un build (o el propio `build.json`), devuelve
/// la carpeta del payload ya validada; si no, `None` y la ruta sigue tal cual.
pub fn resolve_build_payload_dir(candidate: &Path, expected_engine: &str) -> Option<PathBuf> {
    let build_root = if candidate.is_file() {
        if candidate.file_name()?.to_str()? != BUILD_MANIFEST_ENTRY {
            return None;
        }
        candidate.parent()?.to_path_buf()
    } else {
        candidate.to_path_buf()
    };
    let manifest_path = build_root.join(BUILD_MANIFEST_ENTRY);
    if !manifest_path.is_file() {
        return None;
    }
    let reject = |reason: &str| {
        log::warn!(
            "[build] manifiesto de build ignorado en {}: {reason}",
            manifest_path.display()
        );
        None
    };
    let raw = match fs::read(&manifest_path) {
        Ok(raw) => raw,
        Err(_) => return reject("no se pudo leer"),
    };
    let document: serde_json::Value = match serde_json::from_slice(&raw) {
        Ok(document) => document,
        Err(_) => return reject("no es JSON válido"),
    };
    if document
        .get("formatVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(BUILD_FORMAT_VERSION)
    {
        return reject("formatVersion no soportada");
    }
    if document.get("engine").and_then(serde_json::Value::as_str) != Some(expected_engine) {
        return reject("el motor del build no coincide con este binario");
    }
    let payload = document
        .get("payload")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(BUILD_PAYLOAD_DEFAULT);
    if !is_safe_build_payload(payload) {
        return reject("payload no es una ruta relativa segura");
    }
    let payload_dir = build_root.join(payload);
    if payload_dir.join("manifest.json").is_file() {
        Some(payload_dir)
    } else {
        reject("falta manifest.json en el payload")
    }
}

/// El payload declarado debe quedarse dentro de la raíz de build: nada de
/// rutas absolutas, prefijos de unidad ni componentes `..`.
fn is_safe_build_payload(payload: &str) -> bool {
    !payload.trim().is_empty()
        && Path::new(payload)
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// Raíz de proyecto efectiva: desenvuelve el build si lo hay; si no, la ruta
/// tal cual (directorio extraído suelto, como hasta ahora).
pub fn resolve_project_root(path: &str, expected_engine: &str) -> PathBuf {
    let candidate = PathBuf::from(path);
    resolve_build_payload_dir(&candidate, expected_engine).unwrap_or(candidate)
}

/// Raíz de build buscada al arrancar: `RAI_BUILD_DIR` (lo fija `--build-dir`)
/// o la carpeta del ejecutable. Solo devuelve raíz si el payload valida.
pub fn built_game_root(expected_engine: &str) -> Option<PathBuf> {
    let candidate = match rai_engine_core::startup_config::build_dir() {
        Some(value) => value,
        None => std::env::current_exe().ok()?.parent()?.to_path_buf(),
    };
    resolve_build_payload_dir(&candidate, expected_engine)?;
    let root = if candidate.is_file() {
        candidate.parent()?.to_path_buf()
    } else {
        candidate
    };
    Some(root)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{load_project_from_extract_dir, resolve_build_payload_dir, resolve_project_root};

    fn manifest_dir(tag: &str, manifest: Value) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("rai-load-3d-{tag}-{}-{nonce}", std::process::id()));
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
            std::env::temp_dir().join(format!("rai-build-3d-{tag}-{}-{nonce}", std::process::id()));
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
            json!({ "formatVersion": 1, "engine": "3D", "payload": "game" }),
            true,
        );
        assert_eq!(
            resolve_build_payload_dir(&dir, "3D"),
            Some(dir.join("game")),
            "la raíz de build debe desembalar a su payload"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn build_root_rejects_wrong_engine_traversal_and_missing_payload() {
        let wrong_engine = build_root_dir(
            "engine",
            json!({ "formatVersion": 1, "engine": "2D", "payload": "game" }),
            true,
        );
        assert_eq!(resolve_build_payload_dir(&wrong_engine, "3D"), None);

        let traversal = build_root_dir(
            "traversal",
            json!({ "formatVersion": 1, "engine": "3D", "payload": "../fuera" }),
            true,
        );
        assert_eq!(resolve_build_payload_dir(&traversal, "3D"), None);

        let missing = build_root_dir(
            "missing",
            json!({ "formatVersion": 1, "engine": "3D", "payload": "game" }),
            false,
        );
        assert_eq!(resolve_build_payload_dir(&missing, "3D"), None);

        for dir in [wrong_engine, traversal, missing] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn plain_extract_dir_passes_through_unchanged() {
        let dir = manifest_dir(
            "plain",
            json!({
                "type": "3D",
                "gameStyle": "third-person",
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        );
        assert_eq!(resolve_project_root(&dir.to_string_lossy(), "3D"), dir);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_loader_opens_scenes_saved_without_world() {
        // Shape written by editors before every scene was exported in full.
        let dir = manifest_dir(
            "no-world",
            json!({
                "type": "3D",
                "gameStyle": "third-person",
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" },
                "scenes": [{ "id": 1, "name": "Scene-01", "entities": [], "models": [] }]
            }),
        );
        let project = load_project_from_extract_dir(&dir.to_string_lossy())
            .expect("a scene without world must open");
        assert!(project.scenes[0].world.worldWidth > 0.0);
        assert!(project.scenes[0].world.gridCellSize > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_loader_rejects_the_legacy_json_manifest() {
        let dir = manifest_dir(
            "legacy",
            json!({
                "type": "3D",
                "gameStyle": "third-person",
                "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
            }),
        );
        std::fs::write(dir.join("manifest.json"), b"{\"type\":\"3D\"}")
            .expect("write legacy json manifest");
        let error = load_project_from_extract_dir(&dir.to_string_lossy())
            .expect_err("el manifiesto JSON anterior debe rechazarse");
        assert!(error.contains("JSON anterior"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn project_loader_rejects_legacy_or_missing_i18n_manifests() {
        let valid = manifest_dir(
            "valid",
            json!({
                "type": "3D",
                "gameStyle": "third-person",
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
                    "type": "3D",
                    "gameStyle": "third-person",
                    "version": 1,
                    "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
                }),
            ),
            (
                "language",
                json!({
                    "type": "3D",
                    "gameStyle": "third-person",
                    "language": "es",
                    "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
                }),
            ),
            (
                "missing",
                json!({ "type": "3D", "gameStyle": "third-person" }),
            ),
            (
                "null",
                json!({ "type": "3D", "gameStyle": "third-person", "i18n": null }),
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
}
