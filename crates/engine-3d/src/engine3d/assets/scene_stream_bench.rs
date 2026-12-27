//! Manual CPU benchmark of the scene open path: synchronous load of every
//! model against the progressive load (near ring first, the rest on workers).
//! No GPU, so upload time is not included.
//!
//! `cargo test --release -p rai-engine-3d --lib scene_stream_bench -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::time::Instant;

use glam::Vec3;
use rai_engine_core::assets::read_raiasset;

use super::bake::{PreparedBake, bake_to_raiasset, install_bake_pool};
use super::load::load_raiasset_cpu;
use super::model_radius::read_raiasset_radius;
use crate::engine3d::config_3d::mesh_3d::{ModelPreloadOptions, preload_model_cpu_bundle};
use crate::engine3d::engine::scene_stream::DECODES_IN_FLIGHT;
use crate::engine3d::engine::scene_stream::plan::{EntityFacts, is_essential};

const SOURCES: &[&str] = &[
    "../../assets/Models/pbr_velociraptor_animated.glb",
    "../../assets/Models/player_demo_model.glb",
    "../../plugins/worldgen/assets/models/boxwood_wfypfa3ha_high/Boxwood_wfypfa3ha_High_wfypfa3ha_VarA_LOD1.fbx",
    "../../plugins/worldgen/assets/models/grass_clumps_rbdoo_high/Grass_Clumps_rbdoo_High_rbdoo_VarA_LOD1.fbx",
    "../../plugins/worldgen/assets/models/grass_vegitation_mix_gltf/scene.gltf",
    "../../plugins/worldgen/assets/models/lady_fern_wdvlditia_high/Lady_Fern_wdvlditia_High_wdvlditia_VarA_LOD1.fbx",
    "../../plugins/worldgen/assets/models/mossy_log_tjrtcibda_high/Mossy_Log_tjrtcibda_High.fbx",
    "../../plugins/worldgen/assets/models/mossy_stump_ti3mdirda_high/Mossy_Stump_ti3mdirda_High.fbx",
    "../../plugins/worldgen/assets/models/tundra_grass_wk2oaeyqx_high/Tundra_Grass_wk2oaeyqx_High_wk2oaeyqx_VarA_LOD1.fbx",
    "../../plugins/worldgen/assets/models/violet_wood_sorrel_uchkajuia_high/Violet_Wood_Sorrel_uchkajuia_High_uchkajuia_VarA_LOD1.fbx",
];
/// Models placed around the player; the others are spread into the distance.
const NEAR_MODELS: usize = 2;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn decode_batches(paths: &[&Path]) {
    for batch in paths.chunks(DECODES_IN_FLIGHT) {
        std::thread::scope(|scope| {
            for path in batch {
                scope.spawn(move || drop(load_raiasset_cpu(path).expect("load")));
            }
        });
    }
}

#[test]
#[ignore = "manual benchmark over the repository models"]
fn scene_open_cpu_cost() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = std::env::temp_dir().join(format!("rai-stream-bench-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let mut assets = Vec::new();
    for (index, relative) in SOURCES.iter().enumerate() {
        let source = root.join(relative);
        let Ok((parts, anim, play)) = install_bake_pool(|| {
            preload_model_cpu_bundle(&source, ModelPreloadOptions::library(None))
        }) else {
            println!("skipped (not available): {relative}");
            continue;
        };
        let path = out.join(format!("{index}.raiasset"));
        install_bake_pool(|| {
            let prepared =
                PreparedBake::new(&source, None, &parts, play.as_deref(), anim.as_deref());
            bake_to_raiasset(&path, &prepared.input_for_tier(2048)).expect("bake");
        });
        assets.push(path);
    }
    let all: Vec<&Path> = assets.iter().map(PathBuf::as_path).collect();
    let bytes: u64 = all
        .iter()
        .map(|p| std::fs::metadata(p).map_or(0, |m| m.len()))
        .sum();
    // Warm the page cache so both paths read under the same conditions.
    decode_batches(&all);

    // Before: every model is read once for its material map and again to
    // decode it, one after the other, before the first frame.
    let started = Instant::now();
    for path in &all {
        drop(read_raiasset(std::fs::read(path).expect("read")).expect("parse"));
        drop(load_raiasset_cpu(path).expect("load"));
    }
    let before = ms(started);

    // After: size probe, then only the near ring before the first frame.
    let started = Instant::now();
    let anchors = [Vec3::ZERO];
    let mut near = Vec::new();
    let mut far = Vec::new();
    for (index, path) in all.iter().enumerate() {
        let distance = if index < NEAR_MODELS {
            5.0
        } else {
            60.0 + 30.0 * index as f32
        };
        let radius = read_raiasset_radius(path);
        let position = Vec3::new(distance, 0.0, 0.0);
        if is_essential(EntityFacts::default(), position, radius, &anchors) {
            near.push(*path);
        } else {
            far.push(*path);
        }
    }
    let probe = ms(started);
    let started_near = Instant::now();
    decode_batches(&near);
    let first_frame = probe + ms(started_near);
    let started_far = Instant::now();
    decode_batches(&far);
    let background = ms(started_far);
    let _ = std::fs::remove_dir_all(&out);

    println!(
        "models={} ({:.0} MiB) near={} far={}",
        all.len(),
        bytes as f64 / (1024.0 * 1024.0),
        near.len(),
        far.len()
    );
    println!("before: {before:.0} ms of CPU load before the first frame");
    println!(
        "after: {first_frame:.0} ms before the first frame (size probe {probe:.1} ms), {background:.0} ms in the background"
    );
}
