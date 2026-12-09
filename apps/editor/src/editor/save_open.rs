//! Apertura de `.save` en Rust: extrae el ZIP y decide el tipo de proyecto.
//!
//! El launcher solo entrega la ruta del archivo. Todo lo demás (descomprimir,
//! leer `manifest.json` y elegir 2D/3D) ocurre aquí, en el editor.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use rai_engine_core::i18n::I18nConfig;

use crate::editor::context::{GameStyle, ProjectType};

/// Evita colisiones cuando varias aperturas caen en el mismo tick del reloj
/// (la resolución de `SystemTime` en Windows puede ser demasiado gruesa).
static EXTRACT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Resultado de abrir un `.save`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedSave {
    /// Carpeta temporal con `manifest.json` + assets extraídos.
    pub extract_dir: PathBuf,
    pub project_type: ProjectType,
    pub game_style: Option<GameStyle>,
}

/// Extrae `save_path` a un directorio temporal y lee `type` / `gameStyle`
/// del `manifest.json` para decidir con qué motor arranca el editor.
pub fn open_save(save_path: &Path) -> Result<OpenedSave, String> {
    let file = std::fs::File::open(save_path)
        .map_err(|error| format!("No se pudo abrir '{}': {error}", save_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("'{}' no es un .save válido: {error}", save_path.display()))?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let sequence = EXTRACT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "rai-save-open-{}-{nanos}-{sequence}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("No se pudo crear el directorio temporal: {error}"))?;

    if let Err(error) = archive.extract(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("No se pudo extraer el .save: {error}"));
    }

    let manifest_path = dir.join("manifest.json");
    let raw = match std::fs::read(&manifest_path) {
        Ok(raw) => raw,
        Err(_) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("El .save no contiene manifest.json".to_string());
        }
    };
    let manifest: Value = match rai_engine_core::save_format::decode_value(&raw) {
        Ok(value) => value,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(error);
        }
    };

    if let Err(error) = validate_i18n_manifest(&manifest) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(error);
    }

    let project_type = manifest
        .get("type")
        .and_then(Value::as_str)
        .and_then(ProjectType::parse)
        .ok_or_else(|| {
            let _ = std::fs::remove_dir_all(&dir);
            "El manifest no tiene un 'type' válido (2D o 3D)".to_string()
        })?;
    let game_style = manifest
        .get("gameStyle")
        .and_then(Value::as_str)
        .and_then(GameStyle::parse);

    Ok(OpenedSave {
        extract_dir: dir,
        project_type,
        game_style,
    })
}

fn validate_i18n_manifest(manifest: &Value) -> Result<(), String> {
    if manifest.get("version").is_some() || manifest.get("language").is_some() {
        return Err(
            "El .save usa un manifiesto legacy con 'version' o 'language' y no es compatible"
                .to_string(),
        );
    }
    let Some(config) = manifest.get("i18n") else {
        return Err(
            "El manifest no contiene 'i18n'; este .save legacy no es compatible".to_string(),
        );
    };
    serde_json::from_value::<I18nConfig>(config.clone())
        .map(|_| ())
        .map_err(|error| format!("El manifest contiene una configuración 'i18n' inválida: {error}"))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn write_save(dir: &Path, name: &str, manifest: &serde_json::Value) -> PathBuf {
        let bytes = rai_engine_core::save_format::encode(manifest).expect("manifest codificado");
        write_raw_save(dir, name, &bytes)
    }

    fn write_raw_save(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        let file = std::fs::File::create(&path).expect("crear .save de prueba");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("manifest.json", options)
            .expect("escribir manifest en el ZIP");
        zip.write_all(bytes)
            .expect("escribir contenido del manifest");
        zip.finish().expect("cerrar el ZIP");
        path
    }

    #[test]
    fn rejects_a_missing_save_file() {
        let error = open_save(Path::new("C:/no-existe/rai-test.save"))
            .expect_err("un archivo ausente debe fallar");
        assert!(error.contains("No se pudo abrir"));
    }

    #[test]
    fn extracts_and_decides_project_type_from_manifest() {
        let base = std::env::temp_dir().join(format!("rai-save-open-test-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");

        for (name, manifest, expected, style) in [
            (
                "two_d.save",
                serde_json::json!({"type":"2D","gameStyle":"top-down","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","catalogPaths":[]}}),
                ProjectType::TwoD,
                Some(GameStyle::TopDown),
            ),
            (
                "three_d.save",
                serde_json::json!({"type":"3D","gameStyle":"first-person","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","catalogPaths":[]}}),
                ProjectType::ThreeD,
                Some(GameStyle::FirstPerson),
            ),
        ] {
            let save = write_save(&base, name, &manifest);
            let opened = open_save(&save).expect("abrir .save de prueba");
            assert_eq!(opened.project_type, expected);
            assert_eq!(opened.game_style, style);
            assert!(opened.extract_dir.join("manifest.json").is_file());
            let _ = std::fs::remove_dir_all(&opened.extract_dir);
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_legacy_or_invalid_i18n_saves() {
        let base = std::env::temp_dir().join(format!(
            "rai-save-open-i18n-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");

        for (name, manifest, expected) in [
            (
                "missing-i18n.save",
                serde_json::json!({"type":"2D","gameStyle":"top-down"}),
                "i18n",
            ),
            (
                "legacy-version.save",
                serde_json::json!({"type":"2D","version":1,"i18n":{"defaultLanguage":"en","fallbackLanguage":"en"}}),
                "legacy",
            ),
            (
                "legacy-language.save",
                serde_json::json!({"type":"2D","language":"es","i18n":{"defaultLanguage":"es","fallbackLanguage":"en"}}),
                "legacy",
            ),
            (
                "unknown-i18n-field.save",
                serde_json::json!({"type":"2D","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","fallbackLangauge":"en"}}),
                "i18n",
            ),
        ] {
            let save = write_save(&base, name, &manifest);
            let error = open_save(&save).expect_err("manifiesto incompatible");
            assert!(error.contains(expected), "{error}");
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_a_save_written_before_the_serde_format() {
        let base = std::env::temp_dir().join(format!(
            "rai-save-open-legacy-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let legacy = br#"{"type":"2D","gameStyle":"top-down","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","catalogPaths":[]}}"#;
        let save = write_raw_save(&base, "legacy.save", legacy);
        let error = open_save(&save).expect_err("un .save anterior al cambio debe fallar");
        assert!(error.contains("JSON anterior"), "{error}");
        assert!(error.contains("no es compatible"), "{error}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_a_save_without_manifest() {
        let base = std::env::temp_dir().join(format!("rai-save-open-bad-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let path = base.join("empty.save");
        let zip = zip::ZipWriter::new(std::fs::File::create(&path).expect("crear ZIP"));
        zip.finish().expect("cerrar ZIP vacío");

        let error = open_save(&path).expect_err("sin manifest debe fallar");
        assert!(error.contains("manifest.json"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
