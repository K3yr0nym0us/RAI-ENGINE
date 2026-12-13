//! Empaquetado del proyecto (`.raisave`) en Rust.
//!
//! Copia los assets referenciados por el manifiesto a un directorio temporal,
//! reescribe las rutas absolutas a relativas y escribe el contenedor binario
//! del core (`rai_engine_core::save_container`, magic `RAIS`), con el
//! manifiesto como una entrada más.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rai_engine_3d::assets::bundled::{is_bundled_demo_model_id, resolve_engine_models_dir};
use rai_engine_3d::assets::registry::tier_side_from_file_name;
use rai_engine_core::bundled_models::{
    DEFAULT_PLAY_CHARACTER_MODEL_ID, DEFAULT_PLAY_CHARACTER_RAIASSET,
};
use rai_engine_core::i18n::I18nConfig;
use rai_engine_core::save_container::{EntryKind, write_container_from_dir};
use serde_json::Value;

const AUDIO_EXTS: [&str; 6] = ["wav", "ogg", "mp3", "flac", "aac", "m4a"];
const FONT_EXTS: [&str; 2] = ["ttf", "otf"];
const HUD_IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const MODEL_SOURCE_EXTS: [&str; 3] = ["glb", "gltf", "fbx"];
const SCRIPT_FILE_PREFIX: &str = "@file:";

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

fn validate_pack_manifest(manifest: &Value) -> Result<I18nConfig, String> {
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

fn pack_into_staging(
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

fn copy_catalogs(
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

fn catalog_source(path: &Path, extract_dir: Option<&Path>) -> Result<PathBuf, String> {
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
            "la ruta del catálogo sale del .save: {}",
            path.display()
        ));
    }
    Ok(source)
}

fn safe_catalog_name(path: &Path) -> Result<String, String> {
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

fn rewrite_catalog_paths(manifest: &mut Value, relative_paths: Vec<String>) {
    if let Some(i18n) = manifest.get_mut("i18n").and_then(Value::as_object_mut) {
        i18n.insert(
            "catalogPaths".into(),
            Value::Array(relative_paths.into_iter().map(Value::String).collect()),
        );
    }
}

fn copy_asset(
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

fn unique_name(base_name: &str, count: u32) -> String {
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

fn asset_prefix(source: &Path) -> &'static str {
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

fn copy_script_ref(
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

/// Copia los `.raiasset` de `resources.models` al `.save`.
///
/// Un modelo importado tiene un asset por tier en `imported/models/`
/// (`<id>_t512.raiasset`, `<id>_t1024.raiasset`, …) y los empaquetados o
/// legados mantienen `<id>.raiasset` con la cadena completa. Se copian todos los
/// que existan para que al abrir el proyecto no haga falta rehornear ningún
/// tier; un tier que aún no esté horneado se omite y el motor lo horneará.
///
/// Los modelos bundled/demo (jugador por defecto y raptor demo) no son
/// assets del proyecto: viven en la carpeta `Models` del motor y se
/// resuelven desde ahí al abrir. Se omiten sin error y sin copiar, y su
/// entrada sale del manifiesto para no dejar una referencia colgante.
fn copy_raiasset_models(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
) -> Result<(), String> {
    let bundled_dir = bundled_models_dir();
    copy_raiasset_models_with_bundled_dir(manifest, extract_dir, staging, bundled_dir.as_deref())
}

/// Directorio `Models` del motor, con el mismo criterio que engine-3d.
fn bundled_models_dir() -> Option<PathBuf> {
    resolve_engine_models_dir()
}

fn copy_raiasset_models_with_bundled_dir(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
    bundled_dir: Option<&Path>,
) -> Result<(), String> {
    let Some(models) = manifest
        .get_mut("resources")
        .and_then(|resources| resources.get_mut("models"))
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };

    let mut bundled_demo_ids: HashSet<String> = HashSet::new();
    for model in models.iter_mut() {
        let Some(id) = model.get("id").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if is_bundled_demo_model_id(&id) {
            log::info!("[save] modelo demo bundled omitido del .save: {id}");
            bundled_demo_ids.insert(id);
            continue;
        }
        let rel = model
            .get("asset")
            .and_then(Value::as_str)
            .filter(|asset| !asset.is_empty())
            .map(str::to_string);
        let sources =
            model_raiasset_files_with_bundled_dir(extract_dir, &id, rel.as_deref(), bundled_dir);
        if sources.is_empty() {
            let rel_label = rel.as_deref().unwrap_or("imported/models");
            return Err(format!("asset no encontrado en disco: {id} ({rel_label})"));
        }

        let destination_dir = staging.join("imported").join("models");
        fs::create_dir_all(&destination_dir)
            .map_err(|err| format!("no se pudo crear {}: {err}", destination_dir.display()))?;
        let mut names: Vec<String> = Vec::with_capacity(sources.len());
        for source in &sources {
            let Some(name) = source.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            fs::copy(source, destination_dir.join(name)).map_err(|err| {
                format!(
                    "no se pudo copiar {} a {}: {err}",
                    source.display(),
                    destination_dir.display()
                )
            })?;
            names.push(name.to_string());
        }

        // El motor publica la ruta real del tier activo en
        // `ModelAssetImported.asset` / `SaveAssetRefSnapshot.asset`: si su
        // archivo está entre los copiados se respeta tal cual. Si no (ruta sin
        // sufijo de tier o por escena), el manifiesto se enruta al archivo real
        // para que el motor resuelva el tier activo al abrir.
        let referenced = rel
            .as_deref()
            .and_then(|rel| rel.rsplit(['/', '\\']).next())
            .map(str::to_string);
        let target = referenced
            .filter(|name| names.iter().any(|have| have == name))
            .unwrap_or_else(|| primary_raiasset_name(&id, &names));
        let asset = format!("imported/models/{target}");
        if rel.as_deref() != Some(asset.as_str())
            && let Some(object) = model.as_object_mut()
        {
            object.insert("asset".into(), Value::String(asset));
        }
    }

    if !bundled_demo_ids.is_empty() {
        models.retain(|model| {
            model
                .get("id")
                .and_then(Value::as_str)
                .is_none_or(|id| !bundled_demo_ids.contains(id))
        });
    }

    Ok(())
}

/// `.raiasset` de `model_id` que existen en disco, sin repetir nombre: todos los
/// assets por tier y, si está, el legado/empaquetado `<id>.raiasset`. La
/// carpeta de la ruta del manifiesto manda; luego las carpetas de escena del
/// `.save` extraído, la biblioteca global y la temporal de la sesión. Para el
/// jugador por defecto el directorio `Models` del motor es el último recurso.
#[cfg(test)]
fn model_raiasset_files(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
) -> Vec<PathBuf> {
    let bundled_dir = bundled_models_dir();
    model_raiasset_files_with_bundled_dir(extract_dir, model_id, rel, bundled_dir.as_deref())
}

fn model_raiasset_files_with_bundled_dir(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
    bundled_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut explicit: Vec<PathBuf> = Vec::new();

    if let Some(rel) = rel {
        let candidate = if Path::new(rel).is_absolute() {
            PathBuf::from(rel)
        } else if let Some(extract_dir) = extract_dir {
            extract_dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))
        } else {
            PathBuf::new()
        };
        if candidate.is_file() {
            explicit.push(candidate.clone());
        }
        if let Some(parent) = candidate.parent().filter(|parent| parent.is_dir()) {
            dirs.push(parent.to_path_buf());
        }
    }

    if let Some(extract_dir) = extract_dir {
        dirs.extend(scene_asset_dirs(extract_dir));
        dirs.push(extract_dir.join("imported").join("models"));
    }
    dirs.push(
        std::env::temp_dir()
            .join("rai-engine-imported")
            .join("models"),
    );
    // Último recurso solo para el jugador por defecto: su `.raiasset` vive
    // en el motor (`player_demo_model.raiasset`), no en el proyecto. Como va
    // el último y la búsqueda deduplica por nombre, una copia local manda.
    if model_id == DEFAULT_PLAY_CHARACTER_MODEL_ID
        && let Some(bundled_dir) = bundled_dir
    {
        dirs.push(bundled_dir.to_path_buf());
    }

    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for path in explicit {
        if let Some(name) = path.file_name().and_then(|name| name.to_str())
            && seen_names.insert(name.to_string())
        {
            files.push(path);
        }
    }
    for dir in dirs {
        if !seen_dirs.insert(dir.clone()) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_model_raiasset(model_id, &name) || !entry.path().is_file() {
                continue;
            }
            if seen_names.insert(name) {
                files.push(entry.path());
            }
        }
    }
    files
}

/// `true` si `name` es un `.raiasset` de `model_id`: por tier
/// (`<id>_t<lado>.raiasset`), legado/empaquetado (`<id>.raiasset`) o, solo
/// para el jugador por defecto, el nombre bundled (`player_demo_model.raiasset`).
fn is_model_raiasset(model_id: &str, name: &str) -> bool {
    name == format!("{model_id}.raiasset")
        || tier_side_from_file_name(model_id, name).is_some()
        || (model_id == DEFAULT_PLAY_CHARACTER_MODEL_ID && name == DEFAULT_PLAY_CHARACTER_RAIASSET)
}

/// Nombre del `.raiasset` que el manifiesto debe referenciar cuando la ruta
/// guardada no corresponde a ningún archivo copiado: la cadena completa si
/// existe (`<id>.raiasset`), si no el tier más bajo horneado.
fn primary_raiasset_name(model_id: &str, names: &[String]) -> String {
    let legacy = format!("{model_id}.raiasset");
    if names.iter().any(|name| name == &legacy) {
        return legacy;
    }
    names
        .iter()
        .filter_map(|name| tier_side_from_file_name(model_id, name).map(|side| (side, name)))
        .min_by_key(|(side, _)| *side)
        .map(|(_, name)| name.clone())
        .or_else(|| names.first().cloned())
        .unwrap_or(legacy)
}

/// Carpetas `scene-{id}/assets` del `.save` extraído.
fn scene_asset_dirs(extract_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(extract_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("scene-"))
        .map(|entry| entry.path().join("assets"))
        .filter(|dir| dir.is_dir())
        .collect();
    dirs.sort();
    dirs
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

/// Recorre todas las cadenas de un JSON y permite reescribirlas.
fn walk_strings(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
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
fn walk_manifest_strings(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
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

fn extension_of(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn is_model_source(path: &str) -> bool {
    // Las variantes usan `<archivo>.glb#v<hash>`; el origen sigue siendo modelo.
    let base = path.split('#').next().unwrap_or(path);
    let lower = base.to_lowercase();
    MODEL_SOURCE_EXTS
        .iter()
        .any(|extension| lower.ends_with(&format!(".{extension}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_model_sources() {
        assert!(is_model_source("C:/models/hero.glb"));
        assert!(is_model_source("hero.GLTF"));
        assert!(is_model_source("C:/models/pack.glb#v12ab34"));
        assert!(!is_model_source("C:/models/hero.raiasset"));
    }

    #[test]
    fn classifies_assets_by_extension() {
        assert_eq!(asset_prefix(Path::new("a.wav")), "sounds");
        assert_eq!(asset_prefix(Path::new("a.TTF")), "fonts");
        assert_eq!(asset_prefix(Path::new("a.png")), "hud-images");
        assert_eq!(asset_prefix(Path::new("a.bin")), "assets");
    }

    #[test]
    fn renames_duplicate_basenames() {
        assert_eq!(unique_name("hero.png", 1), "hero_1.png");
        assert_eq!(unique_name("hero", 2), "hero_2");
    }

    #[test]
    fn walks_every_string() {
        let mut value = json!({ "a": ["x", { "b": "y" }], "c": 1 });
        let mut seen = Vec::new();
        walk_strings(&mut value, &mut |text| seen.push(text.clone()));
        seen.sort();
        assert_eq!(seen, vec!["x", "y"]);
    }

    #[test]
    fn validate_pack_manifest_returns_i18n_config() {
        let config = validate_pack_manifest(&json!({
            "type": "2D",
            "i18n": {
                "defaultLanguage": "es",
                "fallbackLanguage": "en",
                "catalogPaths": ["i18n/ui.json"]
            }
        }))
        .unwrap();
        assert_eq!(config.default_language.to_string(), "es");
        assert_eq!(config.fallback_language.to_string(), "en");
        assert_eq!(config.catalog_paths, vec![PathBuf::from("i18n/ui.json")]);
    }

    #[test]
    fn validate_pack_manifest_rejects_missing_legacy_or_invalid_i18n() {
        for (manifest, expected) in [
            (json!({ "type": "2D" }), "i18n"),
            (
                json!({
                    "type": "2D",
                    "version": 1,
                    "i18n": { "defaultLanguage": "en", "fallbackLanguage": "en" }
                }),
                "legacy",
            ),
            (
                json!({
                    "type": "2D",
                    "language": "es",
                    "i18n": { "defaultLanguage": "es", "fallbackLanguage": "en" }
                }),
                "legacy",
            ),
            (
                json!({
                    "type": "2D",
                    "i18n": {
                        "defaultLanguage": "en",
                        "fallbackLanguage": "en",
                        "fallbackLangauge": "en"
                    }
                }),
                "i18n inválida",
            ),
        ] {
            let error = validate_pack_manifest(&manifest).expect_err("manifiesto incompatible");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn manifest_asset_walk_skips_i18n_subtree() {
        let absolute = "C:/catalogs/ui.json";
        let mut value = json!({
            "sounds": [{ "path": absolute }],
            "i18n": { "catalogPaths": [absolute] }
        });
        let mut seen = Vec::new();
        walk_manifest_strings(&mut value, &mut |text| seen.push(text.clone()));
        assert_eq!(seen, vec![absolute]);
    }

    #[test]
    fn catalogs_use_safe_unique_names() {
        assert_eq!(
            safe_catalog_name(Path::new("../../ui.json")).unwrap(),
            "ui.json"
        );
        assert_eq!(
            safe_catalog_name(Path::new("CON.json")).unwrap(),
            "_CON.json"
        );
        assert!(safe_catalog_name(Path::new("..")).is_err());

        let dir = std::env::temp_dir().join(format!(
            "rai-pack-i18n-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = dir.join("first");
        let second = dir.join("second");
        fs::create_dir_all(first.join("nested")).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("ui.json"), b"first").unwrap();
        fs::write(second.join("ui.json"), b"second").unwrap();
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let mut report = PackReport::default();

        let paths = copy_catalogs(
            &[
                first.join("nested").join("..").join("ui.json"),
                second.join("ui.json"),
            ],
            None,
            &staging,
            &mut report,
        )
        .unwrap();

        assert_eq!(paths, vec!["i18n/ui.json", "i18n/ui_1.json"]);
        assert_eq!(fs::read(staging.join("i18n/ui.json")).unwrap(), b"first");
        assert_eq!(fs::read(staging.join("i18n/ui_1.json")).unwrap(), b"second");
        assert_eq!(report.packed_assets, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copies_every_baked_tier_and_the_legacy_asset() {
        let dir = pack_temp_dir("tiers");
        let extract = dir.join("extract");
        let models = extract.join("imported").join("models");
        fs::create_dir_all(&models).unwrap();
        let id = unique_model_id("multi");
        let names = [
            format!("{id}_t512.raiasset"),
            format!("{id}_t1024.raiasset"),
            format!("{id}_t2048.raiasset"),
            format!("{id}.raiasset"),
        ];
        for name in &names {
            fs::write(models.join(name), name.as_bytes()).unwrap();
        }
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let mut manifest = json!({
            "resources": { "models": [{
                "id": id,
                "asset": format!("imported/models/{id}_t1024.raiasset"),
            }]}
        });

        copy_raiasset_models(&mut manifest, Some(&extract), &staging).unwrap();

        let packed = staging.join("imported").join("models");
        for name in &names {
            assert_eq!(
                fs::read(packed.join(name)).unwrap(),
                name.as_bytes(),
                "falta {name}"
            );
        }
        // La ruta del motor (`_t1024`) se respeta: es un archivo real del .save.
        assert_eq!(
            manifest["resources"]["models"][0]["asset"],
            json!(format!("imported/models/{id}_t1024.raiasset"))
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn routes_manifest_to_a_real_tier_when_asset_is_missing() {
        let dir = pack_temp_dir("routed");
        let extract = dir.join("extract");
        let models = extract.join("imported").join("models");
        fs::create_dir_all(&models).unwrap();
        let id = unique_model_id("routed");
        for size in [512, 2048] {
            fs::write(
                models.join(format!("{id}_t{size}.raiasset")),
                size.to_string().as_bytes(),
            )
            .unwrap();
        }
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let mut manifest = json!({ "resources": { "models": [{ "id": id }] } });

        copy_raiasset_models(&mut manifest, Some(&extract), &staging).unwrap();

        let asset = manifest["resources"]["models"][0]["asset"]
            .as_str()
            .expect("el manifiesto debe enrutar a un tier real")
            .to_string();
        assert_eq!(asset, format!("imported/models/{id}_t512.raiasset"));
        assert!(
            staging
                .join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
                .is_file()
        );
        assert!(
            staging
                .join("imported")
                .join("models")
                .join(format!("{id}_t2048.raiasset"))
                .is_file()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_tiers_of_a_session_without_save() {
        // Sin `.save` los imports nuevos viven en la carpeta temporal del motor.
        let temp_models = std::env::temp_dir()
            .join("rai-engine-imported")
            .join("models");
        fs::create_dir_all(&temp_models).unwrap();
        let id = unique_model_id("session");
        let tier = temp_models.join(format!("{id}_t1024.raiasset"));
        fs::write(&tier, b"tier").unwrap();
        let dir = pack_temp_dir("session");
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let mut manifest = json!({
            "resources": { "models": [{
                "id": id,
                "asset": format!("imported/models/{id}_t1024.raiasset"),
            }]}
        });

        copy_raiasset_models(&mut manifest, None, &staging).unwrap();

        assert_eq!(
            fs::read(
                staging
                    .join("imported")
                    .join("models")
                    .join(format!("{id}_t1024.raiasset"))
            )
            .unwrap(),
            b"tier"
        );

        let _ = fs::remove_file(&tier);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_raiasset_files_finds_globalized_model_in_scene_dir() {
        // Modelo globalizado: el `.raiasset` vive en `scene-2/assets/` y el
        // manifiesto ya lo referencia en `imported/models/`.
        let dir = pack_temp_dir("globalize");
        let scene_dir = dir.join("scene-2").join("assets");
        fs::create_dir_all(&scene_dir).unwrap();
        let id = unique_model_id("tree");
        let scene_asset = scene_dir.join(format!("{id}.raiasset"));
        fs::write(&scene_asset, b"raiasset").unwrap();

        let files = model_raiasset_files(
            Some(&dir),
            &id,
            Some(&format!("imported/models/{id}.raiasset")),
        );
        assert_eq!(files, vec![scene_asset]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_raiasset_files_falls_back_to_global_library() {
        let dir = pack_temp_dir("global");
        let extract = dir.join("extract");
        let models = extract.join("imported").join("models");
        fs::create_dir_all(&models).unwrap();
        let id = unique_model_id("old");
        let tiers = [
            models.join(format!("{id}_t512.raiasset")),
            models.join(format!("{id}_t4096.raiasset")),
        ];
        for path in &tiers {
            fs::write(path, b"raiasset").unwrap();
        }

        // El manifiesto enruta por escena, pero el `.save` solo tiene la
        // biblioteca global: se encuentran todos sus tiers.
        let mut found = model_raiasset_files(
            Some(&extract),
            &id,
            Some(&format!("scene-2/assets/{id}.raiasset")),
        );
        found.sort();
        let mut expected = tiers.to_vec();
        expected.sort();
        assert_eq!(found, expected);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_raiasset_files_finds_bundled_default_player_in_engine_dir() {
        // Proyecto nuevo: no hay copia local y el `.raiasset` bundled vive
        // solo en el directorio `Models` del motor, con un nombre de archivo
        // distinto del `model_id`.
        let dir = pack_temp_dir("bundled");
        let extract = dir.join("extract");
        fs::create_dir_all(&extract).unwrap();
        let engine_dir = dir.join("engine-models");
        fs::create_dir_all(&engine_dir).unwrap();
        let bundled = engine_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        fs::write(&bundled, b"bundled").unwrap();
        let rel = format!("imported/models/{DEFAULT_PLAY_CHARACTER_RAIASSET}");

        let files = model_raiasset_files_with_bundled_dir(
            Some(&extract),
            DEFAULT_PLAY_CHARACTER_MODEL_ID,
            Some(&rel),
            Some(&engine_dir),
        );
        assert_eq!(files, vec![bundled]);

        // El nombre bundled solo casa con el modelo por defecto del jugador.
        assert!(is_model_raiasset(
            DEFAULT_PLAY_CHARACTER_MODEL_ID,
            DEFAULT_PLAY_CHARACTER_RAIASSET
        ));
        assert!(!is_model_raiasset(
            "model_other",
            DEFAULT_PLAY_CHARACTER_RAIASSET
        ));

        // Precedencia: una copia local con el mismo nombre gana a la del motor.
        let local_dir = extract.join("imported").join("models");
        fs::create_dir_all(&local_dir).unwrap();
        let local = local_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        fs::write(&local, b"local").unwrap();
        let files = model_raiasset_files_with_bundled_dir(
            Some(&extract),
            DEFAULT_PLAY_CHARACTER_MODEL_ID,
            Some(&rel),
            Some(&engine_dir),
        );
        assert_eq!(files, vec![local]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_raiasset_models_skips_bundled_demo_models() {
        // El raptor demo y el jugador por defecto son contenido bundled del
        // motor: no son assets del proyecto, no se empaquetan aunque el
        // precocido del jugador exista en la carpeta del motor, y su
        // ausencia en disco no aborta el guardado.
        let dir = pack_temp_dir("bundled-skip");
        let engine_dir = dir.join("engine-models");
        fs::create_dir_all(&engine_dir).unwrap();
        fs::write(
            engine_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET),
            b"bundled-player",
        )
        .unwrap();
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let raptor_id = rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID;
        let mut manifest = json!({
            "resources": { "models": [
                {
                    "id": raptor_id,
                    "asset": "imported/models/pbr_velociraptor_animated.raiasset",
                },
                {
                    "id": DEFAULT_PLAY_CHARACTER_MODEL_ID,
                    "asset": format!("imported/models/{DEFAULT_PLAY_CHARACTER_RAIASSET}"),
                },
            ]}
        });

        copy_raiasset_models_with_bundled_dir(&mut manifest, None, &staging, Some(&engine_dir))
            .unwrap();

        let packed = staging.join("imported").join("models");
        assert!(
            !packed.join(DEFAULT_PLAY_CHARACTER_RAIASSET).exists(),
            "el jugador bundled no debe empaquetarse"
        );
        assert!(
            !packed.join("pbr_velociraptor_animated.raiasset").exists(),
            "el raptor demo no debe empaquetarse"
        );
        // Sin entrada en el manifiesto: al reabrir no queda referencia
        // colgante y el motor los resuelve desde su carpeta `Models`.
        assert_eq!(manifest["resources"]["models"], json!([]));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_raiasset_models_still_errors_on_missing_user_model() {
        // La tolerancia es solo para demos bundled: un modelo del usuario
        // ausente en disco sigue abortando el guardado.
        assert!(is_bundled_demo_model_id(DEFAULT_PLAY_CHARACTER_MODEL_ID));
        assert!(is_bundled_demo_model_id(
            rai_engine_3d::assets::raptor_bake::DEMO_RAPTOR_MODEL_ID
        ));

        let dir = pack_temp_dir("user-missing");
        let engine_dir = dir.join("engine-models");
        fs::create_dir_all(&engine_dir).unwrap();
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        let id = unique_model_id("missing");
        assert!(!is_bundled_demo_model_id(&id));
        let mut manifest = json!({
            "resources": { "models": [{
                "id": id,
                "asset": format!("imported/models/{id}.raiasset"),
            }]}
        });
        let error =
            copy_raiasset_models_with_bundled_dir(&mut manifest, None, &staging, Some(&engine_dir))
                .unwrap_err();
        assert!(error.contains("asset no encontrado en disco"), "{error}");
        assert!(error.contains(&id), "{error}");

        let _ = fs::remove_dir_all(&dir);
    }

    fn pack_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rai-pack-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn unique_model_id(tag: &str) -> String {
        format!(
            "model_pack_{tag}_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
    }
}
