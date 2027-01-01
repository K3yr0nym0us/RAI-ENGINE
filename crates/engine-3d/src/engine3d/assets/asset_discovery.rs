//! Auto-descubrimiento de modelos colocados en `models-library/<categoría>/...`
//! y limpieza de fuentes tras un bake en la app instalada.
//!
//! Reglas:
//! - La categoría es la primera carpeta bajo `models-library` y debe ser válida
//!   (`normalize_model_library_category`).
//! - Se ignoran por completo las carpetas `packs/` o con `pack.json` (sus piezas
//!   no son modelos individuales; los packs se registran con `MODEL_PACKS`).
//! - Se evita duplicar los modelos bundled conocidos (jugador, raptor, armas y
//!   los 13 modelos de entorno).
//! - Se descubren fuentes `.glb`/`.gltf` y `.raiasset` sueltos (app instalada
//!   tras borrar las fuentes).
//! - El borrado de fuentes solo ocurre en layout instalado; en dev nunca se toca
//!   ningún archivo de assets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

use crate::engine3d::engine::State;

use super::bundled::{BundledBakeState, bundled_bake_header_state, bundled_bake_importer_version};
use super::bundled_environment_models::ENVIRONMENT_MODELS;
use super::registry::{
    ImportedModelEntry, ModelPackRecord, generate_model_id, imported_models_dir, is_pack_sidecar,
    load_pack_record, normalize_source_key, pack_part_asset_name, pack_part_infos, pick_tier_asset,
    source_fingerprint,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveredModel {
    pub name: String,
    pub category: String,
    /// Fuente `.glb`/`.gltf` si existe; `None` para un `.raiasset` suelto.
    pub source: Option<PathBuf>,
    /// `.raiasset` existente y reutilizable (adyacente a la fuente o suelto).
    pub raiasset: Option<PathBuf>,
    /// Registro de pack persistido junto a la fuente/modelo instalado.
    pub pack: Option<ModelPackRecord>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DiscoveryStats {
    pub ready: usize,
    pub started: usize,
    pub skipped_duplicates: usize,
}

pub(super) fn extension_is(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|wanted| extension.eq_ignore_ascii_case(wanted))
        })
}

fn path_key(path: &Path) -> String {
    normalize_source_key(path.to_string_lossy().as_ref()).to_ascii_lowercase()
}

fn model_key(path: &Path) -> String {
    normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(
            &path.to_string_lossy(),
        )
        .as_str(),
    )
}

fn display_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty());
    match stem {
        Some(stem) => stem.to_string(),
        None => path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("Model")
            .to_string(),
    }
}

fn known_bundled_sources(models_dir: &Path) -> HashSet<String> {
    let mut paths = Vec::new();
    for model in &ENVIRONMENT_MODELS {
        paths.push(models_dir.join(model.source));
    }
    paths.push(models_dir.join(rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_SOURCE));
    paths.push(models_dir.join(super::raptor_bake::DEMO_RAPTOR_GLB));
    for model in super::weapon_demo_models::WEAPON_DEMO_MODELS {
        paths.push(models_dir.join(model.glb));
    }
    paths.iter().map(|path| path_key(path)).collect()
}

fn known_bundled_raiassets(models_dir: &Path) -> HashSet<String> {
    let mut paths = Vec::new();
    for model in &ENVIRONMENT_MODELS {
        let source = models_dir.join(model.source);
        paths.push(source.with_extension("raiasset"));
        if let Some(parent) = source.parent() {
            paths.push(parent.join(model.raiasset));
        }
    }
    let player = models_dir.join(rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_SOURCE);
    paths.push(player.with_extension("raiasset"));
    if let Some(parent) = player.parent() {
        paths.push(parent.join(rai_engine_core::bundled_models::DEFAULT_PLAY_CHARACTER_RAIASSET));
    }
    let raptor = models_dir.join(super::raptor_bake::DEMO_RAPTOR_GLB);
    paths.push(raptor.with_extension("raiasset"));
    if let Some(parent) = raptor.parent() {
        paths.push(parent.join(super::raptor_bake::DEMO_RAPTOR_RAIASSET));
    }
    for model in super::weapon_demo_models::WEAPON_DEMO_MODELS {
        let source = models_dir.join(model.glb);
        paths.push(source.with_extension("raiasset"));
        if let Some(parent) = source.parent() {
            paths.push(parent.join(model.raiasset));
        }
    }
    paths.iter().map(|path| path_key(path)).collect()
}

fn collect_category_files(
    dir: &Path,
    sources: &mut Vec<PathBuf>,
    raiassets: &mut Vec<PathBuf>,
    sidecars: &mut Vec<PathBuf>,
) {
    // Un directorio de pack no aporta modelos individuales: todo su subárbol se
    // ignora (las piezas del pack las conoce `spawn_model_pack`).
    if dir.join("pack.json").is_file() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("packs")
            {
                continue;
            }
            collect_category_files(&path, sources, raiassets, sidecars);
        } else if file_type.is_file() {
            if extension_is(&path, &["glb", "gltf"]) {
                sources.push(path);
            } else if extension_is(&path, &["raiasset"]) {
                raiassets.push(path);
            } else if is_pack_sidecar(&path) {
                sidecars.push(path);
            }
        }
    }
}

/// Escaneo puro de `models-library/<categoría>/...` sin tocar el `State`.
pub(crate) fn discover_models_in(models_dir: &Path) -> Vec<DiscoveredModel> {
    let mut discovered = Vec::new();
    if !models_dir.is_dir() {
        return discovered;
    }
    let bundled_sources = known_bundled_sources(models_dir);
    let bundled_raiassets = known_bundled_raiassets(models_dir);

    let Ok(entries) = std::fs::read_dir(models_dir) else {
        return discovered;
    };
    let mut categories: Vec<_> = entries.flatten().collect();
    categories.sort_by_key(|entry| entry.file_name());
    for entry in categories {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let raw_category = entry.file_name().to_string_lossy().into_owned();
        let Some(category) =
            crate::engine3d::ipc::normalize_model_library_category(Some(raw_category.as_str()))
        else {
            log::warn!(
                "[Assets] Carpeta de categoría desconocida en models-library ignorada: '{raw_category}'"
            );
            continue;
        };
        let category_dir = entry.path();
        let mut sources = Vec::new();
        let mut raiassets = Vec::new();
        let mut sidecars = Vec::new();
        collect_category_files(&category_dir, &mut sources, &mut raiassets, &mut sidecars);

        let mut consumed_raiassets: HashSet<String> = HashSet::new();
        let mut record_by_source: HashMap<String, ModelPackRecord> = HashMap::new();
        let mut sidecar_records: Vec<(PathBuf, ModelPackRecord)> = Vec::new();
        for sidecar in sidecars {
            let Some(record) = load_pack_record(&sidecar) else {
                log::warn!(
                    "[Assets] descriptor de pack inválido ignorado: {}",
                    sidecar.display()
                );
                continue;
            };
            let base = sidecar
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| category_dir.clone());
            for part in &record.parts {
                let asset_name = part
                    .asset
                    .clone()
                    .unwrap_or_else(|| pack_part_asset_name(&part.model_id));
                consumed_raiassets.insert(path_key(&base.join(asset_name)));
            }
            let source = PathBuf::from(&record.source_path);
            let stem = source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("model");
            consumed_raiassets.insert(path_key(&source.with_extension("raiasset")));
            consumed_raiassets.insert(path_key(&base.join(format!("{stem}.raiasset"))));
            record_by_source.insert(path_key(&source), record.clone());
            sidecar_records.push((sidecar, record));
        }

        let mut loose_raiassets: HashMap<String, PathBuf> = raiassets
            .into_iter()
            .filter(|path| !consumed_raiassets.contains(&path_key(path)))
            .map(|path| (path_key(&path), path))
            .collect();

        for source in sources {
            let adjacent = source.with_extension("raiasset");
            let adjacent_key = path_key(&adjacent);
            let consumed = loose_raiassets.remove(&adjacent_key).is_some();
            let adjacent_exists = consumed || adjacent.is_file();
            let raiasset = (adjacent_exists
                && bundled_bake_header_state(&adjacent, &source) == BundledBakeState::Reuse)
                .then_some(adjacent);

            // Los bundled conservan su propio registro (nombre/ID estables).
            if bundled_sources.contains(&path_key(&source)) {
                continue;
            }
            let pack = record_by_source.get(&path_key(&source)).cloned();
            discovered.push(DiscoveredModel {
                name: display_name(&source),
                category: category.clone(),
                source: Some(source),
                raiasset,
                pack,
            });
        }

        let mut remaining: Vec<_> = loose_raiassets.into_values().collect();
        remaining.sort_by_key(|path| path_key(path));
        for raiasset in remaining {
            if bundled_raiassets.contains(&path_key(&raiasset)) {
                continue;
            }
            // Sin fuente no hay huella que comparar: basta cabecera legible y
            // versión actual del importador.
            if bundled_bake_header_state(&raiasset, Path::new("")) != BundledBakeState::Reuse {
                log::warn!(
                    "[Assets] .raiasset suelto no reutilizable ignorado: {}",
                    raiasset.display()
                );
                continue;
            }
            discovered.push(DiscoveredModel {
                name: display_name(&raiasset),
                category: category.clone(),
                source: None,
                raiasset: Some(raiasset),
                pack: None,
            });
        }

        // App instalada sin fuente: el descriptor `<stem>.pack.json` + los
        // `.raiasset` persistidos reconstruyen el pack y sus variantes.
        for (sidecar, record) in &sidecar_records {
            let source = PathBuf::from(&record.source_path);
            let source_key = path_key(&source);
            if source.is_file() || bundled_sources.contains(&source_key) {
                continue;
            }
            let base = sidecar
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| category_dir.clone());
            let stem = source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("model");
            let mut candidates = vec![
                base.join(format!("{stem}.raiasset")),
                source.with_extension("raiasset"),
            ];
            if let Some((_, path)) =
                pick_tier_asset(&imported_models_dir(), &record.model_id, u32::MAX)
            {
                candidates.push(path);
            }
            let parent_asset = candidates.into_iter().find(|candidate| {
                candidate.is_file()
                    && bundled_bake_header_state(candidate, Path::new(""))
                        == BundledBakeState::Reuse
            });
            let Some(raiasset) = parent_asset else {
                continue;
            };
            let pack_category = record
                .category
                .as_deref()
                .and_then(|raw| crate::engine3d::ipc::normalize_model_library_category(Some(raw)))
                .unwrap_or_else(|| category.clone());
            discovered.push(DiscoveredModel {
                name: record.name.clone(),
                category: pack_category,
                source: None,
                raiasset: Some(raiasset),
                pack: Some(record.clone()),
            });
        }
    }
    discovered.sort_by(|a, b| {
        (a.category.as_str(), a.name.as_str(), a.source.as_deref()).cmp(&(
            b.category.as_str(),
            b.name.as_str(),
            b.source.as_deref(),
        ))
    });
    discovered
}

/// Descubre y registra los modelos de `models-library`: los que ya tienen un
/// `.raiasset` válido quedan `Ready`; los que solo tienen fuente arrancan el
/// bake asíncrono normal (nunca bloquea el hilo del motor).
pub(crate) fn discover_and_register_models(state: &mut State, models_dir: &Path) -> DiscoveryStats {
    let mut stats = DiscoveryStats::default();
    for discovered in discover_models_in(models_dir) {
        let identity_path = if let Some(pack) = &discovered.pack {
            Path::new(&pack.source_path)
        } else {
            let Some(identity_path) = discovered
                .source
                .as_deref()
                .or(discovered.raiasset.as_deref())
            else {
                continue;
            };
            identity_path
        };
        let source_path = model_key(identity_path);
        if state.model_store.contains_key(&source_path)
            || state
                .imported_model_registry
                .get_by_source_path(&source_path)
                .is_some()
        {
            stats.skipped_duplicates += 1;
            continue;
        }
        let category = Some(discovered.category.clone());
        let model_id = discovered
            .pack
            .as_ref()
            .map(|pack| pack.model_id.clone())
            .unwrap_or_else(|| generate_model_id(&source_path));
        let pack_parts = discovered
            .pack
            .as_ref()
            .map(pack_part_infos)
            .unwrap_or_default();
        let is_pack = discovered.pack.is_some();

        // Reutiliza también un bake por tiers de la caché de importados si su
        // cabecera es actual para esta fuente.
        let ready_raiasset = discovered.raiasset.clone().or_else(|| {
            let source = discovered.source.as_deref()?;
            let (_, cached) = pick_tier_asset(
                &imported_models_dir(),
                &model_id,
                state.graphics_texture_tier.max_dimension(),
            )?;
            (cached.is_file()
                && bundled_bake_header_state(&cached, source) == BundledBakeState::Reuse)
                .then_some(cached)
        });

        if let Some(raiasset) = ready_raiasset {
            let (size, mtime) = discovered
                .source
                .as_deref()
                .map(source_fingerprint)
                .unwrap_or((0, 0));
            state.imported_model_registry.insert(ImportedModelEntry {
                model_id: model_id.clone(),
                name: discovered.name.clone(),
                category: category.clone(),
                state: AssetState::Ready,
                raiasset_path: raiasset.clone(),
                source_path: source_path.clone(),
                source_size: size,
                source_mtime_secs: mtime,
                importer_version: bundled_bake_importer_version(&raiasset),
            });
            state.model_store.insert(
                source_path.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: discovered.name.clone(),
                    category: category.clone(),
                    model_id: Some(model_id.clone()),
                    raiasset_path: Some(raiasset.to_string_lossy().into_owned()),
                    is_pack,
                    pack_parts: pack_parts.clone(),
                    ..Default::default()
                },
            );
            if discovered.source.is_some() || discovered.pack.is_some() {
                state.ensure_model_pack(
                    &source_path,
                    &model_id,
                    &discovered.name,
                    category.as_deref(),
                    Some(&raiasset),
                    discovered.pack.clone(),
                );
            }
            stats.ready += 1;
        } else if discovered.source.is_some() {
            // Fila visible desde ya; el pipeline normal rellena estado/raiasset y
            // emite `ModelAssetImported` + `models_list` al terminar el bake.
            state.model_store.insert(
                source_path.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: discovered.name.clone(),
                    category,
                    model_id: Some(source_path.clone()),
                    raiasset_path: None,
                    is_pack,
                    pack_parts,
                    ..Default::default()
                },
            );
            state.start_imported_model_pipeline(
                &source_path,
                &discovered.name,
                Some(discovered.category.as_str()),
            );
            stats.started += 1;
        }
    }
    stats
}

pub(super) fn copy_file_atomic(from: &Path, to: &Path) -> Result<(), String> {
    let temp = to.with_extension("raiasset.tmp");
    std::fs::copy(from, &temp)
        .map_err(|error| format!("copia a {} falló: {error}", temp.display()))?;
    if to.exists() {
        let _ = std::fs::remove_file(to);
    }
    if let Err(error) = std::fs::rename(&temp, to) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("rename a {} falló: {error}", to.display()));
    }
    Ok(())
}

pub(super) fn contains_model_source(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            if contains_model_source(&path) {
                return true;
            }
        } else if extension_is(&path, &["glb", "gltf"]) {
            return true;
        }
    }
    false
}

pub(super) fn remove_bin_resources(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            remove_bin_resources(&path);
        } else if extension_is(&path, &["bin"]) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn clean_texture_files(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            clean_texture_files(&path);
            // Solo borra si quedó vacía: licencias u otros archivos protegidos
            // mantienen el directorio intacto.
            let _ = std::fs::remove_dir(&path);
        } else if extension_is(
            &path,
            &[
                "png", "jpg", "jpeg", "webp", "bmp", "tga", "ktx2", "dds", "exr", "hdr",
            ],
        ) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub(super) fn remove_textures_dirs(model_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(model_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir()
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("textures")
        {
            let path = entry.path();
            clean_texture_files(&path);
            let _ = std::fs::remove_dir(&path);
        }
    }
}

pub(super) fn path_has_pack_manifest(path: &Path, models_dir: &Path) -> bool {
    let mut current = Some(path);
    while let Some(dir) = current {
        if dir.join("pack.json").is_file() {
            return true;
        }
        if dir == models_dir {
            break;
        }
        current = dir.parent().filter(|parent| parent.starts_with(models_dir));
    }
    false
}

/// Núcleo puro de la decisión de borrado (testeable con layouts temporales).
///
/// Devuelve `Ok(true)` si borró la fuente; `Ok(false)` si el layout no era
/// instalado o la ruta no es un modelo limpiable.
pub(crate) fn cleanup_source_after_bake_in(
    source: &Path,
    raiasset: &Path,
    models_dir: &Path,
    dev_models_dir: &Path,
    build_dir: Option<&Path>,
    exe_parent: Option<&Path>,
) -> Result<bool, String> {
    if !super::bundled::is_installed_models_dir_in(
        models_dir,
        dev_models_dir,
        build_dir,
        exe_parent,
    ) {
        return Ok(false);
    }
    if !source.is_file() || !extension_is(source, &["glb", "gltf"]) {
        return Ok(false);
    }
    let source = std::fs::canonicalize(source)
        .map_err(|error| format!("no se pudo resolver {}: {error}", source.display()))?;
    let models_dir = std::fs::canonicalize(models_dir)
        .map_err(|error| format!("no se pudo resolver {}: {error}", models_dir.display()))?;
    let Ok(relative) = source.strip_prefix(&models_dir) else {
        return Ok(false);
    };
    let components: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    // <categoría>/<archivo>: como mínimo dos componentes.
    if components.len() < 2 {
        return Ok(false);
    }
    if crate::engine3d::ipc::normalize_model_library_category(Some(components[0].as_str()))
        .is_none()
    {
        return Ok(false);
    }
    if components
        .iter()
        .any(|component| component.as_str() == "packs")
    {
        return Ok(false);
    }
    let Some(model_dir) = source.parent() else {
        return Ok(false);
    };
    if path_has_pack_manifest(model_dir, &models_dir) {
        return Ok(false);
    }

    // Persiste el bake junto a la fuente antes de eliminarla: en la app
    // instalada el `.raiasset` adyacente lo redescubre el siguiente arranque.
    let raiasset_canon = std::fs::canonicalize(raiasset)
        .map_err(|error| format!("no se pudo resolver {}: {error}", raiasset.display()))?;
    let Some(stem) = source.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(false);
    };
    let persisted = model_dir.join(format!("{stem}.raiasset"));
    let same_target = persisted.exists()
        && std::fs::canonicalize(&persisted)
            .map(|path| path == raiasset_canon)
            .unwrap_or(false);
    if !same_target {
        copy_file_atomic(&raiasset_canon, &persisted)?;
    }
    if bundled_bake_header_state(&persisted, &source) != BundledBakeState::Reuse {
        if !same_target {
            let _ = std::fs::remove_file(&persisted);
        }
        return Err(
            "el .raiasset persistido no es reutilizable; se conserva la fuente".to_string(),
        );
    }

    std::fs::remove_file(&source)
        .map_err(|error| format!("no se pudo borrar {}: {error}", source.display()))?;
    log::info!(
        "[Assets] Fuente eliminada tras bake en app instalada: {}",
        source.display()
    );

    // Recursos propios solo en la carpeta dedicada del modelo y si no comparte
    // carpeta con otra fuente (nunca .txt/.json/raiasset ni archivos ajenos).
    let dedicated_model_folder = components.len() >= 3;
    if dedicated_model_folder && !contains_model_source(model_dir) {
        remove_bin_resources(model_dir);
        remove_textures_dirs(model_dir);
    }
    Ok(true)
}

/// Entrada de runtime: se llama desde el hilo de importación tras escribir el
/// `.raiasset`. En dev es un no-op.
pub(crate) fn cleanup_installed_source_after_bake(source: &Path, raiasset: &Path) {
    let Some(models_dir) = super::bundled::resolve_engine_models_dir() else {
        return;
    };
    if !super::bundled::is_installed_models_dir(&models_dir) {
        return;
    }
    let dev_models_dir = super::bundled::dev_checkout_models_dir();
    let build_dir = rai_engine_core::startup_config::build_dir();
    let exe = std::env::current_exe().ok();
    let exe_parent = exe.as_deref().and_then(Path::parent);
    if let Err(error) = cleanup_source_after_bake_in(
        source,
        raiasset,
        &models_dir,
        &dev_models_dir,
        build_dir.as_deref(),
        exe_parent,
    ) {
        log::warn!(
            "[Assets] No se pudo limpiar la fuente {} tras el bake: {error}",
            source.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(path, bytes).expect("write file");
    }

    fn write_minimal_raiasset(path: &Path, source_size: u64) {
        use rai_engine_core::assets::{
            BakeInput, BakeMeshPart, SourceExt, StaticMeshVertex, write_raiasset_atomic,
        };

        let vertex = StaticMeshVertex {
            position: [0.0, 1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            tangent: [1.0, 0.0, 0.0, 1.0],
        };
        let input = BakeInput {
            category: 2,
            source_ext: SourceExt::Glb,
            source_size,
            source_mtime_secs: 0,
            source_sha256: None,
            bake_tier: 0,
            textures: Vec::new(),
            materials: Vec::new(),
            editor_parts: vec![BakeMeshPart {
                part_index: 0,
                material_index: 0,
                forward_xz: [0.0, 1.0],
                local_bounds: ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]),
                vertices: vec![vertex],
                indices: vec![0],
                lods: [None, None],
            }],
            play_parts: None,
            skinned_parts: None,
            skeleton: None,
            clips: Vec::new(),
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create cache parent dirs");
        }
        write_raiasset_atomic(path, &input).expect("write minimal raiasset");
    }

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "rai_asset_discovery_{label}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp root");
        root
    }

    fn find_by_name<'a>(entries: &'a [DiscoveredModel], name: &str) -> Option<&'a DiscoveredModel> {
        entries.iter().find(|entry| entry.name.as_str() == name)
    }

    #[test]
    fn discovery_uses_category_folder_subfolders_and_skips_packs_and_bundled() {
        let root = temp_root("scan");
        let models = root.join("models-library");

        // Bundled conocido: no debe redescubrirse.
        write_file(
            &models.join("environment/anthurium_botany_01/anthurium_botany_01_4k.gltf"),
            b"bundled",
        );
        let anthurium_raiasset =
            models.join("environment/anthurium_botany_01/anthurium_botany_01_4k.raiasset");
        write_minimal_raiasset(&anthurium_raiasset, 7);
        // Custom en subcarpeta profunda.
        write_file(
            &models.join("environment/nombre_modelo/archivo.gltf"),
            b"gltf",
        );
        write_file(&models.join("environment/sub/nested/modelo.glb"), b"glb");
        write_file(&models.join("weapon/nueva_espada.glb"), b"glb");
        // Categoría inválida: ignorada.
        write_file(&models.join("misc/no_valido.glb"), b"glb");
        // Packs: cualquier cosa dentro de un directorio con pack.json se ignora.
        write_file(&models.join("environment/packs/kenney/pack.json"), b"{}");
        write_file(&models.join("environment/packs/kenney/parte.glb"), b"glb");
        write_file(&models.join("environment/mi_pack/pack.json"), b"{}");
        write_file(&models.join("environment/mi_pack/pieza.glb"), b"glb");
        // Fuente con .raiasset adyacente válido.
        let shared_source = models.join("object/shared_model.gltf");
        write_file(&shared_source, b"shared");
        write_minimal_raiasset(
            &models.join("object/shared_model.raiasset"),
            std::fs::metadata(&shared_source).expect("metadata").len(),
        );
        // Fuente con .raiasset adyacente obsoleto: no se reutiliza ni se suelta.
        let stale_source = models.join("object/stale_model.gltf");
        write_file(&stale_source, b"stale");
        write_minimal_raiasset(
            &models.join("object/stale_model.raiasset"),
            std::fs::metadata(&stale_source).expect("metadata").len() + 1,
        );
        // .raiasset suelto sin fuente.
        write_minimal_raiasset(&models.join("animal/suelto.raiasset"), 0);

        let entries = discover_models_in(&models);

        let nested = find_by_name(&entries, "archivo").expect("custom model in subfolder");
        assert_eq!(nested.category, "environment");
        assert_eq!(
            nested.source.as_deref(),
            Some(
                models
                    .join("environment/nombre_modelo/archivo.gltf")
                    .as_path()
            )
        );
        assert_eq!(nested.raiasset, None);

        let nested2 = find_by_name(&entries, "modelo").expect("custom model nested deeper");
        assert_eq!(nested2.category, "environment");

        let sword = find_by_name(&entries, "nueva_espada").expect("weapon in category folder");
        assert_eq!(sword.category, "weapon");

        let shared =
            find_by_name(&entries, "shared_model").expect("source paired with adjacent raiasset");
        assert_eq!(shared.category, "object");
        assert_eq!(
            shared.raiasset.as_deref(),
            Some(models.join("object/shared_model.raiasset").as_path())
        );

        let stale = find_by_name(&entries, "stale_model")
            .expect("stale adjacent still yields source entry");
        assert_eq!(stale.raiasset, None);

        let loose = find_by_name(&entries, "suelto").expect("loose raiasset without source");
        assert_eq!(loose.category, "animal");
        assert_eq!(loose.source, None);
        assert_eq!(
            loose.raiasset.as_deref(),
            Some(models.join("animal/suelto.raiasset").as_path())
        );

        // Nada de packs, categoría inválida ni bundled duplicado.
        assert!(entries.iter().all(|entry| entry.name != "parte"));
        assert!(entries.iter().all(|entry| entry.name != "pieza"));
        assert!(entries.iter().all(|entry| entry.name != "no_valido"));
        assert!(
            entries
                .iter()
                .all(|entry| entry.name != "anthurium_botany_01_4k")
        );
        // Adjunto obsoleto no aparece como suelto aparte.
        assert!(
            !entries
                .iter()
                .any(|entry| entry.source.is_none() && entry.name == "stale_model")
        );
        assert_eq!(entries.len(), 6);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn installed_layout_cleanup_removes_source_and_own_resources_but_keeps_raiasset() {
        let root = temp_root("cleanup_installed");
        let dev_models = root.join("repo/assets/models-library");
        let exe_parent = root.join("dist");
        let models = exe_parent.join("models-library");
        let source = models.join("environment/my_model/my_model.gltf");
        write_file(&source, b"gltf source bytes");
        write_file(&models.join("environment/my_model/my_model.bin"), b"bin");
        write_file(
            &models.join("environment/my_model/textures/albedo.png"),
            b"png",
        );
        write_file(
            &models.join("environment/my_model/my_model.LICENSE.txt"),
            b"license",
        );
        let cache_raiasset = root.join("cache/model_t1024.raiasset");
        write_minimal_raiasset(&cache_raiasset, b"gltf source bytes".len() as u64);

        let removed = cleanup_source_after_bake_in(
            &source,
            &cache_raiasset,
            &models,
            &dev_models,
            None,
            Some(&exe_parent),
        )
        .expect("cleanup installed");
        assert!(removed);
        assert!(!source.exists(), "la fuente se borra solo en instalada");
        assert!(!models.join("environment/my_model/my_model.bin").exists());
        assert!(!models.join("environment/my_model/textures").exists());
        assert!(
            models
                .join("environment/my_model/my_model.LICENSE.txt")
                .is_file(),
            "las licencias no se tocan"
        );
        assert!(
            cache_raiasset.is_file(),
            "la caché del .raiasset se conserva"
        );
        assert!(
            models
                .join("environment/my_model/my_model.raiasset")
                .is_file(),
            "el .raiasset persistido junto a la fuente permanece"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dev_layout_never_deletes_or_persists_assets() {
        let root = temp_root("cleanup_dev");
        let dev_models = root.join("repo/assets/models-library");
        let source = dev_models.join("environment/dev_model/dev_model.gltf");
        write_file(&source, b"dev source");
        write_file(
            &dev_models.join("environment/dev_model/dev_model.bin"),
            b"bin",
        );
        write_file(
            &dev_models.join("environment/dev_model/textures/albedo.png"),
            b"png",
        );
        let cache_raiasset = root.join("cache/model_t1024.raiasset");
        write_minimal_raiasset(&cache_raiasset, b"dev source".len() as u64);

        let removed = cleanup_source_after_bake_in(
            &source,
            &cache_raiasset,
            &dev_models,
            &dev_models,
            None,
            Some(&root.join("dist")),
        )
        .expect("dev cleanup decision");
        assert!(!removed);
        assert!(source.is_file(), "en dev nunca se borra la fuente");
        assert!(
            dev_models
                .join("environment/dev_model/dev_model.bin")
                .is_file()
        );
        assert!(
            dev_models
                .join("environment/dev_model/textures/albedo.png")
                .is_file()
        );
        assert!(
            !dev_models
                .join("environment/dev_model/dev_model.raiasset")
                .exists(),
            "en dev tampoco se escribe el .raiasset junto a la fuente"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_preserves_shared_resources_pack_files_and_category_root_files() {
        let root = temp_root("cleanup_shared");
        let dev_models = root.join("repo/assets/models-library");
        let exe_parent = root.join("dist");
        let models = exe_parent.join("models-library");

        // Dos modelos en la misma carpeta: no deben borrarse recursos compartidos.
        let first = models.join("environment/shared/one.gltf");
        let second = models.join("environment/shared/two.gltf");
        write_file(&first, b"one");
        write_file(&second, b"two");
        write_file(&models.join("environment/shared/shared.bin"), b"bin");
        write_file(&models.join("environment/shared/textures/tex.png"), b"png");
        let cache = root.join("cache/one.raiasset");
        write_minimal_raiasset(&cache, 3);
        assert!(
            cleanup_source_after_bake_in(
                &first,
                &cache,
                &models,
                &dev_models,
                None,
                Some(&exe_parent),
            )
            .expect("shared cleanup")
        );
        assert!(!first.exists());
        assert!(second.is_file());
        assert!(models.join("environment/shared/shared.bin").is_file());
        assert!(models.join("environment/shared/textures/tex.png").is_file());

        // Pack: ni fuente ni manifiesto se tocan.
        let pack_source = models.join("environment/pack_dir/part.glb");
        write_file(&pack_source, b"part");
        write_file(&models.join("environment/pack_dir/pack.json"), b"{}");
        let pack_cache = root.join("cache/part.raiasset");
        write_minimal_raiasset(&pack_cache, 4);
        assert!(
            !cleanup_source_after_bake_in(
                &pack_source,
                &pack_cache,
                &models,
                &dev_models,
                None,
                Some(&exe_parent),
            )
            .expect("pack cleanup")
        );
        assert!(pack_source.is_file());
        assert!(models.join("environment/pack_dir/pack.json").is_file());

        // Fuente directa en la raíz de categoría: se borra la fuente pero no
        // recursos hermanos potencialmente compartidos.
        let root_source = models.join("weapon/root_model.glb");
        write_file(&root_source, b"root");
        write_file(&models.join("weapon/shared.bin"), b"bin");
        let root_cache = root.join("cache/root_model.raiasset");
        write_minimal_raiasset(&root_cache, 4);
        assert!(
            cleanup_source_after_bake_in(
                &root_source,
                &root_cache,
                &models,
                &dev_models,
                None,
                Some(&exe_parent),
            )
            .expect("root category cleanup")
        );
        assert!(!root_source.exists());
        assert!(models.join("weapon/shared.bin").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }
}
