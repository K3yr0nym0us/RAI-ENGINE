//! Bundled models of the weapon table demo: GLB sources in `assets/models-library`
//! with their baked `.raiasset`, registered like the demo raptor.

use std::path::PathBuf;

use rai_engine_core::assets::AssetState;

use crate::engine3d::engine::State;

use super::registry::{ImportedModelEntry, normalize_source_key, source_fingerprint};

pub struct WeaponDemoModel {
    pub model_id: &'static str,
    pub name: &'static str,
    pub glb: &'static str,
    pub raiasset: &'static str,
    pub category: &'static str,
}

pub const PISTOL: WeaponDemoModel = WeaponDemoModel {
    model_id: "model_demo_pistol",
    name: "Demo Pistol",
    glb: "weapon/demo_pistol.glb",
    raiasset: "demo_pistol.raiasset",
    category: "weapon",
};
pub const RIFLE: WeaponDemoModel = WeaponDemoModel {
    model_id: "model_demo_rifle",
    name: "Demo Assault Rifle",
    glb: "weapon/demo_rifle.glb",
    raiasset: "demo_rifle.raiasset",
    category: "weapon",
};
pub const SNIPER: WeaponDemoModel = WeaponDemoModel {
    model_id: "model_demo_sniper",
    name: "Demo Sniper Rifle",
    glb: "weapon/demo_sniper.glb",
    raiasset: "demo_sniper.raiasset",
    category: "weapon",
};
pub const AMMO: WeaponDemoModel = WeaponDemoModel {
    model_id: "model_demo_ammo",
    name: "Demo Ammo",
    glb: "weapon/demo_ammo.glb",
    raiasset: "demo_ammo.raiasset",
    category: "object",
};

pub const WEAPON_DEMO_MODELS: [&WeaponDemoModel; 4] = [&PISTOL, &RIFLE, &SNIPER, &AMMO];

pub fn is_weapon_demo_model_id(model_id: &str) -> bool {
    WEAPON_DEMO_MODELS
        .iter()
        .any(|model| model.model_id == model_id)
}

fn models_dir() -> PathBuf {
    super::bundled::resolve_engine_models_dir().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library")
    })
}

/// Path the demo entities point at. A built game ships only the bake, which
/// this path still resolves to through the registry.
pub fn weapon_demo_model_path(model: &WeaponDemoModel) -> String {
    models_dir().join(model.glb).to_string_lossy().into_owned()
}

/// Registers every demo weapon model against its bake. Models whose files are
/// missing are skipped and load from the GLB as usual.
pub fn ensure_weapon_demo_models(state: &mut State) {
    let dir = models_dir();
    for model in WEAPON_DEMO_MODELS {
        let source = dir.join(model.glb);
        let source_path = normalize_source_key(
            crate::engine3d::config_3d::static_model_cache::normalize_model_path(
                &source.to_string_lossy(),
            )
            .as_str(),
        );
        if let Some(entry) = state
            .imported_model_registry
            .get(model.model_id)
            .cloned()
            .filter(|entry| entry.state == AssetState::Ready && entry.raiasset_path.is_file())
        {
            let _ = state.ensure_model_pack(
                &source_path,
                model.model_id,
                model.name,
                Some(model.category),
                Some(&entry.raiasset_path),
                None,
            );
            continue;
        }
        let Some(raiasset) = super::bundled::ensure_bundled_bake(
            &dir,
            model.glb,
            model.raiasset,
            model.category,
            &super::registry::imported_models_dir(),
        ) else {
            continue;
        };
        let (size, mtime) = source_fingerprint(&source);
        let category = Some(model.category.to_string());
        state.imported_model_registry.insert(ImportedModelEntry {
            model_id: model.model_id.to_string(),
            name: model.name.to_string(),
            category: category.clone(),
            state: AssetState::Ready,
            raiasset_path: raiasset.clone(),
            source_path: source_path.clone(),
            source_size: size,
            source_mtime_secs: mtime,
            importer_version: super::bundled::bundled_bake_importer_version(&raiasset),
        });
        state.model_store.insert(
            source_path.clone(),
            crate::engine3d::ipc::ModelStoreEntry {
                name: model.name.to_string(),
                category,
                model_id: Some(model.model_id.to_string()),
                raiasset_path: Some(raiasset.to_string_lossy().into_owned()),
                ..Default::default()
            },
        );
        let _ = state.ensure_model_pack(
            &source_path,
            model.model_id,
            model.name,
            Some(model.category),
            Some(&raiasset),
            None,
        );
    }
}

#[cfg(test)]
#[path = "weapon_demo_models/tests.rs"]
mod tests;
