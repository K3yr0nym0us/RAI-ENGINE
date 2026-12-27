//! Apertura de proyectos en Rust: lee el contenedor `.raisave` y decide el
//! tipo de proyecto.
//!
//! El launcher solo entrega la ruta del archivo. Todo lo demás (leer el
//! índice del contenedor, extraer, leer `manifest.json` y elegir 2D/3D)
//! ocurre aquí, en el editor.
//!
//! Política legacy: un `.save` anterior es un ZIP plano. Se detecta por su
//! firma `PK` y se importa una sola vez (se extrae igual que antes); al
//! volver a guardar, el proyecto queda como `.raisave`. Cualquier otro
//! archivo se rechaza con un error que distingue el fallo de contenedor
//! (`RAIS`) del fallo del manifiesto (`RAISAVE`, en `save_format`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use rai_engine_core::i18n::I18nConfig;
use rai_engine_core::save_container::{CONTAINER_MAGIC, ContainerReader, MANIFEST_ENTRY};

use crate::editor::context::{GameStyle, ProjectType};

/// Evita colisiones cuando varias aperturas caen en el mismo tick del reloj
/// (la resolución de `SystemTime` en Windows puede ser demasiado gruesa).
static EXTRACT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Resultado de abrir un proyecto (`.raisave` o `.save` legacy importado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedSave {
    /// Carpeta temporal con `manifest.json` + assets extraídos.
    pub extract_dir: PathBuf,
    pub project_type: ProjectType,
    pub game_style: Option<GameStyle>,
}

fn peek_magic(save_path: &Path) -> Result<[u8; 4], String> {
    let mut file = std::fs::File::open(save_path)
        .map_err(|error| format!("No se pudo abrir '{}': {error}", save_path.display()))?;
    let mut magic = [0u8; 4];
    // `read_exact` so a short read on a valid container is never misreported
    // as a foreign file; only a genuinely shorter-than-4-bytes file (EOF)
    // falls through as zero-padded and is classified as foreign below.
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(magic),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok([0u8; 4]),
        Err(error) => Err(format!(
            "No se pudo leer '{}': {error}",
            save_path.display()
        )),
    }
}

/// Creates an empty temporary project directory owned by this process. An
/// opened save is extracted into one; a new project uses one as the home of
/// its imported assets until they are packed by a save. The name carries the
/// pid, so [`sweep_orphan_extract_dirs`] reclaims it after a crash.
pub(crate) fn extract_dir() -> Result<PathBuf, String> {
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
    Ok(dir)
}

fn finish_open(dir: PathBuf, manifest: &Value) -> Result<OpenedSave, String> {
    let cleanup = |error: String| {
        let _ = std::fs::remove_dir_all(&dir);
        error
    };
    if let Err(error) = validate_i18n_manifest(manifest) {
        return Err(cleanup(error));
    }
    let project_type = manifest
        .get("type")
        .and_then(Value::as_str)
        .and_then(ProjectType::parse)
        .ok_or_else(|| cleanup("El manifest no tiene un 'type' válido (2D o 3D)".to_string()))?;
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

fn decode_manifest(raw: &[u8]) -> Result<Value, String> {
    rai_engine_core::save_format::decode_value(raw)
}

/// Extrae `save_path` a un directorio temporal y lee `type` / `gameStyle`
/// del `manifest.json` para decidir con qué motor arranca el editor.
///
/// `.raisave` (magic `RAIS`) se lee por índice: el manifiesto se obtiene sin
/// inflar el resto del proyecto y luego se extraen todas las entradas.
/// Un `.save` ZIP anterior se importa tal cual (una sola vez).
pub fn open_save(save_path: &Path) -> Result<OpenedSave, String> {
    let magic = peek_magic(save_path)?;
    if &magic == CONTAINER_MAGIC {
        open_container(save_path)
    } else if &magic[..2] == b"PK" {
        open_legacy_zip(save_path)
    } else {
        Err(format!(
            "'{}' no es un contenedor .raisave válido ni un .save ZIP anterior \
             (falta la cabecera RAIS)",
            save_path.display()
        ))
    }
}

fn open_container(save_path: &Path) -> Result<OpenedSave, String> {
    let file = std::fs::File::open(save_path)
        .map_err(|error| format!("No se pudo abrir '{}': {error}", save_path.display()))?;
    let mut container = ContainerReader::open(file)?;
    if container.entry(MANIFEST_ENTRY).is_none() {
        return Err("El .raisave no contiene manifest.json".to_string());
    }
    // Selective read: the manifest comes from the index alone.
    let raw = container.read_entry(MANIFEST_ENTRY)?;
    let manifest = decode_manifest(&raw)?;
    let dir = extract_dir()?;
    if let Err(error) = container.extract_to(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(error);
    }
    finish_open(dir, &manifest)
}

/// Importador de una sola vez para proyectos legacy: un `.save` es un ZIP
/// con `manifest.json` en la raíz. Se extrae igual que antes; el próximo
/// guardado ya escribe el contenedor `.raisave`.
fn open_legacy_zip(save_path: &Path) -> Result<OpenedSave, String> {
    let file = std::fs::File::open(save_path)
        .map_err(|error| format!("No se pudo abrir '{}': {error}", save_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        format!(
            "'{}' no es un .save ZIP válido ni un .raisave: {error}",
            save_path.display()
        )
    })?;

    let dir = extract_dir()?;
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
    let manifest = match decode_manifest(&raw) {
        Ok(value) => value,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(error);
        }
    };
    finish_open(dir, &manifest)
}

/// Prefijos de directorios temporales que el propio editor crea con su pid:
/// extracts de apertura (`rai-save-open-<pid>-<nanos>-<seq>`) y staging de
/// guardado (`rai-save-write-<pid>-<nanos>`).
const EXTRACT_DIR_PREFIXES: [&str; 2] = ["rai-save-open-", "rai-save-write-"];

/// Pid del editor que creó un extract temporal, según su nombre.
///
/// Estricto a propósito: tras el prefijo debe venir el pid numérico y al menos
/// un segmento numérico más (nanos/seq). Nombres de prueba como
/// `rai-save-open-test-<pid>` no parsean y jamás se tocan. Pid `0` no es un
/// proceso válido: tampoco parsea.
fn extract_dir_pid(name: &str) -> Option<u32> {
    let rest = EXTRACT_DIR_PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))?;
    let mut segments = rest.split('-');
    let pid: u32 = segments.next()?.parse().ok()?;
    if pid == 0 {
        return None;
    }
    let mut any_rest = false;
    for segment in segments {
        if segment.is_empty() || segment.parse::<u64>().is_err() {
            return None;
        }
        any_rest = true;
    }
    any_rest.then_some(pid)
}

/// `true` si el nombre es el extract de otro proceso ya muerto. El propio pid
/// nunca es huérfano, aunque el predicado diga otra cosa.
fn is_orphan_extract_dir(name: &str, own_pid: u32, is_alive: &dyn Fn(u32) -> bool) -> bool {
    match extract_dir_pid(name) {
        Some(pid) => pid != own_pid && !is_alive(pid),
        None => false,
    }
}

/// Barrido de arranque: borra los extracts temporales de sesiones anteriores
/// que murieron sin cerrar (crash o salida abrupta). Solo directorios cuyo
/// pid ya no vive; best-effort, cualquier error se ignora.
pub fn sweep_orphan_extract_dirs(temp_dir: &Path) {
    let own_pid = std::process::id();
    let Ok(entries) = std::fs::read_dir(temp_dir) else {
        return;
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let orphan = is_orphan_extract_dir(
            &name,
            own_pid,
            &crate::editor::plugin_runtime::process_alive,
        ) && std::fs::remove_dir_all(&path).is_ok();
        if orphan {
            removed += 1;
        }
    }
    if removed > 0 {
        log::debug!("[editor] barrido de arranque: {removed} extracts huérfanos borrados");
    }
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

    fn write_container_save(
        dir: &Path,
        name: &str,
        manifest: &serde_json::Value,
        extra: &[(&str, &[u8])],
    ) -> PathBuf {
        use rai_engine_core::save_container::{EntryKind, write_container};
        let manifest_bytes =
            rai_engine_core::save_format::encode(manifest).expect("manifest codificado");
        let mut entries = vec![rai_engine_core::save_container::EntryInput::bytes(
            MANIFEST_ENTRY,
            EntryKind::Manifest,
            &manifest_bytes,
        )];
        for (entry_name, data) in extra {
            entries.push(rai_engine_core::save_container::EntryInput::bytes(
                entry_name,
                EntryKind::Asset,
                data,
            ));
        }
        let path = dir.join(name);
        let mut out = Vec::new();
        write_container(&mut out, &entries).expect("escribir contenedor de prueba");
        std::fs::write(&path, &out).expect("crear .raisave de prueba");
        path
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
    fn opens_a_raisave_container_and_extracts_entries() {
        let base =
            std::env::temp_dir().join(format!("rai-save-open-container-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let manifest = serde_json::json!({"type":"3D","gameStyle":"first-person","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","catalogPaths":[]}});
        let save = write_container_save(
            &base,
            "project.raisave",
            &manifest,
            &[("sounds/hit.wav", b"RIFFdata")],
        );
        let opened = open_save(&save).expect("abrir .raisave de prueba");
        assert_eq!(opened.project_type, ProjectType::ThreeD);
        assert_eq!(opened.game_style, Some(GameStyle::FirstPerson));
        assert!(opened.extract_dir.join("manifest.json").is_file());
        assert_eq!(
            std::fs::read(opened.extract_dir.join("sounds").join("hit.wav")).unwrap(),
            b"RIFFdata"
        );
        let _ = std::fs::remove_dir_all(&opened.extract_dir);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_a_foreign_file_with_a_container_error() {
        let base =
            std::env::temp_dir().join(format!("rai-save-open-foreign-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let path = base.join("notes.raisave");
        std::fs::write(&path, b"this is not a project at all").unwrap();
        let error = open_save(&path).expect_err("un archivo ajeno debe fallar");
        assert!(error.contains("contenedor .raisave"), "{error}");
        assert!(error.contains("RAIS"), "{error}");
        assert!(!error.contains("RAISAVE"), "{error}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_a_container_without_manifest() {
        use rai_engine_core::save_container::{EntryKind, write_container};
        let base =
            std::env::temp_dir().join(format!("rai-save-open-nomanifest-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let path = base.join("empty.raisave");
        let entries = [rai_engine_core::save_container::EntryInput::bytes(
            "sounds/hit.wav",
            EntryKind::Asset,
            b"RIFF",
        )];
        let mut out = Vec::new();
        write_container(&mut out, &entries).unwrap();
        std::fs::write(&path, &out).unwrap();
        let error = open_save(&path).expect_err("sin manifest debe fallar");
        assert!(error.contains("manifest.json"), "{error}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_an_unknown_container_version() {
        let base =
            std::env::temp_dir().join(format!("rai-save-open-version-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("crear directorio de prueba");
        let manifest = serde_json::json!({"type":"2D","gameStyle":"top-down","i18n":{"defaultLanguage":"en","fallbackLanguage":"en","catalogPaths":[]}});
        let save = write_container_save(&base, "future.raisave", &manifest, &[]);
        let mut bytes = std::fs::read(&save).unwrap();
        bytes[4..6].copy_from_slice(
            &(rai_engine_core::save_container::CONTAINER_FORMAT_VERSION + 1).to_le_bytes(),
        );
        std::fs::write(&save, &bytes).unwrap();
        let error = open_save(&save).expect_err("versión futura debe fallar");
        assert!(error.contains("versión de contenedor .raisave"), "{error}");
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

    #[test]
    fn extract_dir_names_carry_the_owning_pid() {
        // Formatos reales de `extract_dir()` y del staging de guardado.
        assert_eq!(extract_dir_pid("rai-save-open-1234-999999-0"), Some(1234));
        assert_eq!(extract_dir_pid("rai-save-write-4321-999999"), Some(4321));
        // Nombres ajenos o de prueba (p. ej. los de estos mismos tests) no
        // parsean: el barrido jamás los toca.
        for name in [
            "rai-save-open-test-1234",
            "rai-save-open-i18n-1234-999",
            "rai-save-open-legacy-1234-999",
            "rai-save-open-1234",
            "rai-save-open-abc-999",
            "rai-save-open-1234-abc",
            "rai-save-open--999",
            "rai-save-open-0-999-0",
            "otro-directorio-1234-999",
            "rai-save-open-",
            "",
        ] {
            assert_eq!(extract_dir_pid(name), None, "{name} no debe parsear");
        }
    }

    #[test]
    fn only_extracts_from_dead_other_processes_are_orphans() {
        let own = 4242;
        // Proceso vivo: nunca huérfano.
        assert!(!is_orphan_extract_dir(
            "rai-save-open-1111-1-0",
            own,
            &|_| true
        ));
        // Proceso muerto ajeno: huérfano.
        assert!(is_orphan_extract_dir(
            "rai-save-open-1111-1-0",
            own,
            &|_| false
        ));
        assert!(is_orphan_extract_dir("rai-save-write-1111-1", own, &|_| {
            false
        }));
        // El propio pid nunca, aunque el predicado diga muerto.
        assert!(!is_orphan_extract_dir(
            "rai-save-open-4242-1-0",
            own,
            &|_| false
        ));
        // Nombre que no parsea: nunca.
        assert!(!is_orphan_extract_dir(
            "rai-save-open-test-1111",
            own,
            &|_| false
        ));
    }
}
