use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use rai_engine_core::logging::short_value;
use serde_json::Value;

use super::PackReport;

const AUDIO_EXTS: [&str; 6] = ["wav", "ogg", "mp3", "flac", "aac", "m4a"];
const FONT_EXTS: [&str; 2] = ["ttf", "otf"];
const HUD_IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const MODEL_SOURCE_EXTS: [&str; 3] = ["glb", "gltf", "fbx"];
const SCRIPT_FILE_PREFIX: &str = "@file:";
const MAX_LOG_VALUE_CHARS: usize = 120;

/// Whether a manifest string can name a file on disk. Rhai code (inline
/// comments, newlines) must never reach `Path::is_absolute()`: on Windows
/// `//...` is read as a UNC path and probes the network.
pub(super) fn is_path_candidate(text: &str) -> bool {
    if text.starts_with("//") || text.starts_with("/*") {
        return false;
    }
    !text.chars().any(char::is_control)
}

fn short_path(path: &Path) -> String {
    short_value(&path.to_string_lossy(), MAX_LOG_VALUE_CHARS)
}

pub(super) fn pack_into_staging(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
) -> Result<PackReport, String> {
    let mut report = PackReport::default();
    import_box_shape_textures(manifest, extract_dir, staging, &mut report)?;
    let mut copied: HashMap<String, String> = HashMap::new();
    let mut used_names: HashMap<String, u32> = HashMap::new();

    walk_manifest_strings(manifest, &mut |text| {
        if let Some(rel) = copied.get(text) {
            *text = rel.clone();
            return;
        }
        if let Some(rel) = text.strip_prefix(SCRIPT_FILE_PREFIX) {
            if let Err(err) =
                copy_script_ref(rel, extract_dir, staging, &mut copied, text, &mut report)
            {
                log::warn!(
                    "[save] script omitido: {}",
                    short_value(&err, MAX_LOG_VALUE_CHARS)
                );
            }
            return;
        }
        if is_model_source(text) || !is_path_candidate(text) {
            return;
        }
        let path = Path::new(text.as_str());
        let owned = rai_engine_core::texture_refs::owned_rel(text);
        if path.is_absolute()
            && let Some(rel) = owned
        {
            match copy_owned_file(path, &staging.join(&rel), &mut report) {
                Ok(()) => {
                    copied.insert(text.clone(), rel.clone());
                    *text = rel;
                }
                Err(err) => log::warn!(
                    "[save] no se pudo copiar {}: {}",
                    short_value(text, MAX_LOG_VALUE_CHARS),
                    short_value(&err, MAX_LOG_VALUE_CHARS)
                ),
            }
            return;
        }
        if path.is_absolute() {
            let source = PathBuf::from(text.as_str());
            if !source.is_file() {
                log::warn!(
                    "[save] referencia sin archivo en disco: {}",
                    short_value(text, MAX_LOG_VALUE_CHARS)
                );
                return;
            }
            match copy_asset(&source, staging, &mut used_names) {
                Ok(rel) => {
                    report.packed_assets += 1;
                    copied.insert(text.clone(), rel.clone());
                    *text = rel;
                }
                Err(err) => log::warn!(
                    "[save] no se pudo copiar {}: {}",
                    short_value(text, MAX_LOG_VALUE_CHARS),
                    short_value(&err, MAX_LOG_VALUE_CHARS)
                ),
            }
            return;
        }

        // Relative project asset (e.g. textures/shapes/foo.raiasset): keep the
        // relative path stable and copy it from extract_dir into staging.
        if text.is_empty() || text.contains("://") || !stays_inside(text) {
            return;
        }
        let rel = text.replace('\\', "/");
        let dest = staging.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if dest.is_file() {
            copied.insert(text.clone(), rel.clone());
            return;
        }
        let Some(extract_dir) = extract_dir else {
            return;
        };
        let source = extract_dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !source.is_file() {
            return;
        }
        if let Some(parent) = dest.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            log::warn!(
                "[save] no se pudo crear {}: {}",
                short_path(parent),
                short_value(&err.to_string(), MAX_LOG_VALUE_CHARS)
            );
            return;
        }
        match fs::copy(&source, &dest) {
            Ok(_) => {
                report.packed_assets += 1;
                copied.insert(text.clone(), rel.clone());
                *text = rel.clone();
                copy_raiasset_tier_siblings(&source, &dest, &mut report);
            }
            Err(err) => log::warn!(
                "[save] no se pudo copiar {}: {}",
                short_path(&source),
                short_value(&err.to_string(), MAX_LOG_VALUE_CHARS)
            ),
        }
    });

    Ok(report)
}

/// A manifest path is untrusted: joined to a folder it must not leave it.
fn stays_inside(rel: &str) -> bool {
    Path::new(&rel.replace('\\', "/"))
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

fn copy_owned_file(source: &Path, dest: &Path, report: &mut PackReport) -> Result<(), String> {
    if !dest.is_file() {
        let parent = dest.parent().ok_or("sin carpeta")?;
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        fs::copy(source, dest).map_err(|err| err.to_string())?;
        report.packed_assets += 1;
    }
    copy_raiasset_tier_siblings(source, dest, report);
    Ok(())
}

fn import_box_shape_textures(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
    report: &mut PackReport,
) -> Result<(), String> {
    walk_box_shape_texture_paths(manifest, &mut |texture_path| {
        rewrite_box_shape_texture_path(texture_path, extract_dir, staging, report)
    })
}

fn walk_merged_mesh_textures(
    mesh: &mut Value,
    visit: &mut impl FnMut(&mut String) -> Result<(), String>,
) -> Result<(), String> {
    let Some(submeshes) = mesh.get_mut("submeshes").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for submesh in submeshes.iter_mut().filter_map(Value::as_object_mut) {
        if let Some(Value::String(text)) = submesh.get_mut("texture_path") {
            visit(text)?;
        }
    }
    Ok(())
}

fn walk_box_shape_texture_paths(
    value: &mut Value,
    visit: &mut impl FnMut(&mut String) -> Result<(), String>,
) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            if let Some(box_shape) = map.get_mut("box_shape")
                && let Some(shape_obj) = box_shape.as_object_mut()
                && let Some(Value::String(text)) = shape_obj.get_mut("texture_path")
            {
                visit(text)?;
            }
            if let Some(mesh) = map.get_mut("merged_mesh") {
                walk_merged_mesh_textures(mesh, visit)?;
                if let Some(origin) = mesh.get_mut("origin") {
                    if let Some(Value::String(text)) = origin
                        .get_mut("figure")
                        .and_then(|shape| shape.get_mut("texture_path"))
                    {
                        visit(text)?;
                    }
                    if let Some(original) = origin.get_mut("merged") {
                        walk_merged_mesh_textures(original, visit)?;
                    }
                }
            }
            for (key, item) in map.iter_mut() {
                if key == "i18n" || key == "box_shape" || key == "merged_mesh" {
                    continue;
                }
                walk_box_shape_texture_paths(item, visit)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                walk_box_shape_texture_paths(item, visit)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn rewrite_box_shape_texture_path(
    text: &mut String,
    extract_dir: Option<&Path>,
    staging: &Path,
    report: &mut PackReport,
) -> Result<(), String> {
    let raw = text.trim().to_string();
    if raw.is_empty() || !is_path_candidate(&raw) {
        return Ok(());
    }

    let path = PathBuf::from(&raw);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // A user texture stays in its own folder; the generic walk copies it.
    if ext == "raiasset" && rai_engine_core::texture_refs::user_texture_folder(&raw).is_some() {
        return Ok(());
    }

    // A library figure may be saved while its textures are still being prepared.
    if let Some(material) = rai_engine_core::texture_library::material_for_project_path(&raw)
        && raw == material.project_path()
        && let Some(extract_dir) = extract_dir
        && let Err(err) =
            rai_engine_3d::engine3d::assets::library_cook::install_now(material, extract_dir)
    {
        // Not worth losing the save over: the engine prepares it again on load.
        log::warn!(
            "[save] no se pudo preparar la textura {}: {}",
            short_value(&material.id, MAX_LOG_VALUE_CHARS),
            short_value(&err, MAX_LOG_VALUE_CHARS)
        );
    }

    // An unresolved library reference gets the same prepared copy.
    if let Some(material) = rai_engine_core::texture_library::material_for_reference(&raw) {
        rai_engine_3d::engine3d::assets::library_cook::install_now(material, staging)
            .map_err(|err| format!("no se pudo preparar la textura {}: {err}", material.id))?;
        report.packed_assets += 5;
        *text = material.project_path();
        return Ok(());
    }

    if ext == "raiasset" {
        // Already imported .raiasset: relative paths are packed (including tier
        // siblings) by the generic relative-asset walker below. Absolute .raiasset
        // paths must be copied into staging and rewritten to a relative path.
        if path.is_absolute() {
            if !path.is_file() {
                return Err(format!(
                    "box_shape.texture_path apunta a un .raiasset inexistente: {raw}"
                ));
            }
            let rel = copy_imported_raiasset_into_staging(&path, staging, report)?;
            *text = rel;
        }
        return Ok(());
    }

    // Non-raiasset (absolute or otherwise): import into staging as tiered shape
    // textures and rewrite to relative textures/shapes/*.raiasset. No raw image.
    let source = resolve_shape_texture_source(&path, extract_dir).ok_or_else(|| {
        format!("box_shape.texture_path no apunta a una imagen importable: {raw}")
    })?;
    if !source.is_file() {
        return Err(format!(
            "box_shape.texture_path no apunta a una imagen importable: {raw}"
        ));
    }

    let imported = rai_engine_3d::engine3d::assets::shape_texture::import_shape_texture_raiasset(
        &source, staging,
    )
    .map_err(|err| format!("no se pudo importar box_shape.texture_path '{raw}': {err}"))?;

    // import_shape_texture_raiasset writes 4 tier files + the base .raiasset.
    report.packed_assets += 5;
    *text = imported.relative_path;
    Ok(())
}

fn resolve_shape_texture_source(path: &Path, extract_dir: Option<&Path>) -> Option<PathBuf> {
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let rel = path.to_string_lossy().replace('\\', "/");
    let rel_path = PathBuf::from(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    let extract_dir = extract_dir?;
    let candidate = extract_dir.join(&rel_path);
    candidate.is_file().then_some(candidate)
}

fn copy_imported_raiasset_into_staging(
    source: &Path,
    staging: &Path,
    report: &mut PackReport,
) -> Result<String, String> {
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("nombre .raiasset inválido: {}", source.display()))?;
    let dest_dir = staging.join("textures").join("shapes");
    fs::create_dir_all(&dest_dir)
        .map_err(|err| format!("no se pudo crear {}: {err}", dest_dir.display()))?;
    let dest = dest_dir.join(name);
    if source != dest && !dest.is_file() {
        fs::copy(source, &dest)
            .map_err(|err| format!("no se pudo copiar {}: {err}", source.display()))?;
        report.packed_assets += 1;
    } else if dest.is_file() {
        // already staged
    } else {
        // source == dest; nothing to do
    }
    copy_raiasset_tier_siblings(source, &dest, report);
    Ok(format!("textures/shapes/{name}"))
}

fn copy_raiasset_tier_siblings(source: &Path, dest: &Path, report: &mut PackReport) {
    let Some(ext) = source.extension().and_then(|e| e.to_str()) else {
        return;
    };
    if !ext.eq_ignore_ascii_case("raiasset") {
        return;
    }
    let Some(stem) = source.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    let Some(src_dir) = source.parent() else {
        return;
    };
    let Some(dst_dir) = dest.parent() else {
        return;
    };
    let base_stem = stem
        .rsplit_once("_t")
        .filter(|(_, n)| n.parse::<u32>().is_ok())
        .map(|(b, _)| b)
        .unwrap_or(stem);
    let Ok(entries) = fs::read_dir(src_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path == source {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(other_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(other_ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !other_ext.eq_ignore_ascii_case("raiasset") {
            continue;
        }
        let is_tier = other_stem == base_stem
            || other_stem
                .strip_prefix(&format!("{base_stem}_t"))
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if !is_tier {
            continue;
        }
        let dst = dst_dir.join(name);
        if dst.is_file() {
            continue;
        }
        match fs::copy(&path, &dst) {
            Ok(_) => {
                report.packed_assets += 1;
            }
            Err(err) => log::warn!(
                "[save] no se pudo copiar tier {}: {}",
                short_path(&path),
                short_value(&err.to_string(), MAX_LOG_VALUE_CHARS)
            ),
        }
    }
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
#[cfg(test)]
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
/// Los campos de script y grafos visuales tampoco son rutas de assets.
pub(super) fn walk_manifest_strings(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
    walk_manifest_value(value, true, visit);
}

fn walk_manifest_value(value: &mut Value, root: bool, visit: &mut impl FnMut(&mut String)) {
    match value {
        Value::String(text) => visit(text),
        Value::Array(items) => {
            for item in items {
                walk_manifest_value(item, false, visit);
            }
        }
        Value::Object(map) => {
            let script_owner =
                map.contains_key("name") || map.contains_key("path") || map.contains_key("id");
            for (key, item) in map {
                if root && key == "i18n" {
                    continue;
                }
                if matches!(
                    key.as_str(),
                    "sceneScriptRhai"
                        | "visualScriptRhai"
                        | "script_rhai"
                        | "scriptRhai"
                        | "scripts"
                        | "visualGraph"
                ) {
                    continue;
                }
                if key == "source"
                    && item.as_str().is_some_and(|text| {
                        script_owner || text.contains('\n') || text.contains('(')
                    })
                {
                    continue;
                }
                walk_manifest_value(item, false, visit);
            }
        }
        _ => {}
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
