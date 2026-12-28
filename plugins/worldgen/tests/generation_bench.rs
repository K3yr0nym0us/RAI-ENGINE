//! Manual benchmark of a full default-world generation through the plugin ABI,
//! in the order the engine worker calls it.
//!
//! `cargo test --release -p rai-worldgen --test generation_bench -- --ignored --nocapture`

use std::hash::{DefaultHasher, Hasher};
use std::time::Instant;

use rai_worldgen::plugin_ffi::abi::{WgChunkTextures, WgMeshBuffers, WgScatterPlacements};
use rai_worldgen::plugin_ffi::exports::*;

/// Editor defaults for a 256 m world: 768 m generation area, 256 m visible.
const CONFIG: &str = r#"{
    "seed": 8765,
    "bounds": { "width": 768, "length": 768, "height": 70,
        "visibleWidth": 256, "visibleLength": 256,
        "visibleOffsetX": 256, "visibleOffsetZ": 256 },
    "resolution": { "voxelSize": 1.0, "lodEnabled": true },
    "mountains": { "enabled": true, "maxCount": 4, "minSize": 13, "maxSize": 28,
        "minSeparation": 79, "maxHeight": 28, "sharpness": 1.8 },
    "lakes": { "enabled": true, "maxCount": 2, "minSize": 9, "maxSize": 26,
        "minSeparation": 49, "maxDepth": 10 },
    "rivers": { "enabled": true, "maxCount": 2, "lengthMin": 26, "lengthMax": 192,
        "width": 8, "depth": 1.8 },
    "caves": { "enabled": true, "maxCount": 3, "depthMin": 10, "depthMax": 50,
        "radius": 3, "roomChance": 0.2, "segments": 18 },
    "biomes": { "grassland": true, "forest": true, "snow": true,
        "shares": { "grassland": 40, "forest": 40, "snow": 20 } },
    "terrain": { "version": 2, "relief": 1.0, "erosion": 1.0 }
}"#;

#[test]
#[ignore = "manual benchmark"]
fn default_world_generation_cost() {
    let started = Instant::now();
    let world = unsafe { wg_world_create(CONFIG.as_ptr(), CONFIG.len()) };
    assert!(!world.is_null());
    println!("world_create: {:.1} ms", ms(started));

    // The visible 256 m square covers chunk columns 8..16 (32 m cells).
    let started = Instant::now();
    let mut chunks = Vec::new();
    for cz in 8..16 {
        for cx in 8..16 {
            for cy in -8..=8 {
                if unsafe { wg_chunk_status(world, cx, cy, cz) } == 1 {
                    chunks.push((cx, cy, cz));
                }
            }
        }
    }
    println!("scan: {:.1} ms, {} chunks", ms(started), chunks.len());

    let mut hash = DefaultHasher::new();
    let mut vertices = 0;
    let started = Instant::now();
    for &(cx, cy, cz) in &chunks {
        let mut out = WgMeshBuffers::empty();
        assert_eq!(unsafe { wg_mesh_chunk(world, cx, cy, cz, 0, &mut out) }, 0);
        vertices += out.vertex_count;
        if out.vertex_count > 0 {
            // SAFETY: buffers of `vertex_count`/`index_count` elements per the ABI.
            let (positions, indices) = unsafe {
                (
                    std::slice::from_raw_parts(out.positions, out.vertex_count * 3),
                    std::slice::from_raw_parts(out.indices, out.index_count),
                )
            };
            for value in positions {
                hash.write_u32(value.to_bits());
            }
            for value in indices {
                hash.write_u32(*value);
            }
        }
        unsafe { wg_free_mesh_buffers(&out) };
    }
    let mesh_ms = ms(started);
    println!(
        "mesh: {mesh_ms:.0} ms ({:.2} ms/chunk), {vertices} vertices, hash {:016x}",
        mesh_ms / chunks.len() as f64,
        hash.finish()
    );

    let started = Instant::now();
    for cz in 8..16 {
        for cx in 8..16 {
            let mut out = WgChunkTextures::empty();
            assert_eq!(unsafe { wg_chunk_textures(world, cx, cz, 0, &mut out) }, 0);
            unsafe { wg_free_chunk_textures(&out) };
        }
    }
    println!("splat: {:.0} ms (64 columns)", ms(started));

    let rules = br#"{"blueprintId":"bench","biomes":["grassland"],"maxInstances":350,
        "density":0.45,"minDistance":3.0,"altitudeMax":1000}"#;
    let started = Instant::now();
    let mut out = WgScatterPlacements::empty();
    assert_eq!(
        unsafe { wg_scatter(world, rules.as_ptr(), rules.len(), &mut out) },
        0
    );
    println!("scatter: {:.0} ms, {} placements", ms(started), out.len);
    unsafe {
        wg_free_scatter(&out);
        wg_world_free(world);
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
