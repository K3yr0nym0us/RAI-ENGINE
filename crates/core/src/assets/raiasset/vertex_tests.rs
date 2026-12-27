//! Compact vertex chunks: precision, legacy compatibility and hostile input.

use super::types::{
    ASSET_HEADER_SIZE, CHUNK_ENTRY_SIZE, MAX_DECOMPRESSED_CHUNK_BYTES, PACKED_VERTEX_FLAG,
};
use super::*;
use crate::assets::mesh::{SkinnedMeshVertex, StaticMeshVertex};
use crate::assets::vertex_codec::{PackedSkinnedVertex, PackedStaticVertex, oct_encode};

/// Deterministic unit directions (Fibonacci sphere).
fn direction(i: usize, count: usize) -> [f32; 3] {
    let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
    let r = (1.0 - y * y).sqrt();
    let phi = i as f32 * 2.399_963;
    [r * phi.cos(), y, r * phi.sin()]
}

fn sample(count: usize) -> Vec<SkinnedMeshVertex> {
    (0..count)
        .map(|i| {
            let t = direction((i * 7 + 3) % count, count);
            let a = i as f32 / count as f32;
            SkinnedMeshVertex {
                position: [a * 37.3, -a * 0.001, 1234.567],
                normal: direction(i, count),
                uv: [a, 1.0 - a * 0.5],
                tangent: [t[0], t[1], t[2], if i % 2 == 0 { 1.0 } else { -1.0 }],
                joints: [i as u32 % 300, 1, 2, 65_535],
                weights: [1.0 - a, a * 0.5, a * 0.25, a * 0.25],
            }
        })
        .collect()
}

fn degrees(a: [f32; 3], b: [f32; 3]) -> f64 {
    let a = glam::Vec3::from_array(a).as_dvec3().normalize();
    let b = glam::Vec3::from_array(b).as_dvec3().normalize();
    a.cross(b).length().atan2(a.dot(b)).to_degrees()
}

#[test]
fn compact_encoding_error_stays_within_documented_bounds() {
    let (mut normal, mut tangent, mut uv, mut weight) = (0.0f64, 0.0f64, 0.0f32, 0.0f32);
    for v in sample(200_000) {
        let r = SkinnedMeshVertex::from(&PackedSkinnedVertex::from(&v));
        assert_eq!(r.position, v.position);
        assert_eq!(r.joints, v.joints);
        assert_eq!(r.tangent[3], v.tangent[3]);
        normal = normal.max(degrees(v.normal, r.normal));
        let [x, y, z, _] = v.tangent;
        let [rx, ry, rz, _] = r.tangent;
        tangent = tangent.max(degrees([x, y, z], [rx, ry, rz]));
        uv = uv
            .max((v.uv[0] - r.uv[0]).abs())
            .max((v.uv[1] - r.uv[1]).abs());
        for k in 0..4 {
            weight = weight.max((v.weights[k] - r.weights[k]).abs());
        }
    }
    println!("max error: normal {normal} deg, tangent {tangent} deg, uv {uv}, weight {weight}");
    assert!(normal < 0.005, "{normal}");
    assert!(tangent < 0.01, "{tangent}");
    assert!(uv <= 1.0 / 4096.0, "{uv}");
    assert!(weight <= 1.0 / 4096.0, "{weight}");
}

#[test]
fn re_encoding_a_loaded_vertex_barely_moves_the_gpu_bytes() {
    // The VBO encodes the decoded vertex again: at most one snorm16 step apart.
    for v in sample(50_000) {
        let once = PackedSkinnedVertex::from(&v);
        let twice = PackedSkinnedVertex::from(&SkinnedMeshVertex::from(&once));
        for k in 0..2 {
            assert!(once.normal_oct[k].abs_diff(twice.normal_oct[k]) <= 1);
            assert!(once.tangent_oct[k].abs_diff(twice.tangent_oct[k]) <= 2);
        }
        assert_eq!(once.uv, twice.uv);
        assert_eq!(once.weights, twice.weights);
    }
    assert_eq!(oct_encode([0.0; 3]), oct_encode([0.0, 1.0, 0.0]));
}

/// One-chunk container with `body` stored uncompressed under `raw_type`.
fn container(raw_type: u32, body: &[u8]) -> Vec<u8> {
    let data = ASSET_HEADER_SIZE + CHUNK_ENTRY_SIZE;
    let mut out = vec![0u8; data];
    out[..4].copy_from_slice(RAIA_MAGIC);
    out[6..8].copy_from_slice(&RAI_IMPORTER_VERSION.to_le_bytes());
    out[16..18].copy_from_slice(&1u16.to_le_bytes());
    let base = ASSET_HEADER_SIZE;
    out[base..base + 4].copy_from_slice(&raw_type.to_le_bytes());
    out[base + 16..base + 24].copy_from_slice(&(data as u64).to_le_bytes());
    out[base + 24..base + 32].copy_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(body);
    out
}

#[test]
fn legacy_full_float_chunks_still_load_bit_exact() {
    let skinned = sample(64);
    let file = read_raiasset(container(
        ChunkType::MeshSkinnedVert as u32,
        bytemuck::cast_slice(&skinned),
    ))
    .unwrap();
    assert!(!file.chunks[0].packed_vertices);
    let out = file.read_skinned_vertices(&file.chunks[0]).unwrap();
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&out),
        bytemuck::cast_slice::<_, u8>(&skinned)
    );
}

#[test]
fn hostile_compact_chunks_are_rejected() {
    let flagged = ChunkType::Skeleton as u32 | PACKED_VERTEX_FLAG;
    assert!(read_raiasset(container(flagged, &[0; 24])).is_err());

    let raw_type = ChunkType::MeshEditorVert as u32 | PACKED_VERTEX_FLAG;
    let file = read_raiasset(container(raw_type, &[0; 25])).unwrap();
    assert!(file.read_editor_vertices(&file.chunks[0]).is_err());

    // LZ4 chunk under the cap whose expansion to 48 B would exceed it.
    let stride = size_of::<PackedStaticVertex>();
    let count = MAX_DECOMPRESSED_CHUNK_BYTES / size_of::<StaticMeshVertex>() + 1;
    let packed = lz4_flex::compress_prepend_size(&vec![0u8; count * stride]);
    let mut bytes = container(raw_type, &packed);
    bytes[ASSET_HEADER_SIZE + 8] = 1;
    let file = read_raiasset(bytes).unwrap();
    assert!(file.read_editor_vertices(&file.chunks[0]).is_err());
}

/// `cargo test -p rai-engine-core --release measure_bundled -- --ignored --nocapture`
#[test]
#[ignore = "measurement over the bundled assets"]
fn measure_bundled_assets() {
    use std::time::Instant;

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models");
    for name in [
        "pbr_velociraptor_animated.raiasset",
        "player_demo_model.raiasset",
    ] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let file = read_raiasset(bytes).unwrap();
        let mut totals = [[0usize; 2]; 2]; // [raw, stored] x [before, after]
        let mut count = 0;
        let mut times = [0.0f64; 2];
        for entry in file.chunks.iter().filter(|c| c.chunk_type.holds_vertices()) {
            let old = file.chunk_data(entry).unwrap();
            let (new, stride): (Vec<u8>, usize) = if entry.chunk_type == ChunkType::MeshSkinnedVert
            {
                let v = file.read_skinned_vertices(entry).unwrap();
                let p: Vec<PackedSkinnedVertex> = v.iter().map(Into::into).collect();
                (bytemuck::cast_slice(&p).to_vec(), 80)
            } else {
                let v = file.read_editor_vertices(entry).unwrap();
                let p: Vec<PackedStaticVertex> = v.iter().map(Into::into).collect();
                (bytemuck::cast_slice(&p).to_vec(), 48)
            };
            count += old.len() / stride;
            for (side, raw) in [old, &new].into_iter().enumerate() {
                let stored = lz4_flex::compress_prepend_size(raw);
                totals[0][side] += raw.len();
                totals[1][side] += stored.len().min(raw.len());
                // Load path of the chunk: LZ4 plus reading into CPU vertices.
                let ty = entry.chunk_type as u32 | (PACKED_VERTEX_FLAG * side as u32);
                let mut one = container(ty, &stored);
                one[ASSET_HEADER_SIZE + 8] = 1;
                let start = Instant::now();
                for _ in 0..10 {
                    let f = read_raiasset(one.clone()).unwrap();
                    if entry.chunk_type == ChunkType::MeshSkinnedVert {
                        std::hint::black_box(f.read_skinned_vertices(&f.chunks[0]).unwrap());
                    } else {
                        std::hint::black_box(f.read_editor_vertices(&f.chunks[0]).unwrap());
                    }
                }
                times[side] += start.elapsed().as_secs_f64() * 100.0;
            }
        }
        println!(
            "{name}: file {} B, {count} vertices, vertex raw {:?} B, vertex stored {:?} B, load ms {:.2} -> {:.2}",
            file.raw_bytes.len(),
            totals[0],
            totals[1],
            times[0],
            times[1]
        );
    }
}
