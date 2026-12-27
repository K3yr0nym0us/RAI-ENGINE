use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::PackReport;
use super::assets::unique_name;

pub(super) fn copy_catalogs(
    catalog_paths: &[PathBuf],
    extract_dir: Option<&Path>,
    staging: &Path,
    report: &mut PackReport,
) -> Result<Vec<String>, String> {
    let mut relative_paths = Vec::with_capacity(catalog_paths.len());
    if catalog_paths.is_empty() {
        return Ok(relative_paths);
    }

    let destination_dir = staging.join("i18n");
    fs::create_dir_all(&destination_dir)
        .map_err(|error| format!("no se pudo crear {}: {error}", destination_dir.display()))?;
    let mut used_names = HashMap::new();

    for path in catalog_paths {
        let source = catalog_source(path, extract_dir)?;
        if !source.is_file() {
            return Err(format!("catálogo no encontrado: {}", source.display()));
        }
        let base_name = safe_catalog_name(path)?;
        let key = format!("i18n/{base_name}");
        let count = used_names.entry(key).or_insert(0);
        let destination_name = if *count == 0 {
            base_name.clone()
        } else {
            unique_name(&base_name, *count)
        };
        *count += 1;

        let destination = destination_dir.join(&destination_name);
        fs::copy(&source, &destination).map_err(|error| {
            format!(
                "no se pudo copiar el catálogo {} a {}: {error}",
                source.display(),
                destination.display()
            )
        })?;
        relative_paths.push(format!("i18n/{destination_name}"));
        report.packed_assets += 1;
    }

    Ok(relative_paths)
}

pub(super) fn catalog_source(path: &Path, extract_dir: Option<&Path>) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let Some(extract_dir) = extract_dir else {
        return Ok(path.to_path_buf());
    };

    let root = extract_dir
        .canonicalize()
        .map_err(|error| format!("no se pudo resolver {}: {error}", extract_dir.display()))?;
    let relative = path.to_string_lossy().replace('\\', "/");
    let source = root
        .join(relative)
        .canonicalize()
        .map_err(|error| format!("catálogo no encontrado: {}: {error}", path.display()))?;
    if !source.starts_with(&root) {
        return Err(format!(
            "la ruta del catálogo sale del proyecto: {}",
            path.display()
        ));
    }
    Ok(source)
}

pub(super) fn safe_catalog_name(path: &Path) -> Result<String, String> {
    let fallback = path
        .to_string_lossy()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_string();
    let raw = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&fallback);
    let mut name: String = raw
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    name = name.trim_end_matches([' ', '.']).to_string();
    if name.is_empty() {
        return Err(format!("nombre de catálogo inválido: {}", path.display()));
    }

    let stem = name.split('.').next().unwrap_or(&name).to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        name.insert(0, '_');
    }
    Ok(name)
}

pub(super) fn rewrite_catalog_paths(manifest: &mut Value, relative_paths: Vec<String>) {
    if let Some(i18n) = manifest.get_mut("i18n").and_then(Value::as_object_mut) {
        i18n.insert(
            "catalogPaths".into(),
            Value::Array(relative_paths.into_iter().map(Value::String).collect()),
        );
    }
}
