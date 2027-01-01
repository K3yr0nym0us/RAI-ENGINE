//! Bake y carga del raptor de la demo de interacción.
//!
//! El raptor es el único modelo con skinning real del repo (el modelo del jugador
//! no tiene `Deformer`/`Cluster`/`BindPose`): su `.raiasset` guarda las dos
//! piezas skinned, el esqueleto y los clips. La carga de runtime usa el bake y
//! deja el GLB como fuente de rehorneo.

use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

use crate::engine3d::engine::State;

use super::registry::{ImportedModelEntry, normalize_source_key, source_fingerprint};

/// GLB de origen (fuente de rehorneo), versionado en `assets/models-library`.
pub const DEMO_RAPTOR_GLB: &str = "animal/pbr_velociraptor_animated.glb";
/// Bake empaquetado junto al GLB (nombre plano de caché).
pub const DEMO_RAPTOR_RAIASSET: &str = "pbr_velociraptor_animated.raiasset";
/// `model_id` estable con el que queda registrado el raptor.
pub const DEMO_RAPTOR_MODEL_ID: &str = "model_velociraptor_demo";

const DEMO_RAPTOR_NAME: &str = "Velociraptor";
/// Animal de escenario: no debe calentar la variante `::play_character` (~1,7 m).
const DEMO_RAPTOR_CATEGORY: &str = "animal";

fn engine_models_dir_for_bake() -> PathBuf {
    super::bundled::resolve_engine_models_dir().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
    })
}

fn register_raptor_entry(state: &mut State, source: &Path, raiasset: &Path) -> String {
    // La ruta fuente se guarda ya normalizada (`C:/…/pbr_velociraptor_animated.glb`):
    // `model_path_key` canonicaliza al consultar y así el alias coincide.
    let source_path = normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(
            &source.to_string_lossy(),
        )
        .as_str(),
    );
    let (size, mtime) = source_fingerprint(source);
    let category = Some(DEMO_RAPTOR_CATEGORY.to_string());

    state.imported_model_registry.insert(ImportedModelEntry {
        model_id: DEMO_RAPTOR_MODEL_ID.to_string(),
        name: DEMO_RAPTOR_NAME.to_string(),
        category: category.clone(),
        state: AssetState::Ready,
        raiasset_path: raiasset.to_path_buf(),
        source_path: source_path.clone(),
        source_size: size,
        source_mtime_secs: mtime,
        importer_version: super::bundled::bundled_bake_importer_version(raiasset),
    });

    state.model_store.insert(
        source_path,
        crate::engine3d::ipc::ModelStoreEntry {
            name: DEMO_RAPTOR_NAME.to_string(),
            category,
            model_id: Some(DEMO_RAPTOR_MODEL_ID.to_string()),
            raiasset_path: Some(raiasset.to_string_lossy().into_owned()),
            ..Default::default()
        },
    );

    DEMO_RAPTOR_MODEL_ID.to_string()
}

/// Registra el raptor apuntando a su `.raiasset` empaquetado.
///
/// Devuelve `true` si el runtime debe servir el bake. Al arrancar se verifica
/// el precocido (cabecera, versión y huella frente al GLB): si falta o no
/// sirve, se regenera una vez y se persiste (verify-or-generate compartido
/// con el jugador); solo si no hay fuente o el horneado falla devuelve
/// `false` y la carga cae al import normal del GLB.
pub fn ensure_demo_raptor_model(state: &mut State) -> bool {
    let models_dir = engine_models_dir_for_bake();
    let source = models_dir.join(DEMO_RAPTOR_GLB);

    if let Some(entry) = state
        .imported_model_registry
        .get(DEMO_RAPTOR_MODEL_ID)
        .cloned()
    {
        if entry.state == AssetState::Ready
            && super::bundled::bundled_bake_header_state(&entry.raiasset_path, &source)
                == super::bundled::BundledBakeState::Reuse
        {
            let source_key = normalize_source_key(
                crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                    &source.to_string_lossy(),
                )
                .as_str(),
            );
            let _ = state.ensure_model_pack(
                &source_key,
                DEMO_RAPTOR_MODEL_ID,
                DEMO_RAPTOR_NAME,
                Some(DEMO_RAPTOR_CATEGORY),
                Some(&entry.raiasset_path),
                None,
            );
            return true;
        }
        state.imported_model_registry.remove(DEMO_RAPTOR_MODEL_ID);
    }

    let Some(raiasset) = super::bundled::ensure_bundled_bake(
        &models_dir,
        DEMO_RAPTOR_GLB,
        DEMO_RAPTOR_RAIASSET,
        DEMO_RAPTOR_CATEGORY,
        &super::registry::imported_models_dir(),
    ) else {
        return false;
    };

    register_raptor_entry(state, &source, &raiasset);
    let source_key = normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(
            &source.to_string_lossy(),
        )
        .as_str(),
    );
    let _ = state.ensure_model_pack(
        &source_key,
        DEMO_RAPTOR_MODEL_ID,
        DEMO_RAPTOR_NAME,
        Some(DEMO_RAPTOR_CATEGORY),
        Some(&raiasset),
        None,
    );
    true
}

/// Precocina el `.raiasset` del raptor junto al GLB (herramienta de mantenimiento).
///
/// El bake incluye las piezas skinned, el esqueleto y los clips: la carga de
/// runtime no puede volver a parsear el GLB.
#[cfg_attr(not(test), allow(dead_code))]
pub fn bake_demo_raptor_raiasset_to_disk() -> Result<(), String> {
    let models_dir = engine_models_dir_for_bake();
    let glb = models_dir.join(DEMO_RAPTOR_GLB);
    let out = glb
        .parent()
        .unwrap_or(&models_dir)
        .join(DEMO_RAPTOR_RAIASSET);
    super::bundled::bake_model_source_to_raiasset(&glb, &out, DEMO_RAPTOR_CATEGORY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine3d::assets::load::{load_raiasset_cpu, read_raiasset_header};
    use crate::engine3d::assets::test_log::{captured_lines, start_capture};
    use rai_engine_core::assets::{AssetFlags, RAI_IMPORTER_VERSION};

    /// Genera/actualiza el `.raiasset` del raptor demo.
    /// `cargo test -p rai-engine-3d bake_demo_raptor_raiasset -- --ignored --nocapture`
    #[test]
    #[ignore = "herramienta de mantenimiento: precocina el .raiasset del raptor demo"]
    fn bake_demo_raptor_raiasset() {
        bake_demo_raptor_raiasset_to_disk().expect("bake del raptor demo");
    }

    /// Medición de mantenimiento: coste de importar el GLB frente a cargar el
    /// bake. `cargo test -p rai-engine-3d measure_raptor_load_paths -- --ignored --nocapture`
    #[test]
    #[ignore = "medición: import del GLB frente a carga del .raiasset"]
    fn measure_raptor_load_paths() {
        use std::time::Instant;

        use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

        let models_dir = engine_models_dir_for_bake();
        let glb = models_dir.join(DEMO_RAPTOR_GLB);
        let bake = glb
            .parent()
            .unwrap_or(&models_dir)
            .join(DEMO_RAPTOR_RAIASSET);

        let started = Instant::now();
        let (parts, anim_asset, _) = preload_model_cpu_bundle(
            &glb,
            ModelPreloadOptions::library(Some(DEMO_RAPTOR_CATEGORY)),
        )
        .expect("import del GLB del raptor");
        let import_ms = started.elapsed().as_millis();

        let started = Instant::now();
        let loaded = load_raiasset_cpu(&bake).expect("carga del bake del raptor");
        let load_ms = started.elapsed().as_millis();

        println!(
            "raptor: import GLB {import_ms} ms (estaticas={}, skinned={}) → \
             carga .raiasset {load_ms} ms (estaticas={}, skinned={})",
            parts.len(),
            anim_asset.as_ref().map_or(0, |a| a.parts.len()),
            loaded.editor_parts.len(),
            loaded.anim_asset.as_ref().map_or(0, |a| a.parts.len())
        );
        assert_eq!(
            anim_asset.as_ref().map(|a| a.parts.len()),
            loaded.anim_asset.as_ref().map(|a| a.parts.len()),
            "el bake debe traer las mismas piezas skinned que el import"
        );
    }

    /// La ruta del GLB del demo tiene que resolver al `model_id` registrado: es lo
    /// que hace que `replace_entity_model` sirva el `.raiasset` en vez de importar.
    #[test]
    fn demo_glb_path_resolves_to_the_registered_model_id() {
        let models_dir = engine_models_dir_for_bake();
        let glb = models_dir.join(DEMO_RAPTOR_GLB);
        let mut registry = super::super::registry::ImportedModelRegistry::default();
        registry.insert(ImportedModelEntry {
            model_id: DEMO_RAPTOR_MODEL_ID.to_string(),
            name: DEMO_RAPTOR_NAME.to_string(),
            category: Some(DEMO_RAPTOR_CATEGORY.to_string()),
            state: AssetState::Ready,
            raiasset_path: glb
                .parent()
                .unwrap_or(&models_dir)
                .join(DEMO_RAPTOR_RAIASSET),
            source_path: normalize_source_key(
                crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                    &glb.to_string_lossy(),
                )
                .as_str(),
            ),
            source_size: 0,
            source_mtime_secs: 0,
            importer_version: RAI_IMPORTER_VERSION,
        });

        // La ruta la genera la fila demo; `model_path_key` la canonicaliza igual.
        let path = crate::engine3d::config_3d::interaction_demo::demo_raptor_model_path();
        let key = crate::engine3d::config_3d::static_model_cache::normalize_model_path(&path);
        assert_eq!(
            registry.model_id_for_path(&key).as_deref(),
            Some(DEMO_RAPTOR_MODEL_ID)
        );
    }

    #[test]
    fn demo_raptor_is_registered_as_an_animal() {
        assert_eq!(DEMO_RAPTOR_CATEGORY, "animal");
        assert_eq!(
            crate::engine3d::ipc::normalize_model_library_category(Some(DEMO_RAPTOR_CATEGORY))
                .as_deref(),
            Some("animal"),
            "la categoría del raptor debe ser válida para la biblioteca"
        );
    }

    #[test]
    fn shipped_raptor_bake_is_current() {
        // Si sube `RAI_IMPORTER_VERSION` hay que rehornear el bake empaquetado
        // (`bake_demo_raptor_raiasset`): un asset de otra versión no se regenera solo.
        let models_dir = engine_models_dir_for_bake();
        let source = models_dir.join(DEMO_RAPTOR_GLB);
        let path = source
            .parent()
            .unwrap_or(&models_dir)
            .join(DEMO_RAPTOR_RAIASSET);
        if !path.is_file() {
            eprintln!(
                "skip shipped_raptor_bake_is_current: bake no versionado {}",
                path.display()
            );
            return;
        }
        let header = read_raiasset_header(&path).expect("cabecera del bake del raptor");
        assert_eq!(
            header.importer_version, RAI_IMPORTER_VERSION,
            "rehornea el raptor con bake_demo_raptor_raiasset"
        );
        assert!(
            header.flags.contains(AssetFlags::HAS_SKINNED),
            "el bake del raptor debe traer las piezas skinned"
        );
        let glb = models_dir.join(DEMO_RAPTOR_GLB);
        let (size, _mtime) = super::source_fingerprint(&glb);
        // El mtime no es comparable entre checkouts de git/CI (se reescribe al clonar).
        // El tamaño sí es estable para el mismo contenido.
        assert_eq!(
            header.source_size, size,
            "la huella (tamaño) del precocido debe coincidir con el GLB horneado"
        );
    }

    #[test]
    fn shipped_raptor_bake_loads_without_gltf_import() {
        let models_dir = engine_models_dir_for_bake();
        let source = models_dir.join(DEMO_RAPTOR_GLB);
        let path = source
            .parent()
            .unwrap_or(&models_dir)
            .join(DEMO_RAPTOR_RAIASSET);
        if !path.is_file() {
            eprintln!(
                "skip shipped_raptor_bake_loads_without_gltf_import: bake no versionado {}",
                path.display()
            );
            return;
        }

        start_capture();
        let loaded = load_raiasset_cpu(&path).expect("carga del bake del raptor");
        let lines = captured_lines();

        // Dos piezas skinned + esqueleto + clips, servidos desde el `.raiasset`.
        let anim = loaded
            .anim_asset
            .as_ref()
            .expect("ModelAsset skinned del raptor");
        assert_eq!(anim.parts.len(), 2, "el raptor trae dos piezas skinned");
        assert!(
            !anim.clips.is_empty(),
            "el bake debe conservar los clips del raptor"
        );
        assert!(
            !lines.iter().any(|line| line.contains(DEMO_RAPTOR_RAIASSET)),
            "el bake del raptor demo no debe anunciarse en el log: {lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("[GLTF]")),
            "el raptor se carga desde el .raiasset, sin reimportar: {lines:?}"
        );
    }
}
