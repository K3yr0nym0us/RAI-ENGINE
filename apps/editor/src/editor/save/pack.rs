//! Empaquetado del proyecto en Rust.
//!
//! Reúne en un directorio los assets referenciados por el manifiesto, reescribe
//! las rutas absolutas a relativas y añade el manifiesto. Ese directorio es el
//! payload de un build, o el origen de la carpeta del proyecto
//! (`rai_engine_core::project_folder`).
mod assets;
mod catalogs;
mod models;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use rai_engine_core::i18n::I18nConfig;
use rai_engine_core::project_folder::write_project;
use serde_json::Value;

use self::assets::{pack_into_staging, pack_into_staging_with_prune};
use self::catalogs::{copy_catalogs, rewrite_catalog_paths};
use self::models::copy_raiasset_models;

/// Tiers de textura faltantes para un modelo en un build de juego.
pub fn missing_required_texture_tiers_for_model(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
) -> Vec<u32> {
    models::missing_required_texture_tiers(extract_dir, model_id, rel)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackReport {
    pub files: usize,
    pub bytes: u64,
    pub packed_assets: usize,
    pub packed_scripts: usize,
}

/// Copia los assets a `destination`, reescribe el manifiesto y lo escribe allí.
pub fn pack_into_directory(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    destination: &Path,
) -> Result<PackReport, String> {
    pack_into_directory_with_prune(manifest, extract_dir, destination, true)
}

/// Build payload variant: never removes redundant tiers from the open project.
pub fn pack_into_directory_for_build(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    destination: &Path,
) -> Result<PackReport, String> {
    pack_into_directory_with_prune(manifest, extract_dir, destination, false)
}

fn pack_into_directory_with_prune(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    destination: &Path,
    prune_project_tiers: bool,
) -> Result<PackReport, String> {
    let i18n = validate_pack_manifest(manifest)?;
    fs::create_dir_all(destination)
        .map_err(|err| format!("no se pudo crear {}: {err}", destination.display()))?;
    let mut report = if prune_project_tiers {
        pack_into_staging(manifest, extract_dir, destination)?
    } else {
        pack_into_staging_with_prune(manifest, extract_dir, destination, false)?
    };
    let relative_catalogs =
        copy_catalogs(&i18n.catalog_paths, extract_dir, destination, &mut report)?;
    rewrite_catalog_paths(manifest, relative_catalogs);
    copy_raiasset_models(manifest, extract_dir, destination)?;
    write_manifest(manifest, destination)?;
    Ok(report)
}

/// Empaqueta en un staging temporal y actualiza la carpeta del proyecto.
pub fn pack_and_write_project(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    project_dir: &Path,
) -> Result<PackReport, String> {
    let staging = create_staging_dir()?;
    let result = (|| {
        let mut report = pack_into_directory(manifest, extract_dir, &staging)?;
        let written = write_project(&staging, project_dir, extract_dir)?;
        report.files = written.files;
        report.bytes = written.bytes;
        if let Some(session) = extract_dir {
            update_session(&staging, session)?;
        }
        Ok(report)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}
/// The engine rebuilds its scene baselines from the session directory, so it
/// has to hold what was just saved: the manifest and any asset it now names.
fn update_session(staging: &Path, session: &Path) -> Result<(), String> {
    let entries = fs::read_dir(staging).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let source = entry.path();
        let target = session.join(entry.file_name());
        if source.is_dir() {
            fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            update_session(&source, &target)?;
        } else if entry.file_name() == "manifest.json" || !target.is_file() {
            fs::copy(&source, &target)
                .map_err(|error| format!("no se pudo actualizar {}: {error}", target.display()))?;
        }
    }
    Ok(())
}

pub(super) fn validate_pack_manifest(manifest: &Value) -> Result<I18nConfig, String> {
    let config = manifest
        .get("i18n")
        .ok_or_else(|| "El manifiesto no contiene 'i18n'".to_string())?;
    serde_json::from_value::<I18nConfig>(config.clone())
        .map_err(|error| format!("configuración i18n inválida: {error}"))
}

fn create_staging_dir() -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    let unique = format!(
        "rai-save-write-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    );
    let dir = base.join(unique);
    fs::create_dir_all(&dir).map_err(|err| format!("no se pudo crear staging: {err}"))?;
    Ok(dir)
}

fn write_manifest(manifest: &Value, staging: &Path) -> Result<(), String> {
    let path = staging.join("manifest.json");
    let bytes = rai_engine_core::save_format::encode(manifest)
        .map_err(|err| format!("manifest inválido: {err}"))?;
    fs::write(&path, bytes).map_err(|err| format!("no se pudo escribir manifest: {err}"))
}
