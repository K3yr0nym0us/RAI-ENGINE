//! Manual CPU benchmark of the worldgen default models (no GPU, no editor).
//!
//! `cargo test --release -p rai-engine-3d --lib worldgen_bench -- --ignored --nocapture`
//! `RAI_WG_BENCH_TIER` picks the baked tier side (default 2048) and
//! `RAI_WG_BENCH_MODELS` filters by path substring (comma separated).

use std::path::PathBuf;
use std::time::Instant;

use super::bake::{PreparedBake, bake_to_raiasset, install_bake_pool};
use super::load::load_raiasset_cpu;
use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};

/// Mirror of the editor catalog (`apps/editor/src/editor/worldgen/biomes.rs`).
const MODELS: &[&str] = &[
    "boxwood_wfypfa3ha_high/Boxwood_wfypfa3ha_High_wfypfa3ha_VarA_LOD1.fbx",
    "grass_clumps_rbdoo_high/Grass_Clumps_rbdoo_High_rbdoo_VarA_LOD1.fbx",
    "grass_vegitation_mix_gltf/scene.gltf",
    "lady_fern_wdvlditia_high/Lady_Fern_wdvlditia_High_wdvlditia_VarA_LOD1.fbx",
    "mossy_log_tjrtcibda_high/Mossy_Log_tjrtcibda_High.fbx",
    "mossy_stump_ti3mdirda_high/Mossy_Stump_ti3mdirda_High.fbx",
    "tundra_grass_wk2oaeyqx_high/Tundra_Grass_wk2oaeyqx_High_wk2oaeyqx_VarA_LOD1.fbx",
    "vegetation/Vegetation/Models/Vegetation.fbx",
    "violet_wood_sorrel_uchkajuia_high/Violet_Wood_Sorrel_uchkajuia_High_uchkajuia_VarA_LOD1.fbx",
];

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "manual benchmark over the plugin model assets"]
fn worldgen_default_models_cpu_cost() {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/worldgen/assets/models");
    let tier: u16 = std::env::var("RAI_WG_BENCH_TIER")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2048);
    let filter = std::env::var("RAI_WG_BENCH_MODELS").unwrap_or_default();
    let out = std::env::temp_dir().join(format!("rai-wg-bench-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");

    println!("tier={tier}");
    println!(
        "model | import ms | bake ms | raiasset MiB | read ms | load_cpu ms (min of 3) | verts | tris | textures"
    );
    for (index, relative) in MODELS.iter().enumerate() {
        if !filter.is_empty() && !filter.split(',').any(|part| relative.contains(part)) {
            continue;
        }
        let source = root.join(relative);
        let name = relative.split('/').next().unwrap_or(relative);
        let started = Instant::now();
        let imported = install_bake_pool(|| {
            preload_model_cpu_bundle(&source, ModelPreloadOptions::library(None))
        });
        let import_ms = ms(started);
        let (parts, anim, play) = match imported {
            Ok(bundle) => bundle,
            Err(error) => {
                println!("{name} | FAILED: {error}");
                continue;
            }
        };
        let verts: usize = parts.iter().map(|part| part.vertices.len()).sum();
        let tris: usize = parts.iter().map(|part| part.indices.len() / 3).sum();

        let path = out.join(format!("{index}.raiasset"));
        let started = Instant::now();
        let textures = install_bake_pool(|| {
            let prepared =
                PreparedBake::new(&source, None, &parts, play.as_deref(), anim.as_deref());
            bake_to_raiasset(&path, &prepared.input_for_tier(tier)).expect("bake");
            prepared.texture_count()
        });
        let bake_ms = ms(started);
        drop((parts, anim, play));

        let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let started = Instant::now();
        let raw = std::fs::read(&path).expect("read back");
        let read_ms = ms(started);
        drop(raw);
        let mut best = f64::MAX;
        for _ in 0..3 {
            let started = Instant::now();
            let loaded = load_raiasset_cpu(&path).expect("load");
            best = best.min(ms(started));
            drop(loaded);
        }
        println!(
            "{name} | {import_ms:.0} | {bake_ms:.0} | {:.1} | {read_ms:.1} | {best:.1} | {verts} | {tris} | {textures}",
            bytes as f64 / (1024.0 * 1024.0)
        );
    }
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
#[ignore = "manual benchmark over the plugin terrain photos"]
fn worldgen_terrain_photos_cpu_cost() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/worldgen/assets/terrain");
    let side: u32 = std::env::var("RAI_WG_BENCH_TIER")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2048);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        let layers = crate::engine3d::config_3d::worldgen::decode_terrain_layers(&dir, side, side)
            .expect("terrain photos");
        best = best.min(ms(started));
        drop(layers);
    }
    println!("terrain photos (side {side}): {best:.0} ms (min of 3)");
}
