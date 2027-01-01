//! Headless checks and a manual CPU benchmark of the worldgen models (no GPU,
//! no editor). The models live in the engine's `assets/models-library/environment`.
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
const MODELS: &[&str] = &["environment/grass_vegitation_mix/scene.gltf"];

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Every bundled Poly Haven model goes through the library import pipeline
/// (import, bake, reload) keeping its metric size and a small texture set.
#[test]
fn worldgen_polyhaven_models_import_and_bake() {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library/environment");
    let out = std::env::temp_dir().join(format!("rai-wg-import-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");

    let mut models = 0;
    let mut layers = 0;
    for entry in std::fs::read_dir(&root).expect("models dir") {
        let folder = entry.expect("entry").path();
        let Some(id) = folder.is_dir().then(|| folder.file_name()).flatten() else {
            continue;
        };
        let id = id.to_string_lossy().into_owned();
        let source = folder.join(format!("{id}.gltf"));
        if !source.is_file() {
            continue;
        }
        let (parts, anim, play) =
            preload_model_cpu_bundle(&source, ModelPreloadOptions::library(None))
                .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert!(!parts.is_empty() && anim.is_none(), "{id}");

        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for vertex in parts.iter().flat_map(|part| &part.vertices) {
            for axis in 0..3 {
                min[axis] = min[axis].min(vertex.position[axis]);
                max[axis] = max[axis].max(vertex.position[axis]);
            }
        }
        // Base at the origin and real-world metres, so scale 100 % is life size.
        assert!(min[1].abs() < 0.05, "{id}: base at {}", min[1]);
        let extent = (0..3).map(|a| max[a] - min[a]).fold(0.0, f32::max);
        assert!((0.1..30.0).contains(&extent), "{id}: {extent} m");
        let tris: usize = parts.iter().map(|part| part.indices.len() / 3).sum();
        assert!(tris <= 25_000, "{id}: {tris} triangles");

        let path = out.join(format!("{id}.raiasset"));
        let prepared = PreparedBake::new(&source, None, &parts, play.as_deref(), None);
        layers += prepared.texture_count();
        bake_to_raiasset(&path, &prepared.input_for_tier(512)).expect("bake");
        load_raiasset_cpu(&path).expect("load");
        std::fs::remove_file(&path).expect("remove");
        models += 1;
    }
    let _ = std::fs::remove_dir_all(&out);
    assert_eq!(models, 23);
    // Each texture takes one of the 256 shared array layers.
    assert!(layers <= 64, "{layers} textures");
}
#[test]
#[ignore = "manual benchmark over the engine environment model assets"]
fn worldgen_default_models_cpu_cost() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models-library");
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
        let name = relative.rsplit('/').nth(1).unwrap_or(relative);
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
#[ignore = "manual benchmark over the terrain layers"]
fn worldgen_terrain_photos_cpu_cost() {
    let side: u32 = std::env::var("RAI_WG_BENCH_TIER")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(2048);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        let layers = crate::engine3d::config_3d::worldgen::decode_terrain_layers(
            side,
            side,
            true,
            &Default::default(),
        )
        .expect("terrain photos");
        best = best.min(ms(started));
        drop(layers);
    }
    println!("terrain photos (side {side}): {best:.0} ms (min of 3)");
}
