use std::path::{Path, PathBuf};

pub fn normalize_source_key(path: &str) -> String {
    path.replace('\\', "/")
}

pub fn imported_models_dir() -> PathBuf {
    rai_engine_core::startup_config::extract_dir()
        .map(PathBuf::from)
        .map(|p| p.join("imported").join("models"))
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("rai-engine-imported")
                .join("models")
        })
}

pub fn source_fingerprint(path: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (size, mtime)
}

/// Stable id of an imported model, derived from its source path alone: its
/// display name can change or repeat without affecting any reference.
pub fn generate_model_id(source_path: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    normalize_source_key(source_path).hash(&mut hasher);
    format!("model_{:012x}", hasher.finish() & 0x00FF_FFFF_FFFF)
}

/// Sufijo del `.glb` mejorado por Texture Upscale que vive en la caché de
/// importados: `<model_id>.enhanced.glb`. El nombre ancla la copia al mismo
/// `model_id` que el modelo original, para que reimportarla rehornee los
/// tiers de ese modelo en vez de registrar un duplicado.
pub const ENHANCED_GLB_SUFFIX: &str = ".enhanced.glb";

/// Nombre de archivo de la copia mejorada de un modelo.
pub fn enhanced_glb_file_name(model_id: &str) -> String {
    format!("{model_id}{ENHANCED_GLB_SUFFIX}")
}

/// Ruta de la copia mejorada de un modelo en la carpeta de importados.
pub fn enhanced_glb_path_for_id(model_id: &str) -> PathBuf {
    imported_models_dir().join(enhanced_glb_file_name(model_id))
}

/// `model_id` anclado en el nombre `<model_id>.enhanced.glb`, o `None` si la
/// ruta no es una copia mejorada de Texture Upscale.
pub fn model_id_from_enhanced_glb_path(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_suffix(ENHANCED_GLB_SUFFIX)
        .or_else(|| name.strip_suffix(".enhanced.GLB"))?;
    stem.starts_with("model_").then(|| stem.to_string())
}

/// Clave de origen sintética de una variante (`<archivo>#v<hash>`). Permite
/// registrar varias variantes del mismo archivo como modelos independientes.
pub fn variant_source_key(source_path: &str, parts: &[u32]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut ordered = parts.to_vec();
    ordered.sort_unstable();
    let mut hasher = DefaultHasher::new();
    normalize_source_key(source_path).hash(&mut hasher);
    ordered.hash(&mut hasher);
    format!(
        "{}#v{:06x}",
        normalize_source_key(source_path),
        hasher.finish() & 0x00FF_FFFF
    )
}

/// `true` si la ruta es una variante sintética (`archivo.glb#v123abc`).
pub fn is_model_variant_key(path: &str) -> bool {
    let Some((base, variant)) = path.rsplit_once('#') else {
        return false;
    };
    if variant.is_empty() {
        return false;
    }
    let lower = base.to_ascii_lowercase();
    lower.ends_with(".glb") || lower.ends_with(".gltf") || lower.ends_with(".fbx")
}

pub fn relative_raiasset_manifest_path(model_id: &str) -> String {
    format!("imported/models/{model_id}.raiasset")
}

/// Ruta relativa del `.raiasset` que sirve al tier activo, tal como la guarda el
/// manifiesto (`imported/models/<archivo>.raiasset`). Con un asset por tier el
/// nombre lleva el sufijo `_t<lado>`: es el archivo que existe en disco.
pub fn relative_manifest_path_for(raiasset_path: &Path, model_id: &str) -> String {
    raiasset_path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| format!("imported/models/{name}"))
        .unwrap_or_else(|| relative_raiasset_manifest_path(model_id))
}

/// Nombre del `.raiasset` de un modelo para un tier concreto. El lado se lee en
/// el propio nombre (`<model_id>_t1024.raiasset`) sin abrir otra estructura.
pub fn tier_raiasset_file_name(model_id: &str, side: u32) -> String {
    format!("{model_id}_t{side}.raiasset")
}

/// Ruta del asset de un tier en la carpeta de importados de la sesión.
pub fn raiasset_path_for_tier(model_id: &str, side: u32) -> PathBuf {
    imported_models_dir().join(tier_raiasset_file_name(model_id, side))
}

/// Lado del tier de un nombre `<model_id>_t<lado>.raiasset`; `None` si el archivo
/// no es un asset por tier (cadena completa).
pub fn tier_side_from_file_name(model_id: &str, file_name: &str) -> Option<u32> {
    let suffix = file_name
        .strip_prefix(model_id)?
        .strip_prefix("_t")?
        .strip_suffix(".raiasset")?;
    suffix.parse::<u32>().ok()
}

/// Assets por tier que existen en `dir` para `model_id`, de menor a mayor lado.
pub fn available_tier_assets(dir: &Path, model_id: &str) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let side = tier_side_from_file_name(model_id, &name)?;
            let path = entry.path();
            path.is_file().then_some((side, path))
        })
        .collect();
    out.sort_by_key(|(side, _)| *side);
    out.dedup_by_key(|(side, _)| *side);
    out
}

/// Elige el asset para `desired`: el exacto, si no el menor por encima (sus mips
/// ya cubren el tier) y si no el mayor por debajo (el array escala una cadena más
/// pequeña). Un `.raiasset` de cadena completa (`<model_id>.raiasset`) solo
/// entra cuando el modelo no tiene archivos por tier.
pub fn pick_tier_asset(dir: &Path, model_id: &str, desired: u32) -> Option<(u32, PathBuf)> {
    let available = available_tier_assets(dir, model_id);
    if let Some(exact) = available.iter().find(|(side, _)| *side == desired) {
        return Some(exact.clone());
    }
    if let Some(above) = available.iter().find(|(side, _)| *side > desired) {
        return Some(above.clone());
    }
    if let Some(below) = available.iter().rev().find(|(side, _)| *side < desired) {
        return Some(below.clone());
    }
    let full_chain = dir.join(format!("{model_id}.raiasset"));
    full_chain.is_file().then_some((0, full_chain))
}

/// Lados de tier que faltan por hornear por encima de `from`, sin contar los que
/// ya cubre un asset igual o mayor.
pub fn missing_upper_tiers(dir: &Path, model_id: &str, from: u32) -> Vec<u32> {
    const TIER_SIDES: [u32; 4] = [512, 1024, 2048, 4096];
    let available = available_tier_assets(dir, model_id);
    TIER_SIDES
        .into_iter()
        .filter(|side| *side > from)
        .filter(|side| !available.iter().any(|(have, _)| *have >= *side))
        .collect()
}

/// Borra los assets por tier de `model_id` en `dir` salvo el lado `keep`
/// (recién horneado). Se usa al reimportar con la fuente cambiada: sin esto,
/// `missing_upper_tiers` ve los archivos viejos y salta tiers obsoletos.
/// Devuelve cuántos archivos se quitaron; ignora errores de borrado.
pub fn remove_tier_assets_except(dir: &Path, model_id: &str, keep: u32) -> usize {
    let mut removed = 0;
    for (side, path) in available_tier_assets(dir, model_id) {
        if side != keep && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// `true` si algún tier existente de `model_id` en `dir` no se horneó desde la
/// fuente indicada (tamaño + `mtime`) o con la versión actual del importador.
///
/// La huella viaja en la cabecera de cada `.raiasset`, así que una sesión nueva
/// reconoce tiers de otra fuente —p. ej. horneados desde la copia mejorada y
/// abandonados sin guardar— aunque el registro en memoria nazca vacío y los
/// archivos existan. Cabecera ausente o ilegible también cuenta como obsoleto.
/// Sin archivos no hay nada que invalidar (`false`): los tiers que falten ya
/// los calcula `missing_upper_tiers`.
pub fn tier_headers_stale(
    dir: &Path,
    model_id: &str,
    source_size: u64,
    source_mtime_secs: u64,
    current_importer_version: u16,
) -> bool {
    let mut candidates: Vec<PathBuf> = available_tier_assets(dir, model_id)
        .into_iter()
        .map(|(_, path)| path)
        .collect();
    let full_chain = dir.join(format!("{model_id}.raiasset"));
    if full_chain.is_file() {
        candidates.push(full_chain);
    }
    candidates.iter().any(
        |path| match super::super::load::read_raiasset_header(path) {
            Some(header) => {
                header.source_size != source_size
                    || header.source_mtime_secs != source_mtime_secs
                    || header.importer_version < current_importer_version
            }
            None => true,
        },
    )
}

pub fn relative_source_manifest_path(basename: &str) -> String {
    format!("source/models/{basename}")
}

pub fn raiasset_path_for_id(model_id: &str) -> PathBuf {
    imported_models_dir().join(format!("{model_id}.raiasset"))
}

pub fn resolve_raiasset_on_disk(extract_dir: &Path, model_id: &str) -> PathBuf {
    if extract_dir.as_os_str().is_empty() {
        raiasset_path_for_id(model_id)
    } else {
        extract_dir.join(relative_raiasset_manifest_path(model_id))
    }
}

/// Resuelve `resources.models[].asset` (relativo al extract dir) a path en disco.
/// Acepta rutas globales (`imported/models/{id}.raiasset`) y por escena
/// (`scene-{id}/assets/{id}.raiasset`); ver `Save_Proyect_Model.yaml`.
pub fn resolve_manifest_asset_path(asset: &str, extract_dir: &Path, model_id: &str) -> PathBuf {
    let normalized = normalize_source_key(asset);
    let candidate = if !asset.is_empty() && !Path::new(asset).is_absolute() {
        if extract_dir.as_os_str().is_empty() {
            // Sin extract dir (sesión sin proyecto): los imports nuevos viven en temp.
            if normalized.starts_with("imported/") {
                raiasset_path_for_id(model_id)
            } else {
                std::env::temp_dir().join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
            }
        } else {
            extract_dir.join(asset.replace('/', std::path::MAIN_SEPARATOR_STR))
        }
    } else if Path::new(asset).is_absolute() {
        PathBuf::from(asset)
    } else {
        resolve_raiasset_on_disk(extract_dir, model_id)
    };
    if candidate.is_file() {
        return candidate;
    }
    // Un proyecto guarda la ruta sin tier (`imported/models/{id}.raiasset`); el
    // asset real es `<id>_t<lado>.raiasset`. Se devuelve cualquiera que exista y
    // el motor elige después el del tier activo.
    let dir = candidate
        .parent()
        .filter(|dir| dir.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(imported_models_dir);
    available_tier_assets(&dir, model_id)
        .into_iter()
        .map(|(_, path)| path)
        .next()
        .unwrap_or(candidate)
}

pub fn source_models_dir() -> PathBuf {
    rai_engine_core::startup_config::extract_dir()
        .map(PathBuf::from)
        .map(|p| p.join("source").join("models"))
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join("rai-engine-source")
                .join("models")
        })
}

/// Copia el archivo fuente a `source/models/` (solo sesión de editor con extract dir).
pub fn mirror_source_file(source_path: &Path) -> Option<PathBuf> {
    rai_engine_core::startup_config::extract_dir()?;
    let dir = source_models_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let name = source_path.file_name()?.to_os_string();
    let dest = dir.join(name);
    std::fs::copy(source_path, &dest).ok()?;
    Some(dest)
}

#[cfg(test)]
mod tests {
    use super::generate_model_id;

    #[test]
    fn a_model_id_depends_only_on_its_source_path() {
        let first = generate_model_id("C:/models/hero.glb");
        assert_eq!(first, generate_model_id("C:/models/hero.glb"));
        assert_ne!(first, generate_model_id("C:/models/other.glb"));
        assert!(first.starts_with("model_"));
    }
}
