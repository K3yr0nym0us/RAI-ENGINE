use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::PackReport;

const AUDIO_EXTS: [&str; 6] = ["wav", "ogg", "mp3", "flac", "aac", "m4a"];
const FONT_EXTS: [&str; 2] = ["ttf", "otf"];
const HUD_IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const MODEL_SOURCE_EXTS: [&str; 3] = ["glb", "gltf", "fbx"];
const SCRIPT_FILE_PREFIX: &str = "@file:";

pub(super) fn pack_into_staging(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
) -> Result<PackReport, String> {
    let mut report = PackReport::default();
    let mut copied: HashMap<String, String> = HashMap::new();
    let mut used_names: HashMap<String, u32> = HashMap::new();

    walk_manifest_strings(manifest, &mut |text| {
        if let Some(rel) = copied.get(text) {
            *text = rel.clone();
            return;
        }
        if let Some(rel) = text.strip_prefix(SCRIPT_FILE_PREFIX) {
            copy_script_ref(rel, extract_dir, staging, &mut copied, text, &mut report)
                .unwrap_or_else(|err| log::warn!("[save] script omitido: {err}"));
            return;
        }
        if !Path::new(text.as_str()).is_absolute() || is_model_source(text) {
            return;
        }
        let source = PathBuf::from(text.as_str());
        if !source.is_file() {
            log::warn!("[save] referencia sin archivo en disco: {text}");
            return;
        }
        match copy_asset(&source, staging, &mut used_names) {
            Ok(rel) => {
                report.packed_assets += 1;
                copied.insert(text.clone(), rel.clone());
                *text = rel;
            }
            Err(err) => log::warn!("[save] no se pudo copiar {text}: {err}"),
        }
    });

    Ok(report)
}

pub(super) fn copy_asset(
    source: &Path,
    staging: &Path,
    used_names: &mut HashMap<String, u32>,
) -> Result<String, String> {
    let base_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("nombre inválido: {}", source.display()))?;
    let prefix = asset_prefix(source);
    let key = format!("{prefix}/{base_name}");
    let count = used_names.entry(key).or_insert(0);
    let dest_name = if *count == 0 {
        base_name.to_string()
    } else {
        unique_name(base_name, *count)
    };
    *count += 1;

    let dest_dir = staging.join(prefix);
    fs::create_dir_all(&dest_dir)
        .map_err(|err| format!("no se pudo crear {}: {err}", dest_dir.display()))?;
    fs::copy(source, dest_dir.join(&dest_name))
        .map_err(|err| format!("no se pudo copiar {}: {err}", source.display()))?;
    Ok(format!("{prefix}/{dest_name}"))
}

pub(super) fn unique_name(base_name: &str, count: u32) -> String {
    let path = Path::new(base_name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(base_name);
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(extension) => format!("{stem}_{count}.{extension}"),
        None => format!("{stem}_{count}"),
    }
}

pub(super) fn asset_prefix(source: &Path) -> &'static str {
    let extension = extension_of(source);
    if AUDIO_EXTS.contains(&extension.as_str()) {
        "sounds"
    } else if FONT_EXTS.contains(&extension.as_str()) {
        "fonts"
    } else if HUD_IMAGE_EXTS.contains(&extension.as_str()) {
        "hud-images"
    } else {
        "assets"
    }
}

pub(super) fn copy_script_ref(
    rel: &str,
    extract_dir: Option<&Path>,
    staging: &Path,
    copied: &mut HashMap<String, String>,
    original: &str,
    report: &mut PackReport,
) -> Result<(), String> {
    let dest = staging.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    if copied.contains_key(original) || dest.is_file() {
        return Ok(());
    }
    let Some(extract_dir) = extract_dir else {
        return Err(format!("sin extract dir para copiar {rel}"));
    };
    let source = extract_dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    if !source.is_file() {
        return Err(format!("script no encontrado: {}", source.display()));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("no se pudo crear {parent:?}: {err}"))?;
    }
    fs::copy(&source, &dest)
        .map_err(|err| format!("no se pudo copiar {}: {err}", source.display()))?;
    copied.insert(original.to_string(), original.to_string());
    report.packed_scripts += 1;
    Ok(())
}

/// Recorre todas las cadenas de un JSON y permite reescribirlas.
pub(super) fn walk_strings(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
    match value {
        Value::String(text) => visit(text),
        Value::Array(items) => {
            for item in items {
                walk_strings(item, visit);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                walk_strings(item, visit);
            }
        }
        _ => {}
    }
}

/// Los catálogos se copian de forma dedicada bajo `i18n/`; sus rutas no deben
/// pasar por el recorrido de assets genéricos, que solo acepta rutas absolutas.
pub(super) fn walk_manifest_strings(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
    if let Some(root) = value.as_object_mut() {
        for (key, item) in root {
            if key != "i18n" {
                walk_strings(item, visit);
            }
        }
    } else {
        walk_strings(value, visit);
    }
}

pub(super) fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub(super) fn is_model_source(path: &str) -> bool {
    // Las variantes usan `<archivo>.glb#v<hash>`; el origen sigue siendo modelo.
    let base = path.split('#').next().unwrap_or(path);
    let lower = base.to_lowercase();
    MODEL_SOURCE_EXTS
        .iter()
        .any(|extension| lower.ends_with(&format!(".{extension}")))
}
