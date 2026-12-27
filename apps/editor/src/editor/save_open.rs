//! Apertura de proyectos (carpetas, ver `rai_engine_core::project_folder`) en
//! un directorio temporal de sesión, que es lo que montan los motores.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rai_engine_core::i18n::I18nConfig;
use rai_engine_core::project_folder;
use serde_json::Value;

use crate::editor::context::{GameStyle, ProjectType};

static EXTRACT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Resultado de abrir un proyecto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedProject {
    /// Carpeta del proyecto.
    pub root: PathBuf,
    /// Carpeta temporal con `manifest.json` + assets.
    pub extract_dir: PathBuf,
    pub project_type: ProjectType,
    pub game_style: Option<GameStyle>,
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

/// Abre el proyecto en `path` (su carpeta o su `project.rai.json`).
pub fn open_project(path: &Path) -> Result<OpenedProject, String> {
    let root = project_folder::project_root(path)
        .ok_or_else(|| format!("'{}' no es una carpeta de proyecto RAI", path.display()))?;
    let dir = extract_dir()?;
    let opened = project_folder::read_project(&root, &dir).and_then(|manifest| {
        validate_i18n_manifest(&manifest)?;
        let project_type = manifest
            .get("type")
            .and_then(Value::as_str)
            .and_then(ProjectType::parse)
            .ok_or_else(|| "El proyecto no tiene un 'type' válido (2D o 3D)".to_string())?;
        let game_style = manifest
            .get("gameStyle")
            .and_then(Value::as_str)
            .and_then(GameStyle::parse);
        Ok((project_type, game_style))
    });
    match opened {
        Ok((project_type, game_style)) => Ok(OpenedProject {
            root,
            extract_dir: dir,
            project_type,
            game_style,
        }),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(error)
        }
    }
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
    let Some(config) = manifest.get("i18n") else {
        return Err("El proyecto no contiene 'i18n'".to_string());
    };
    serde_json::from_value::<I18nConfig>(config.clone())
        .map(|_| ())
        .map_err(|error| format!("Configuración 'i18n' inválida: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_what_is_not_a_project_folder() {
        for path in ["C:/no-existe/rai-test", "Cargo.toml"] {
            let error = open_project(Path::new(path)).expect_err("no es un proyecto");
            assert!(error.contains("carpeta de proyecto"), "{error}");
        }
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
