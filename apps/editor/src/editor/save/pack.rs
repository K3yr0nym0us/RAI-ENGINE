//! Empaquetado del proyecto (`.raisave`) en Rust.
//!
//! Copia los assets referenciados por el manifiesto a un directorio temporal,
//! reescribe las rutas absolutas a relativas y escribe el contenedor binario
//! del core (`rai_engine_core::save_container`, magic `RAIS`), con el
//! manifiesto como una entrada más.

mod assets;
mod catalogs;
mod models;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use rai_engine_core::i18n::I18nConfig;
use rai_engine_core::save_container::{EntryKind, write_container_from_dir};
use serde_json::Value;

use self::assets::pack_into_staging;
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

/// Copia los assets a un staging temporal, reescribe el manifiesto y escribe el `.raisave`.
pub fn pack_and_write(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    save_path: &Path,
) -> Result<PackReport, String> {
    let i18n = validate_pack_manifest(manifest)?;
    let staging = create_staging_dir()?;
    let result = (|| {
        let mut report = pack_into_staging(manifest, extract_dir, &staging)?;
        let relative_catalogs =
            copy_catalogs(&i18n.catalog_paths, extract_dir, &staging, &mut report)?;
        rewrite_catalog_paths(manifest, relative_catalogs);
        copy_raiasset_models(manifest, extract_dir, &staging)?;
        write_manifest(manifest, &staging)?;
        write_container_file(&staging, save_path, &mut report)?;
        Ok(report)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

pub(super) fn validate_pack_manifest(manifest: &Value) -> Result<I18nConfig, String> {
    if manifest.get("version").is_some() || manifest.get("language").is_some() {
        return Err(
            "El manifiesto es legacy: contiene 'version' o 'language' y no es compatible"
                .to_string(),
        );
    }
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

fn write_container_file(
    staging: &Path,
    save_path: &Path,
    report: &mut PackReport,
) -> Result<(), String> {
    let container = write_container_from_dir(staging, save_path, classify_entry)?;
    report.files = container.entries;
    report.bytes = container.raw_bytes;
    Ok(())
}

/// Compression policy input: the container writer stores baked models and
/// tries LZ4 for everything else, based on the entry path.
fn classify_entry(name: &str) -> EntryKind {
    use rai_engine_core::save_container::MANIFEST_ENTRY;
    if name == MANIFEST_ENTRY {
        EntryKind::Manifest
    } else if name.starts_with("i18n/") {
        EntryKind::Catalog
    } else if name.starts_with("scripting/") {
        EntryKind::Script
    } else if name.ends_with(".raiasset") {
        EntryKind::Model
    } else {
        EntryKind::Asset
    }
}
