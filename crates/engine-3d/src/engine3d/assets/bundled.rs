//! Modelos empaquetados con el binario del motor (jugador por defecto, etc.).

use std::path::{Path, PathBuf};

use rai_engine_core::assets::{AssetState, RAI_IMPORTER_VERSION};
use rai_engine_core::bundled_models::{
    DEFAULT_PLAY_CHARACTER_FBX, DEFAULT_PLAY_CHARACTER_MODEL_ID, DEFAULT_PLAY_CHARACTER_NAME,
    DEFAULT_PLAY_CHARACTER_RAIASSET,
};

use crate::engine3d::engine::State;

use super::registry::{ImportedModelEntry, normalize_source_key, source_fingerprint};

/// Carpeta `Models` junto al binario del motor (dev: `Engine/Models`, empaquetado: `resources/engine/Models`).
pub fn resolve_engine_models_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let parent = exe.parent()?;
    let packaged = parent.join("Models");
    if packaged.is_dir() {
        return Some(packaged);
    }
    let dev = parent.parent()?.parent()?.join("assets/Models");
    if dev.is_dir() {
        return Some(dev);
    }
    None
}

#[cfg_attr(not(test), allow(dead_code))]
fn engine_models_dir_for_bake() -> PathBuf {
    resolve_engine_models_dir()
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models"))
}

fn bundled_fbx_path() -> Option<PathBuf> {
    resolve_engine_models_dir().map(|d| d.join(DEFAULT_PLAY_CHARACTER_FBX))
}

fn bundled_raiasset_path() -> Option<PathBuf> {
    resolve_engine_models_dir().map(|d| d.join(DEFAULT_PLAY_CHARACTER_RAIASSET))
}

fn register_bundled_entry(state: &mut State, source_path: &str, raiasset_path: PathBuf) -> String {
    let model_id = DEFAULT_PLAY_CHARACTER_MODEL_ID.to_string();
    let (size, mtime) = source_fingerprint(Path::new(source_path));
    let category = Some("character".to_string());

    state.imported_model_registry.insert(ImportedModelEntry {
        model_id: model_id.clone(),
        name: DEFAULT_PLAY_CHARACTER_NAME.to_string(),
        category: category.clone(),
        state: AssetState::Ready,
        raiasset_path: raiasset_path.clone(),
        source_path: source_path.to_string(),
        source_size: size,
        source_mtime_secs: mtime,
        importer_version: RAI_IMPORTER_VERSION,
    });

    state.model_store.insert(
        source_path.to_string(),
        crate::engine3d::ipc::ModelStoreEntry {
            name: DEFAULT_PLAY_CHARACTER_NAME.to_string(),
            category,
            model_id: Some(model_id.clone()),
            raiasset_path: Some(raiasset_path.to_string_lossy().into_owned()),
        },
    );

    model_id
}

/// Registra y precarga el mesh base del jugador si aún no está en el registro.
/// Devuelve el `model_id` estable (`model_male_base_mesh`) cuando el asset existe en disco.
pub fn ensure_bundled_default_player_model(state: &mut State) -> Option<String> {
    let model_id = DEFAULT_PLAY_CHARACTER_MODEL_ID.to_string();
    if let Some(entry) = state.imported_model_registry.get(&model_id).cloned() {
        if entry.state == AssetState::Ready && entry.raiasset_path.is_file() {
            // Los `.raiasset` empaquetados no se re-hornean solos: sin esta
            // comprobación, un bake viejo sobrevive a cualquier cambio del
            // pipeline. Si la fuente sigue disponible, se regenera.
            if entry.importer_version < RAI_IMPORTER_VERSION
                && let Some(fbx_path) = bundled_fbx_path().filter(|p| p.is_file())
            {
                let source_key = normalize_source_key(fbx_path.to_string_lossy().as_ref());
                log::info!(
                    "Modelo base del jugador: bake v{} obsoleto (actual v{RAI_IMPORTER_VERSION}), \
                     re-horneando desde {}",
                    entry.importer_version,
                    fbx_path.display()
                );
                // Se quita la entrada obsoleta para que la nueva importación sea
                // dueña del id y esta rama no se repita en cada llamada.
                state.imported_model_registry.remove(&model_id);
                state.start_imported_model_pipeline(
                    &source_key,
                    DEFAULT_PLAY_CHARACTER_NAME,
                    Some("character"),
                );
                return state
                    .imported_model_registry
                    .model_id_for_path(&source_key)
                    .or(Some(model_id));
            }
            use crate::engine3d::config_3d::static_model_cache::play_character_cache_key;
            let play_key = play_character_cache_key(&model_id);
            let needs_gpu = !state.static_model_cache.contains_key(&model_id)
                && !state.static_model_cache.contains_key(&play_key)
                && !state.model_preload_inflight.contains(&model_id);
            if needs_gpu {
                state.enqueue_gpu_from_raiasset(
                    &model_id,
                    &entry.raiasset_path,
                    DEFAULT_PLAY_CHARACTER_NAME,
                    true,
                );
            }
        }
        return Some(model_id);
    }

    // El `.raiasset` ya contiene la malla, los materiales y, si existen, el
    // esqueleto y los clips: es la fuente de runtime.
    if let Some(raiasset_path) = bundled_raiasset_path().filter(|p| p.is_file()) {
        let source_key = normalize_source_key(raiasset_path.to_string_lossy().as_ref());
        let id = register_bundled_entry(state, &source_key, raiasset_path.clone());
        state.enqueue_gpu_from_raiasset(&id, &raiasset_path, DEFAULT_PLAY_CHARACTER_NAME, true);
        return Some(id);
    }

    // Fallback de desarrollo: solo si falta el bake, importar el FBX si existe.
    let Some(fbx_path) = bundled_fbx_path().filter(|p| p.is_file()) else {
        log::warn!("Modelo base del jugador no encontrado (.raiasset ni .fbx)");
        return None;
    };
    let source_key = normalize_source_key(fbx_path.to_string_lossy().as_ref());

    log::info!("Modelo base del jugador: importando FBX (sin .raiasset precocido)");
    state.start_imported_model_pipeline(
        &source_key,
        DEFAULT_PLAY_CHARACTER_NAME,
        Some("character"),
    );
    state
        .imported_model_registry
        .model_id_for_path(&source_key)
        .or(Some(model_id))
}

/// Precocina el `.raiasset` del jugador junto al FBX empaquetado (herramienta de mantenimiento).
#[cfg_attr(not(test), allow(dead_code))]
pub fn bake_default_player_raiasset_to_disk() -> Result<(), String> {
    use super::bake::{bake_to_raiasset, build_bake_input};
    use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

    let models_dir = engine_models_dir_for_bake();
    let fbx = models_dir.join(DEFAULT_PLAY_CHARACTER_FBX);
    let out = models_dir.join(DEFAULT_PLAY_CHARACTER_RAIASSET);
    if !fbx.is_file() {
        return Err(format!("FBX no encontrado: {}", fbx.display()));
    }

    let options = ModelPreloadOptions::library(Some("character"));
    let (parts, anim_asset, play_parts) = preload_model_cpu_bundle(&fbx, options)?;
    let input = build_bake_input(
        &fbx,
        Some("character"),
        &parts,
        play_parts.as_deref(),
        anim_asset.as_deref(),
    );
    bake_to_raiasset(&out, &input)?;
    log::info!(
        "Bake jugador base: {} ({} bytes)",
        out.display(),
        std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0)
    );
    Ok(())
}

#[cfg(test)]
pub mod bake_tests {
    use super::bake_default_player_raiasset_to_disk;

    /// Genera/actualiza el `.raiasset` del jugador base.
    /// `cargo test -p rai-engine bake_default_player_raiasset -- --ignored --nocapture`
    #[test]
    #[ignore = "herramienta de mantenimiento: precocina .raiasset del jugador base"]
    fn bake_default_player_raiasset() {
        bake_default_player_raiasset_to_disk().expect("bake jugador base");
    }
}
