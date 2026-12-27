use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rai_engine_3d::assets::bundled::{is_bundled_demo_model_id, resolve_engine_models_dir};
use rai_engine_3d::assets::registry::tier_side_from_file_name;
use rai_engine_core::bundled_models::{
    DEFAULT_PLAY_CHARACTER_MODEL_ID, DEFAULT_PLAY_CHARACTER_RAIASSET,
};
use serde_json::Value;

/// Copia los `.raiasset` de `resources.models` al proyecto.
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
pub(super) fn copy_raiasset_models(
    manifest: &mut Value,
    extract_dir: Option<&Path>,
    staging: &Path,
) -> Result<(), String> {
    let bundled_dir = bundled_models_dir();
    copy_raiasset_models_with_bundled_dir(manifest, extract_dir, staging, bundled_dir.as_deref())
}

/// Directorio `Models` del motor, con el mismo criterio que engine-3d.
pub(super) fn bundled_models_dir() -> Option<PathBuf> {
    resolve_engine_models_dir()
}

pub(super) fn copy_raiasset_models_with_bundled_dir(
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
            log::info!("[save] modelo demo bundled omitido del proyecto: {id}");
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
/// proyecto abierto, la biblioteca global y la temporal de la sesión. Para el
/// jugador por defecto el directorio `Models` del motor es el último recurso.
#[cfg(test)]
pub(super) fn model_raiasset_files(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
) -> Vec<PathBuf> {
    let bundled_dir = bundled_models_dir();
    model_raiasset_files_with_bundled_dir(extract_dir, model_id, rel, bundled_dir.as_deref())
}

pub(super) fn model_raiasset_files_with_bundled_dir(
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

/// Lados de tier que un build de juego debe incluir para modelos por tier.
pub(super) const REQUIRED_TEXTURE_TIER_SIDES: [u32; 4] = [512, 1024, 2048, 4096];

/// Tiers requeridos que faltan para empaquetar `model_id` en un build.
///
/// - modelo demo/bundled omitido por el save: ninguno.
/// - archivo legado/full-chain único (`<id>.raiasset`, sin `_t*`): ninguno.
/// - modelo por tiers: cualquier lado de `REQUIRED_TEXTURE_TIER_SIDES` sin archivo.
pub(super) fn missing_required_texture_tiers(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
) -> Vec<u32> {
    let bundled_dir = bundled_models_dir();
    missing_required_texture_tiers_with_bundled_dir(
        extract_dir,
        model_id,
        rel,
        bundled_dir.as_deref(),
    )
}

pub(super) fn missing_required_texture_tiers_with_bundled_dir(
    extract_dir: Option<&Path>,
    model_id: &str,
    rel: Option<&str>,
    bundled_dir: Option<&Path>,
) -> Vec<u32> {
    if is_bundled_demo_model_id(model_id) {
        return Vec::new();
    }
    let files = model_raiasset_files_with_bundled_dir(extract_dir, model_id, rel, bundled_dir);
    if files.is_empty() {
        // El error real de asset faltante lo reporta el empaquetado.
        return Vec::new();
    }
    let has_legacy = files.iter().any(|path| {
        path.file_name().and_then(|name| name.to_str())
            == Some(format!("{model_id}.raiasset").as_str())
    });
    let has_tier = files.iter().any(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| tier_side_from_file_name(model_id, name).is_some())
    });
    if !has_tier && has_legacy {
        return Vec::new();
    }
    if !has_tier
        && model_id == DEFAULT_PLAY_CHARACTER_MODEL_ID
        && files.iter().any(|path| {
            path.file_name().and_then(|name| name.to_str()) == Some(DEFAULT_PLAY_CHARACTER_RAIASSET)
        })
    {
        return Vec::new();
    }
    REQUIRED_TEXTURE_TIER_SIDES
        .into_iter()
        .filter(|side| {
            !files.iter().any(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| tier_side_from_file_name(model_id, name) == Some(*side))
            })
        })
        .collect()
}

/// `true` si `name` es un `.raiasset` de `model_id`: por tier
/// (`<id>_t<lado>.raiasset`), legado/empaquetado (`<id>.raiasset`) o, solo
/// para el jugador por defecto, el nombre bundled (`player_demo_model.raiasset`).
pub(super) fn is_model_raiasset(model_id: &str, name: &str) -> bool {
    name == format!("{model_id}.raiasset")
        || tier_side_from_file_name(model_id, name).is_some()
        || (model_id == DEFAULT_PLAY_CHARACTER_MODEL_ID && name == DEFAULT_PLAY_CHARACTER_RAIASSET)
}

/// Nombre del `.raiasset` que el manifiesto debe referenciar cuando la ruta
/// guardada no corresponde a ningún archivo copiado: la cadena completa si
/// existe (`<id>.raiasset`), si no el tier más bajo horneado.
pub(super) fn primary_raiasset_name(model_id: &str, names: &[String]) -> String {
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

/// Carpetas `scene-{id}/assets` del proyecto abierto.
pub(super) fn scene_asset_dirs(extract_dir: &Path) -> Vec<PathBuf> {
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
