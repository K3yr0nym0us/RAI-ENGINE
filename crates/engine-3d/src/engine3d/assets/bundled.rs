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

/// Versión real con la que se horneó el `.raiasset` empaquetado.
///
/// No se puede sellar con `RAI_IMPORTER_VERSION`: la entrada quedaba como
/// «actual» aunque el archivo fuera de una versión anterior y el rehorneo de
/// [`ensure_bundled_default_player_model`] nunca se disparaba.
fn bundled_bake_importer_version(raiasset_path: &Path) -> u16 {
    super::load::read_raiasset_header(raiasset_path).map_or(0, |header| header.importer_version)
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
        importer_version: bundled_bake_importer_version(&raiasset_path),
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
    log::debug!(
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

#[cfg(test)]
mod bake_load_tests {
    //! El `.raiasset` del jugador se sirve entero desde disco: cargarlo no puede
    //! volver a importar el FBX/GLB de origen.

    use super::*;
    use crate::engine3d::assets::bake::{bake_to_raiasset, build_bake_input};
    use crate::engine3d::assets::load::{load_raiasset_cpu, read_raiasset_header};
    use crate::engine3d::assets::test_log::{captured_lines, start_capture};
    use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

    #[test]
    fn shipped_player_bake_is_current() {
        // Si sube `RAI_IMPORTER_VERSION` hay que rehornear el asset empaquetado
        // (`bake_default_player_raiasset`): un bake viejo no se regenera solo.
        let path = engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_RAIASSET);
        let header = read_raiasset_header(&path).expect("cabecera del bake empaquetado");
        assert_eq!(
            header.importer_version,
            rai_engine_core::assets::RAI_IMPORTER_VERSION,
            "rehornea el jugador con bake_default_player_raiasset"
        );
    }

    #[test]
    fn player_bake_loads_from_disk_without_gltf_import() {
        let fbx = engine_models_dir_for_bake().join(DEFAULT_PLAY_CHARACTER_FBX);
        assert!(fbx.is_file(), "falta el FBX del jugador: {}", fbx.display());

        let (parts, anim_asset, play_parts) =
            preload_model_cpu_bundle(&fbx, ModelPreloadOptions::library(Some("character")))
                .expect("precarga del FBX del jugador");
        let input = build_bake_input(
            &fbx,
            Some("character"),
            &parts,
            play_parts.as_deref(),
            anim_asset.as_deref(),
        );
        let out =
            std::env::temp_dir().join(format!("rai_player_bake_{}.raiasset", std::process::id()));
        bake_to_raiasset(&out, &input).expect("bake del jugador");

        start_capture();
        let loaded = load_raiasset_cpu(&out).expect("carga del bake");
        let lines = captured_lines();
        let _ = std::fs::remove_file(&out);

        assert!(!loaded.editor_parts.is_empty());
        assert!(
            lines.iter().any(|line| line.contains("[raiasset]")),
            "sin línea [raiasset] no hay nada que demostrar: {lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("[GLTF]")),
            "el jugador se carga desde el .raiasset, sin reimportar: {lines:?}"
        );
    }
}
