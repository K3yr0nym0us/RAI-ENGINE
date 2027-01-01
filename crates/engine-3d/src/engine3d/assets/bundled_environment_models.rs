//! Bundled environment models and model packs shipped with the editor.
//! Individual models: PolyHaven CC0 static PBR glTFs (4K textures kept).
//! Packs: one list entry per pack; placing a pack spawns its parts as
//! separate entities (see `spawn_model_pack` command).

use std::path::{Path, PathBuf};

use rai_engine_core::assets::AssetState;

use crate::engine3d::engine::State;

use super::registry::{
    ImportedModelEntry, generate_model_id, imported_models_dir, normalize_source_key,
    source_fingerprint,
};

#[derive(Clone, Copy, Debug)]
pub struct BundledEnvModel {
    pub model_id: &'static str,
    pub name: &'static str,
    /// Source path relative to `assets/models-library/`.
    pub source: &'static str,
    /// Baked cache filename (flat, inside imported-model cache).
    pub raiasset: &'static str,
    pub category: &'static str,
}

pub const ENVIRONMENT_MODELS: [BundledEnvModel; 13] = [
    BundledEnvModel {
        model_id: "env_anthurium_botany_01",
        name: "Anthurium Botany 01",
        source: "environment/anthurium_botany_01/anthurium_botany_01_4k.gltf",
        raiasset: "env_anthurium_botany_01.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_calathea_orbifolia_01",
        name: "Calathea Orbifolia 01",
        source: "environment/calathea_orbifolia_01/calathea_orbifolia_01_4k.gltf",
        raiasset: "env_calathea_orbifolia_01.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_island_tree_02",
        name: "Island Tree 02",
        source: "environment/island_tree_02/island_tree_02_4k.gltf",
        raiasset: "env_island_tree_02.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_chainlink_fence",
        name: "Modular Chainlink Fence",
        source: "environment/modular_chainlink_fence/modular_chainlink_fence_4k.gltf",
        raiasset: "env_modular_chainlink_fence.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_factory_facade",
        name: "Modular Factory Facade",
        source: "environment/modular_factory_facade/modular_factory_facade_4k.gltf",
        raiasset: "env_modular_factory_facade.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_fire_escape",
        name: "Modular Fire Escape",
        source: "environment/modular_fire_escape/modular_fire_escape_4k.gltf",
        raiasset: "env_modular_fire_escape.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_fort_01",
        name: "Modular Fort 01",
        source: "environment/modular_fort_01/modular_fort_01_4k.gltf",
        raiasset: "env_modular_fort_01.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_urban_apartments_facade",
        name: "Modular Urban Apartments Facade",
        source: "environment/modular_urban_apartments_facade/modular_urban_apartments_facade_4k.gltf",
        raiasset: "env_modular_urban_apartments_facade.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_modular_wooden_pier",
        name: "Modular Wooden Pier",
        source: "environment/modular_wooden_pier/modular_wooden_pier_4k.gltf",
        raiasset: "env_modular_wooden_pier.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_namaqualand_boulder_03",
        name: "Namaqualand Boulder 03",
        source: "environment/namaqualand_boulder_03/namaqualand_boulder_03_4k.gltf",
        raiasset: "env_namaqualand_boulder_03.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_nettle_plant",
        name: "Nettle Plant",
        source: "environment/nettle_plant/nettle_plant_4k.gltf",
        raiasset: "env_nettle_plant.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_rock_09",
        name: "Rock 09",
        source: "environment/rock_09/rock_09_4k.gltf",
        raiasset: "env_rock_09.raiasset",
        category: "environment",
    },
    BundledEnvModel {
        model_id: "env_shrub_04",
        name: "Shrub 04",
        source: "environment/shrub_04/shrub_04_4k.gltf",
        raiasset: "env_shrub_04.raiasset",
        category: "environment",
    },
];

pub struct BundledModelPack {
    pub model_id: &'static str,
    pub name: &'static str,
    /// Path relative to `assets/models-library/` to the `pack.json` manifest.
    pub manifest: &'static str,
    pub category: &'static str,
}

pub const MODEL_PACKS: [BundledModelPack; 2] = [
    BundledModelPack {
        model_id: "pack_kenney_modular_buildings",
        name: "Kenney Modular Buildings",
        manifest: "environment/packs/kenney-modular-buildings/pack.json",
        category: "environment",
    },
    BundledModelPack {
        model_id: "pack_quaternius_medieval_village",
        name: "Medieval Village MegaKit",
        manifest: "environment/packs/quaternius-medieval-village/pack.json",
        category: "environment",
    },
];

fn models_dir() -> PathBuf {
    super::bundled::resolve_engine_models_dir().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
    })
}

pub fn is_bundled_environment_model_id(model_id: &str) -> bool {
    ENVIRONMENT_MODELS
        .iter()
        .any(|model| model.model_id == model_id)
}

pub fn is_model_pack_id(model_id: &str) -> bool {
    MODEL_PACKS.iter().any(|pack| pack.model_id == model_id)
}

pub fn pack_manifest_path(model_id: &str) -> Option<PathBuf> {
    let pack = MODEL_PACKS.iter().find(|pack| pack.model_id == model_id)?;
    let path = models_dir().join(pack.manifest);
    path.is_file().then_some(path)
}

/// Datos para lanzar la importación asíncrona de un modelo de entorno bundled.
#[derive(Clone, Debug)]
pub(crate) struct BundledEnvironmentImport {
    pub model_id: String,
    pub name: &'static str,
    pub category: &'static str,
    pub source_path: String,
    pub raiasset_path: PathBuf,
}

fn environment_model_source_key(source: &Path) -> String {
    normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(
            &source.to_string_lossy(),
        )
        .as_str(),
    )
}

/// Localiza el modelo de entorno bundled cuyo `source_path` normalizado coincide.
pub(crate) fn bundled_environment_model_for_source(source_key: &str) -> Option<BundledEnvModel> {
    let dir = models_dir();
    let key = normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(source_key).as_str(),
    );
    ENVIRONMENT_MODELS
        .iter()
        .copied()
        .find(|model| environment_model_source_key(&dir.join(model.source)) == key)
}

/// Resuelve una petición (id estable, ruta fuente o `model_id` generado) a su
/// importación normal de entorno, sin exigir que la fuente exista: en la app
/// instalada puede quedar solo el `.raiasset`.
pub(crate) fn bundled_environment_import_for_request(
    path: &str,
) -> Option<BundledEnvironmentImport> {
    let dir = models_dir();
    let request_key = normalize_source_key(
        crate::engine3d::config_3d::static_model_cache::normalize_model_path(path).as_str(),
    );
    let cache_dir = imported_models_dir();
    ENVIRONMENT_MODELS.iter().copied().find_map(|model| {
        let source = dir.join(model.source);
        let source_path = environment_model_source_key(&source);
        let model_id = generate_model_id(&source_path);
        let matches = path == model.model_id || request_key == source_path || path == model_id;
        if !matches {
            return None;
        }
        let cached = bundled_environment_cached_raiasset(&model, &source);
        if !source.is_file() && cached.is_none() {
            return None;
        }
        Some(BundledEnvironmentImport {
            model_id,
            name: model.name,
            category: model.category,
            source_path,
            raiasset_path: cached.unwrap_or_else(|| cache_dir.join(model.raiasset)),
        })
    })
}

/// `.raiasset` reutilizable para un modelo de entorno bundled, si su cabecera
/// coincide en versión de importador y tamaño de fuente con el bake actual
/// (`bundled_bake_header_state`). Busca en la caché de importados y junto a la
/// fuente (bake persistido en app instalada, aunque la fuente ya no exista).
pub(crate) fn bundled_environment_cached_raiasset(
    model: &BundledEnvModel,
    source: &Path,
) -> Option<PathBuf> {
    let mut candidates = vec![imported_models_dir().join(model.raiasset)];
    if let Some(parent) = source.parent() {
        candidates.push(parent.join(model.raiasset));
        candidates.push(source.with_extension("raiasset"));
    }
    candidates.into_iter().find(|candidate| {
        candidate.is_file()
            && super::bundled::bundled_bake_header_state(candidate, source)
                == super::bundled::BundledBakeState::Reuse
    })
}

/// Registers bundled environment models (individual), model packs (one list
/// entry each) and any user model discovered under `models-library/<category>`.
/// A cached `.raiasset` is reused as Ready; missing/stale sources start the
/// normal asynchronous import pipeline (never a synchronous startup bake).
pub fn ensure_bundled_environment_models(state: &mut State) {
    let resolved = super::bundled::resolve_engine_models_dir();
    let dir = resolved.clone().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
    });
    if resolved.is_none() {
        log::warn!(
            "[BUNDLED_ENV] No se resolvió una carpeta Models válida del motor; usando fallback de compilación '{}'",
            dir.display()
        );
    }

    // Bundled conocidos con su propio registro idempotente: tras el reset de
    // plantilla nueva (que vacía el registro) deben volver a quedar listos.
    let _ = super::raptor_bake::ensure_demo_raptor_model(state);
    super::weapon_demo_models::ensure_weapon_demo_models(state);

    let mut registered_models = 0usize;
    let mut missing_models = 0usize;
    let mut queued_bakes = 0usize;
    for model in &ENVIRONMENT_MODELS {
        let source = dir.join(model.source);
        let source_exists = source.is_file();
        // Reutiliza el bake de una sesión anterior (caché o junto a la fuente)
        // si su cabecera es actual; nunca hornea de forma síncrona al arrancar.
        let cached = bundled_environment_cached_raiasset(model, &source);
        if !source_exists && cached.is_none() {
            missing_models += 1;
            continue;
        }
        let source_path = environment_model_source_key(&source);
        let category = Some(model.category.to_string());
        if let Some(cached) = cached {
            let model_id = generate_model_id(&source_path);
            let (size, mtime) = if source_exists {
                source_fingerprint(&source)
            } else {
                (0, 0)
            };
            state.imported_model_registry.insert(ImportedModelEntry {
                model_id: model_id.clone(),
                name: model.name.to_string(),
                category: category.clone(),
                state: AssetState::Ready,
                raiasset_path: cached.clone(),
                source_path: source_path.clone(),
                source_size: size,
                source_mtime_secs: mtime,
                importer_version: super::bundled::bundled_bake_importer_version(&cached),
            });
            let raiasset_for_pack = cached.clone();
            state.model_store.insert(
                source_path.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: model.name.to_string(),
                    category,
                    model_id: Some(model_id.clone()),
                    raiasset_path: Some(cached.to_string_lossy().into_owned()),
                    ..Default::default()
                },
            );
            let _ = state.ensure_model_pack(
                &source_path,
                &model_id,
                model.name,
                Some(model.category),
                Some(&raiasset_for_pack),
                None,
            );
        } else {
            // Fila sintética visible desde el arranque; el pipeline normal hace
            // el bake en segundo plano y emite `ModelAssetImported`/`models_list`.
            state.model_store.insert(
                source_path.clone(),
                crate::engine3d::ipc::ModelStoreEntry {
                    name: model.name.to_string(),
                    category,
                    model_id: Some(source_path.clone()),
                    raiasset_path: None,
                    ..Default::default()
                },
            );
            state.start_imported_model_pipeline(&source_path, model.name, Some(model.category));
            queued_bakes += 1;
        }
        registered_models += 1;
    }

    let mut registered_packs = 0usize;
    let mut missing_packs = 0usize;
    for pack in &MODEL_PACKS {
        let manifest = dir.join(pack.manifest);
        if !manifest.is_file() {
            missing_packs += 1;
            continue;
        }
        let key = normalize_source_key(manifest.to_string_lossy().as_ref());
        // A pack is a synthetic list entry: one model in the list/modal.
        // Placing it expands to its parts (spawn_model_pack command).
        state.model_store.insert(
            key,
            crate::engine3d::ipc::ModelStoreEntry {
                name: pack.name.to_string(),
                category: Some(pack.category.to_string()),
                model_id: Some(pack.model_id.to_string()),
                raiasset_path: Some(manifest.to_string_lossy().into_owned()),
                is_pack: true,
                ..Default::default()
            },
        );
        registered_packs += 1;
    }

    // Modelos de usuario en `models-library/<categoría>/...`: reutiliza su bake
    // o lo encola en segundo plano, con la misma política que los bundled.
    let discovery = super::asset_discovery::discover_and_register_models(state, &dir);

    if missing_models > 0 || missing_packs > 0 {
        log::warn!(
            "[BUNDLED_ENV] Modelos bundled de entorno incompletos en '{}': modelos {}/{} registrados ({} faltantes, {} bakes en segundo plano), packs {}/{} registrados ({} faltantes), descubiertos listos {} / en bake {} / duplicados {}",
            dir.display(),
            registered_models,
            ENVIRONMENT_MODELS.len(),
            missing_models,
            queued_bakes,
            registered_packs,
            MODEL_PACKS.len(),
            missing_packs,
            discovery.ready,
            discovery.started,
            discovery.skipped_duplicates,
        );
    } else {
        log::info!(
            "[BUNDLED_ENV] Modelos bundled de entorno registrados desde '{}': modelos {} ({} bakes en segundo plano), packs {}, descubiertos listos {} / en bake {} / duplicados {}",
            dir.display(),
            registered_models,
            queued_bakes,
            registered_packs,
            discovery.ready,
            discovery.started,
            discovery.skipped_duplicates,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static STARTUP_CONFIG_LOCK: Mutex<()> = Mutex::new(());

    fn write_file(path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(path, b"").expect("write placeholder file");
    }

    fn write_minimal_raiasset(path: &std::path::Path, source_size: u64) {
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

    #[test]
    fn bundled_environment_constants_point_to_expected_routes() {
        let anthurium = ENVIRONMENT_MODELS
            .iter()
            .find(|model| model.model_id == "env_anthurium_botany_01")
            .expect("anthurium model constant");
        assert_eq!(
            anthurium.source,
            "environment/anthurium_botany_01/anthurium_botany_01_4k.gltf"
        );
        assert_eq!(anthurium.category, "environment");
        assert!(is_bundled_environment_model_id("env_anthurium_botany_01"));
        assert!(!is_bundled_environment_model_id("missing_model"));

        let pack = MODEL_PACKS
            .iter()
            .find(|pack| pack.model_id == "pack_kenney_modular_buildings")
            .expect("kenney pack constant");
        assert_eq!(
            pack.manifest,
            "environment/packs/kenney-modular-buildings/pack.json"
        );
        assert_eq!(pack.category, "environment");
        assert!(is_model_pack_id("pack_kenney_modular_buildings"));
        assert!(!is_model_pack_id("missing_pack"));
    }

    #[test]
    fn registration_flow_selects_models_and_pack_manifest_from_valid_models_dir() {
        let _guard = STARTUP_CONFIG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root =
            std::env::temp_dir().join(format!("rai_bundled_env_flow_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models_dir = root.join("assets").join("models-library");

        // Minimal realistic structure requested by the bundled registration flow.
        let anthurium_source =
            models_dir.join("environment/anthurium_botany_01/anthurium_botany_01_4k.gltf");
        write_file(&anthurium_source);
        let pack_manifest = models_dir.join("environment/packs/kenney-modular-buildings/pack.json");
        write_file(&pack_manifest);

        // Resolve through the real resolver by pointing startup config at the temp build dir.
        let _config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: None,
                start_from_save: false,
                build_dir: Some(root.clone()),
            },
        );
        let resolved = super::super::bundled::resolve_engine_models_dir()
            .expect("temp models dir should resolve");
        assert_eq!(resolved, models_dir);

        // Full registration flow contract (mirrors ensure_bundled_environment_models):
        // source files that exist register as normal model-store entries keyed by normalized source.
        let mut registered_models = Vec::new();
        let mut missing_models = 0usize;
        for model in &ENVIRONMENT_MODELS {
            let source = resolved.join(model.source);
            if !source.is_file() {
                missing_models += 1;
                continue;
            }
            let source_path = normalize_source_key(
                crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                    &source.to_string_lossy(),
                )
                .as_str(),
            );
            registered_models.push((source_path, model.name, model.category));
        }
        assert_eq!(registered_models.len(), 1, "only anthurium source exists");
        assert_eq!(missing_models, ENVIRONMENT_MODELS.len() - 1);
        let (source_path, name, category) = &registered_models[0];
        let expected_source = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &anthurium_source.to_string_lossy(),
            )
            .as_str(),
        );
        assert_eq!(source_path, &expected_source);
        assert_eq!(*name, "Anthurium Botany 01");
        assert_eq!(*category, "environment");

        // Pack manifests that exist register as synthetic model-store entries.
        let mut registered_packs = Vec::new();
        let mut missing_packs = 0usize;
        for pack in &MODEL_PACKS {
            let manifest = resolved.join(pack.manifest);
            if !manifest.is_file() {
                missing_packs += 1;
                continue;
            }
            let key = normalize_source_key(manifest.to_string_lossy().as_ref());
            registered_packs.push((key, pack.name, pack.model_id, manifest));
        }
        assert_eq!(registered_packs.len(), 1, "only kenney manifest exists");
        assert_eq!(missing_packs, MODEL_PACKS.len() - 1);
        let (key, name, model_id, manifest) = &registered_packs[0];
        assert_eq!(
            key,
            &normalize_source_key(pack_manifest.to_string_lossy().as_ref())
        );
        assert_eq!(*name, "Kenney Modular Buildings");
        assert_eq!(*model_id, "pack_kenney_modular_buildings");
        assert_eq!(manifest, &pack_manifest);

        // Real pack_manifest_path function resolves through the same configured dir.
        assert_eq!(
            super::pack_manifest_path("pack_kenney_modular_buildings").as_deref(),
            Some(pack_manifest.as_path())
        );
        assert_eq!(
            super::pack_manifest_path("pack_quaternius_medieval_village"),
            None
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn environment_cache_reuses_only_current_bake_and_handles_missing() {
        let _guard = STARTUP_CONFIG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root =
            std::env::temp_dir().join(format!("rai_bundled_env_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models_dir = root.join("assets").join("models-library");
        let model = &ENVIRONMENT_MODELS[0];
        let source = models_dir.join(model.source);
        write_file(&source);
        std::fs::write(&source, b"gltf source bytes").expect("write source bytes");

        let _config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: Some(root.to_string_lossy().into_owned()),
                start_from_save: false,
                build_dir: Some(root.clone()),
            },
        );
        let cached = imported_models_dir().join(model.raiasset);

        // Sin `.raiasset` no hay reutilización (se resolverá import asíncrono).
        assert_eq!(bundled_environment_cached_raiasset(model, &source), None);

        let source_size = std::fs::metadata(&source).expect("source metadata").len();
        write_minimal_raiasset(&cached, source_size);
        assert_eq!(
            bundled_environment_cached_raiasset(model, &source),
            Some(cached.clone())
        );

        // Huella de otra fuente: no reutilizable.
        write_minimal_raiasset(&cached, source_size + 1);
        assert_eq!(bundled_environment_cached_raiasset(model, &source), None);

        // Corrupto: tampoco se reutiliza.
        write_minimal_raiasset(&cached, source_size);
        std::fs::write(&cached, b"basura").expect("corrupt cache");
        assert_eq!(bundled_environment_cached_raiasset(model, &source), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn environment_request_without_raiasset_resolves_to_async_import() {
        let _guard = STARTUP_CONFIG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root =
            std::env::temp_dir().join(format!("rai_bundled_env_request_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models_dir = root.join("assets").join("models-library");
        let model = &ENVIRONMENT_MODELS[0];
        let source = models_dir.join(model.source);
        write_file(&source);

        let _config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: Some(root.to_string_lossy().into_owned()),
                start_from_save: false,
                build_dir: Some(root.clone()),
            },
        );
        let source_path = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &source.to_string_lossy(),
            )
            .as_str(),
        );
        let generated_id = generate_model_id(&source_path);
        let cached = imported_models_dir().join(model.raiasset);
        assert!(!cached.is_file(), "sin bake previo en la caché");

        // Cualquiera de las identidades de la petición resuelve al import normal
        // (no a un error inmediato por «requiere .raiasset»).
        for request in [model.model_id, source_path.as_str(), generated_id.as_str()] {
            let resolved = bundled_environment_import_for_request(request)
                .unwrap_or_else(|| panic!("petición de entorno sin resolver: {request}"));
            assert_eq!(resolved.model_id, generated_id);
            assert_eq!(resolved.source_path, source_path);
            assert_eq!(resolved.raiasset_path, cached);
            assert_eq!(resolved.name, model.name);
            assert_eq!(resolved.category, "environment");
        }
        assert_eq!(
            bundled_environment_model_for_source(&source_path).map(|resolved| resolved.model_id),
            Some(model.model_id)
        );
        assert!(bundled_environment_import_for_request("missing_model").is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn environment_cache_reuses_bake_without_source_after_cleanup() {
        let _guard = STARTUP_CONFIG_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root =
            std::env::temp_dir().join(format!("rai_bundled_env_no_source_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let models_dir = root.join("assets").join("models-library");
        let model = &ENVIRONMENT_MODELS[0];
        let source = models_dir.join(model.source);
        assert!(!source.is_file(), "la fuente fue limpiada en app instalada");

        let _config = rai_engine_core::startup_config::configure_scoped(
            rai_engine_core::startup_config::StartupConfig {
                extract_dir: Some(root.to_string_lossy().into_owned()),
                start_from_save: false,
                build_dir: Some(root.clone()),
            },
        );

        // Bake persistido junto a la fuente (app instalada sin .glb/.gltf).
        let adjacent = source.with_extension("raiasset");
        write_minimal_raiasset(&adjacent, 0);
        assert_eq!(
            bundled_environment_cached_raiasset(model, &source),
            Some(adjacent.clone())
        );
        let resolved = bundled_environment_import_for_request(model.model_id)
            .expect("petición por id estable sin fuente con .raiasset adyacente");
        assert_eq!(
            resolved.model_id,
            generate_model_id(&environment_model_source_key(&source))
        );
        assert_eq!(resolved.raiasset_path, adjacent);

        // La caché de importados también sirve aunque la fuente ya no exista.
        let cached = imported_models_dir().join(model.raiasset);
        write_minimal_raiasset(&cached, 0);
        assert_eq!(
            bundled_environment_cached_raiasset(model, &source),
            Some(cached)
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
