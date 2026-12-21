use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Artefactos escritos por esta sesión en la caché compartida (tiers horneados
/// y copias mejoradas). Al cerrar limpio se borran solo estos: nunca los de
/// otras sesiones ni los bundles empaquetados, que no se registran aquí.
static SESSION_ARTIFACTS: std::sync::LazyLock<std::sync::Mutex<HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

/// Registra un archivo recién escrito para borrarlo al cerrar la sesión.
pub fn track_session_artifact(path: &Path) {
    if let Ok(mut artifacts) = SESSION_ARTIFACTS.lock() {
        artifacts.insert(path.to_path_buf());
    }
}

/// Vacía el registro de la sesión y devuelve sus rutas.
pub fn drain_session_artifacts() -> Vec<PathBuf> {
    SESSION_ARTIFACTS
        .lock()
        .map(|mut artifacts| std::mem::take(&mut *artifacts).into_iter().collect())
        .unwrap_or_default()
}

/// Borra los artefactos registrados en esta sesión (best-effort: un archivo
/// bloqueado en Windows o ya ausente se salta en silencio).
pub fn cleanup_session_artifacts() {
    let artifacts = drain_session_artifacts();
    let mut removed = 0;
    for path in &artifacts {
        if std::fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    if !artifacts.is_empty() {
        log::debug!(
            "[cache] limpieza al cerrar: {removed}/{} artefactos de la sesión borrados",
            artifacts.len()
        );
    }
}
