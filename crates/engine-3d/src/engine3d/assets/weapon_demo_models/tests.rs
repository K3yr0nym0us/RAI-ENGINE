use rai_engine_core::assets::RAI_IMPORTER_VERSION;

use super::*;
use crate::engine3d::assets::load::read_raiasset_header;
use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

/// Regenerates the shipped bakes.
/// `cargo test -p rai-engine-3d bake_weapon_demo_models -- --ignored`
#[test]
#[ignore = "maintenance tool: rebakes the weapon demo models"]
fn bake_weapon_demo_models() {
    for model in WEAPON_DEMO_MODELS {
        let dir = models_dir();
        let glb = dir.join(model.glb);
        let out = glb.parent().unwrap_or(&dir).join(model.raiasset);
        super::super::bundled::bake_model_source_to_raiasset(&glb, &out, model.category)
            .expect("bake");
    }
}

#[test]
fn shipped_weapon_demo_bakes_are_current() {
    for model in WEAPON_DEMO_MODELS {
        let dir = models_dir();
        let glb = dir.join(model.glb);
        let bake = glb.parent().unwrap_or(&dir).join(model.raiasset);
        if !bake.is_file() {
            eprintln!(
                "skip shipped_weapon_demo_bakes_are_current: bake no versionado {}",
                bake.display()
            );
            continue;
        }
        let header = read_raiasset_header(&bake).expect("shipped bake");
        assert_eq!(
            header.importer_version, RAI_IMPORTER_VERSION,
            "rebake with bake_weapon_demo_models"
        );
        let (size, _) = source_fingerprint(&glb);
        assert_eq!(header.source_size, size, "{}", model.glb);
    }
}

#[test]
#[ignore = "diagnostic: prints the imported bounds"]
fn print_weapon_demo_bounds() {
    for model in WEAPON_DEMO_MODELS {
        let (parts, _, _) = preload_model_cpu_bundle(
            &models_dir().join(model.glb),
            ModelPreloadOptions::library(Some(model.category)),
        )
        .expect("import");
        for part in &parts {
            println!("{} {:?}", model.glb, part.local_bounds);
        }
    }
}
