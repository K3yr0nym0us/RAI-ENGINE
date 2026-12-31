use super::*;
use std::collections::HashMap;

type PosKey = (i32, i32, i32);

fn cross_len(g: [f32; 3]) -> f32 {
    (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt()
}

fn pos_key(p: [f32; 3]) -> PosKey {
    (
        (p[0] * 100_000.0).round() as i32,
        (p[1] * 100_000.0).round() as i32,
        (p[2] * 100_000.0).round() as i32,
    )
}

fn validate_geometry(vertices: &[Vertex], indices: &[u32], context: &str) {
    let mut edges: HashMap<(PosKey, PosKey), i32> = HashMap::new();
    let mut triangles = 0usize;
    for tri in indices.as_chunks::<3>().0 {
        let [ia, ib, ic] = tri.map(|i| i as usize);
        let (pa, pb, pc) = (
            vertices[ia].position,
            vertices[ib].position,
            vertices[ic].position,
        );
        for p in [pa, pb, pc] {
            for (axis, &value) in p.iter().enumerate() {
                assert!(
                    (-0.5 - 1e-4..=0.5 + 1e-4).contains(&value),
                    "{context}: vertex out of unit box axis {axis}: {p:?}"
                );
            }
        }
        let g = cross(sub(pb, pa), sub(pc, pa));
        let gl = cross_len(g);
        if gl < 1e-6 {
            continue;
        }
        triangles += 1;
        for vi in [ia, ib, ic] {
            let n = vertices[vi].normal;
            let nl = cross_len(n);
            assert!(nl > 1e-4, "{context}: zero normal");
            assert!(
                g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 1e-4 * gl,
                "{context}: winding/normal mismatch"
            );
        }
        let keys = [pos_key(pa), pos_key(pb), pos_key(pc)];
        for (from, to) in [(keys[0], keys[1]), (keys[1], keys[2]), (keys[2], keys[0])] {
            if from != to {
                *edges.entry((from, to)).or_insert(0) += 1;
            }
        }
    }
    assert!(triangles > 0, "{context}: no triangles");
    for ((from, to), count) in &edges {
        assert_eq!(
            *count, 1,
            "{context}: duplicate directed edge {from:?}->{to:?}"
        );
        assert_eq!(
            edges.get(&(*to, *from)).copied().unwrap_or(0),
            1,
            "{context}: open/seam edge {from:?}->{to:?}"
        );
    }
}

#[test]
fn single_edge_rounds_only_that_edge() {
    let mut radii = [0.0_f32; 12];
    radii[0] = 0.1;
    let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], radii);
    validate_geometry(&vertices, &indices, "single edge");
    let has_cylinder_vertex = vertices.iter().any(|vert| {
        let p = vert.position;
        let dx = p[0] - (-0.5 + 0.1);
        let dz = p[2] - (-0.5 + 0.1);
        (dx * dx + dz * dz).sqrt() < 0.11 && dx.abs() > 1e-4 && dz.abs() > 1e-4
    });
    assert!(has_cylinder_vertex, "rounded edge cylinder missing");
}

#[test]
fn corner_with_different_radii_is_watertight() {
    let mut radii = [0.0_f32; 12];
    radii[2] = 0.06;
    radii[5] = 0.12;
    radii[6] = 0.09;
    let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], radii);
    validate_geometry(&vertices, &indices, "different corner radii");
    let mut top = [0.0_f32; 12];
    top[4] = 0.1;
    top[5] = 0.1;
    top[6] = 0.1;
    top[7] = 0.1;
    let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], top);
    validate_geometry(&vertices, &indices, "top edges");
    let mut two = [0.0_f32; 12];
    two[2] = 0.08;
    two[5] = 0.12;
    let (vertices, indices) = build_rounded_cube([1.0, 1.0], [1.0, 1.0, 1.0], two);
    validate_geometry(&vertices, &indices, "two edges different");
}

#[test]
fn clamp_prevents_overlap_and_keeps_corners_compatible() {
    let size = [2.0, 4.0, 6.0];
    let clamped = clamp_edge_radii([10.0; 12], size);
    for index in [4, 6, 8, 10] {
        assert!((clamped[index] - 2.0).abs() < 1e-6, "x edge {index}");
    }
    for (index, value) in clamped.iter().enumerate().take(4) {
        assert!((*value - 1.0).abs() < 1e-6, "y edge {index}");
    }
    for index in [5, 7, 9, 11] {
        assert!((clamped[index] - 1.0).abs() < 1e-6, "z edge {index}");
    }
    assert!(clamped[0] + clamped[1] <= size[0] + 1e-6);
    assert!(clamped[3] + clamped[2] <= size[0] + 1e-6);
    assert!(clamped[4] + clamped[8] <= size[1] + 1e-6);
    assert!(clamped[5] + clamped[9] <= size[1] + 1e-6);
    let (vertices, indices) = build_rounded_cube([1.0, 1.0], size, [10.0; 12]);
    validate_geometry(&vertices, &indices, "clamped");
    assert_eq!(clamp_edge_radii([0.0; 12], size), [0.0; 12]);
    assert_eq!(clamp_edge_radii([-1.0; 12], size), [0.0; 12]);
}

#[test]
fn shape_snapshot_serde_is_backward_compatible() {
    let mut old = serde_json::json!({
        "shape": "cube",
        "width": 1.0,
        "height": 1.0,
        "depth": 1.0,
        "color": [0.8, 0.8, 0.8, 1.0],
        "texture_path": null,
        "texture_repeat": [1.0, 1.0],
        "steps": 6,
        "collision": true
    });
    let parsed: BoxShapeSnapshot = serde_json::from_value(old.clone()).expect("old shape");
    assert_eq!(parsed.edge_radii, None);
    let serialized = serde_json::to_value(&parsed).expect("serialize");
    assert!(serialized.get("edge_radii").is_none());
    let radii = [0.1_f32; 12];
    old["edge_radii"] = serde_json::json!(radii);
    let parsed: BoxShapeSnapshot = serde_json::from_value(old).expect("new shape");
    assert_eq!(parsed.edge_radii, Some(radii));
    let roundtrip: BoxShapeSnapshot =
        serde_json::from_value(serde_json::to_value(&parsed).expect("serialize"))
            .expect("roundtrip");
    assert_eq!(roundtrip.edge_radii, Some(radii));
}
