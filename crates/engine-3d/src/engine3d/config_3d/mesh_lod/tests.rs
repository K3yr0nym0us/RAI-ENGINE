use super::*;
use crate::engine3d::config_3d::model_lod::{billboard_distance, select_lod_level};

fn vertex(position: [f32; 3], uv: [f32; 2]) -> Vertex {
    Vertex {
        position,
        normal: [0.0, 0.0, 1.0],
        uv,
        tangent: [1.0, 0.0, 0.0, 1.0],
    }
}

fn grid(n: u32, size: f32) -> LodMesh {
    let mut mesh: LodMesh = (Vec::new(), Vec::new());
    for y in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            mesh.0.push(vertex([u * size, v * size, 0.0], [u, v]));
        }
    }
    let at = |x: u32, y: u32| y * (n + 1) + x;
    for y in 0..n {
        for x in 0..n {
            mesh.1.extend([at(x, y), at(x + 1, y), at(x + 1, y + 1)]);
            mesh.1.extend([at(x, y), at(x + 1, y + 1), at(x, y + 1)]);
        }
    }
    mesh
}

/// `count` separate quads ("leaves") spread in a 4x8x4 crown.
fn leaves(count: u32) -> LodMesh {
    let mut mesh: LodMesh = (Vec::new(), Vec::new());
    for i in 0..count {
        let h = |salt: u32| (i.wrapping_mul(salt) % 100_003) as f32 / 100_003.0;
        let (x, y, z) = (
            h(7919) * 4.0 - 2.0,
            h(6151) * 6.0 + 2.0,
            h(3571) * 4.0 - 2.0,
        );
        let base = mesh.0.len() as u32;
        for (du, dv) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            mesh.0
                .push(vertex([x + du * 0.1, y + dv * 0.1, z], [du, dv]));
        }
        mesh.1
            .extend([0, 1, 2, 0, 2, 3].map(|offset| base + offset));
    }
    mesh
}

fn area(mesh: &LodMesh) -> f32 {
    mesh.1
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| triangle_area(&mesh.0, tri))
        .sum()
}

#[test]
fn small_or_broken_meshes_get_no_lods() {
    let (vertices, indices) = grid(4, 1.0);
    assert!(
        static_lods(&vertices, &indices, false)
            .iter()
            .all(Option::is_none)
    );
    let (vertices, mut indices) = grid(64, 1.0);
    indices[0] = u32::MAX;
    assert!(
        static_lods(&vertices, &indices, false)
            .iter()
            .all(Option::is_none)
    );
}

#[test]
fn solid_meshes_reach_their_triangle_targets() {
    let (vertices, indices) = grid(64, 1.0);
    let [lod1, lod2] = static_lods(&vertices, &indices, false);
    let (lod1, lod2) = (lod1.expect("lod1"), lod2.expect("lod2"));
    assert!(lod1.1.len() / 3 <= 8192 / 2);
    assert!(lod2.1.len() < lod1.1.len());
    assert!(lod2.1.iter().all(|&i| (i as usize) < lod2.0.len()));
}

#[test]
fn foliage_is_thinned_keeping_uvs_and_covered_area() {
    let source = leaves(4000);
    assert!(is_foliage(&source.0, &source.1, true));
    assert!(!is_foliage(&source.0, &source.1, false));
    let [lod1, lod2] = static_lods(&source.0, &source.1, true);
    let (lod1, lod2) = (lod1.expect("lod1"), lod2.expect("lod2"));
    assert_eq!(lod1.1.len() / 3, 3200);
    assert_eq!(lod2.1.len() / 3, 960);
    for lod in [&lod1, &lod2] {
        assert!((area(lod) / area(&source) - 1.0).abs() < 0.05);
        assert!(
            lod.0
                .iter()
                .all(|v| v.uv.iter().all(|c| *c == 0.0 || *c == 1.0))
        );
    }
}

#[test]
fn index_lods_reuse_the_source_vertices() {
    let (vertices, indices) = grid(64, 1.0);
    let positions: Vec<_> = vertices.iter().map(|v| v.position).collect();
    let [lod1, lod2] = index_lods(&positions, &indices);
    let (lod1, lod2) = (lod1.expect("lod1"), lod2.expect("lod2"));
    assert!(lod2.len() <= lod1.len() && lod1.len() < indices.len());
    assert!(lod1.iter().all(|&i| (i as usize) < positions.len()));
}

/// Triangles and albedo memory of one tree (bark + 200k triangle crown) per
/// distance. "Before" is the previous renderer: only the first part (bark) was
/// ever simplified and textures never changed.
/// `cargo test -p rai-engine-3d lod_benchmark -- --nocapture`
#[test]
fn lod_benchmark_tree_per_distance() {
    let bark = grid(120, 8.0);
    let crown = leaves(100_000);
    let started = std::time::Instant::now();
    let bark_lods = static_lods(&bark.0, &bark.1, false);
    let crown_lods = static_lods(&crown.0, &crown.1, true);
    let generation = started.elapsed();

    let texture = vec![255u8; 512 * 512 * 4];
    let parts = [&bark, &crown].map(|mesh| super::super::mesh_impostor::ImpostorPart {
        vertices: &mesh.0,
        indices: &mesh.1,
        rgba: &texture,
        width: 512,
        height: 512,
        color: [1.0; 4],
        cutoff: 0.5,
    });
    let started = std::time::Instant::now();
    let impostor = super::super::mesh_impostor::bake(&parts).expect("impostor");
    let baking = started.elapsed();

    let count = |mesh: &LodMesh| mesh.1.len() / 3;
    let at = |lods: &[Option<LodMesh>; 2], source: &LodMesh, level: usize| {
        lods[level - 1].as_ref().map_or(count(source), count)
    };
    let full = count(&bark) + count(&crown);
    // Mipmapped RGBA8: 4/3 of the base level; BC7 divides both columns by 4.
    let mib = |textures: usize| textures as f32 * 512.0 * 512.0 * 4.0 * 4.0 / 3.0 / 1_048_576.0;
    println!("generation {generation:?}, billboard {baking:?}");
    println!("distance | triangles before -> after | albedo MiB sampled before -> after");
    let mut previous = usize::MAX;
    for distance in [10.0, 60.0, 120.0, 200.0, 400.0] {
        let level = select_lod_level(distance, 40.0, 100.0);
        let level = if distance >= billboard_distance(100.0) {
            3
        } else {
            level
        };
        let (before, after, textures) = match level {
            0 => (full, full, 2),
            3 => (
                at(&bark_lods, &bark, 2) + count(&crown),
                impostor.indices.len() / 3,
                1,
            ),
            _ => (
                at(&bark_lods, &bark, level) + count(&crown),
                at(&bark_lods, &bark, level) + at(&crown_lods, &crown, level),
                2,
            ),
        };
        println!(
            "{distance:>6} m | {before:>7} -> {after:>7} | {:.2} -> {:.2}",
            mib(2),
            mib(textures)
        );
        assert!(after <= before && after <= previous);
        previous = after;
    }
    assert!(previous <= 8);
}
