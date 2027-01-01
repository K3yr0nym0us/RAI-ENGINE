//! Bundled environment models and model packs shipped with the editor.
//! Individual models: PolyHaven CC0 static PBR glTFs (4K textures kept).
//! Packs: one list entry per pack; placing a pack spawns its parts as
//! separate entities (see `spawn_model_pack` command).

use std::path::PathBuf;

use crate::engine3d::engine::State;

use super::registry::normalize_source_key;

pub struct BundledEnvModel {
    pub model_id: &'static str,
    pub name: &'static str,
    /// Source path relative to `assets/Models/`.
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
    /// Path relative to `assets/Models/` to the `pack.json` manifest.
    pub manifest: &'static str,
    pub category: &'static str,
}

pub const MODEL_PACKS: [BundledModelPack; 2] = [
    BundledModelPack {
        model_id: "pack_kenney_modular_buildings",
        name: "Kenney Modular Buildings",
        manifest: "packs/kenney-modular-buildings/pack.json",
        category: "environment",
    },
    BundledModelPack {
        model_id: "pack_quaternius_medieval_village",
        name: "Medieval Village MegaKit",
        manifest: "packs/quaternius-medieval-village/pack.json",
        category: "environment",
    },
];

fn models_dir() -> PathBuf {
    super::bundled::resolve_engine_models_dir()
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models"))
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

/// Registers bundled environment models (individual) and model packs (one list
/// entry each). Individual models are baked on demand into the imported-model
/// cache when the source exists.
pub fn ensure_bundled_environment_models(state: &mut State) {
    let dir = models_dir();
    for model in &ENVIRONMENT_MODELS {
        let source = dir.join(model.source);
        if !source.is_file() {
            continue;
        }
        let source_path = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &source.to_string_lossy(),
            )
            .as_str(),
        );
        // Register as a normal model-store entry (source path). No startup bake:
        // large 4K models are loaded/baked on demand by the normal asset pipeline.
        state.model_store.insert(
            source_path.clone(),
            crate::engine3d::ipc::ModelStoreEntry {
                name: model.name.to_string(),
                category: Some(model.category.to_string()),
                model_id: Some(source_path),
                raiasset_path: None,
            },
        );
    }

    for pack in &MODEL_PACKS {
        let manifest = dir.join(pack.manifest);
        if !manifest.is_file() {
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
            },
        );
    }
}
