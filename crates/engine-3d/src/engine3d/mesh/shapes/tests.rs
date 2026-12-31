use super::*;

#[test]
fn shape_cpu_builders_return_valid_geometry() {
    for kind in BoxShapeKind::all().iter().copied() {
        let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
        let (vtx, idx, _) = build_shape_cpu(kind, [2.0, 3.0], steps);
        assert!(!vtx.is_empty(), "{kind:?}");
        assert!(!idx.is_empty(), "{kind:?}");
        assert_eq!(idx.len() % 3, 0, "{kind:?}");
        assert!(idx.iter().all(|&i| (i as usize) < vtx.len()), "{kind:?}");
    }
}

#[test]
fn uv_repeat_scales_cube_uvs() {
    let (vtx, _, _) = build_shape_cpu(BoxShapeKind::Cube, [2.0, 4.0], 1);
    assert!(vtx.iter().any(|vert| (vert.uv[0] - 2.0).abs() < 0.001));
    assert!(vtx.iter().any(|vert| (vert.uv[1] - 4.0).abs() < 0.001));
}

#[test]
fn stairs_step_count_changes_geometry() {
    let (v1, _, _) = build_shape_cpu(BoxShapeKind::Stairs, [1.0, 1.0], 2);
    let (v2, _, _) = build_shape_cpu(BoxShapeKind::Stairs, [1.0, 1.0], 8);
    assert!(v2.len() > v1.len());
}

#[test]
fn hollow_shapes_report_no_simple_box_collider() {
    assert!(!BoxShapeKind::Arch.uses_simple_box_collider());
    assert!(!BoxShapeKind::Tube.uses_simple_box_collider());
    assert!(!BoxShapeKind::Torus.uses_simple_box_collider());
    assert!(BoxShapeKind::Cube.uses_simple_box_collider());
    assert!(BoxShapeKind::Cylinder.uses_simple_box_collider());
}

#[test]
fn parse_recognizes_new_shapes() {
    assert_eq!(BoxShapeKind::parse("cone"), BoxShapeKind::Cone);
    assert_eq!(BoxShapeKind::parse("pyramid"), BoxShapeKind::Pyramid);
    assert_eq!(
        BoxShapeKind::parse("triangular_prism"),
        BoxShapeKind::TriangularPrism
    );
    assert_eq!(
        BoxShapeKind::parse("hexagonal_prism"),
        BoxShapeKind::HexagonalPrism
    );
    assert_eq!(BoxShapeKind::parse("capsule"), BoxShapeKind::Capsule);
    assert_eq!(BoxShapeKind::parse("hemisphere"), BoxShapeKind::Hemisphere);
    assert_eq!(BoxShapeKind::parse("torus"), BoxShapeKind::Torus);
    assert_eq!(BoxShapeKind::parse("tube"), BoxShapeKind::Tube);
    assert_eq!(BoxShapeKind::parse("arch"), BoxShapeKind::Arch);
}

#[test]
fn all_shapes_have_consistent_winding_closed_surface_and_unit_bounds() {
    use std::collections::HashMap;

    type PosKey = (i32, i32, i32);
    fn pos_key(p: [f32; 3]) -> PosKey {
        (
            (p[0] * 100_000.0).round() as i32,
            (p[1] * 100_000.0).round() as i32,
            (p[2] * 100_000.0).round() as i32,
        )
    }
    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }
    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn len(a: [f32; 3]) -> f32 {
        dot(a, a).sqrt()
    }

    for kind in BoxShapeKind::all().iter().copied() {
        let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
        let (verts, idx, _) = build_shape_cpu(kind, [1.0, 1.0], steps);
        assert!(!verts.is_empty(), "{kind:?}: no vertices");
        assert_eq!(idx.len() % 3, 0, "{kind:?}: indices not multiple of 3");

        // Vertices fit the unit box.
        for (vi, vert) in verts.iter().enumerate() {
            for (axis, &p) in vert.position.iter().enumerate() {
                assert!(
                    (-0.5 - 1e-4..=0.5 + 1e-4).contains(&p),
                    "{kind:?}: vertex {vi} axis {axis} out of unit box: {p}"
                );
            }
        }

        let mut edge_counts: HashMap<(PosKey, PosKey), i32> = HashMap::new();
        let mut tri_count = 0usize;
        for tri in idx.as_chunks::<3>().0 {
            let ia = tri[0] as usize;
            let ib = tri[1] as usize;
            let ic = tri[2] as usize;
            let pa = verts[ia].position;
            let pb = verts[ib].position;
            let pc = verts[ic].position;
            let gn = cross(sub(pb, pa), sub(pc, pa));
            let gn_len = len(gn);
            if gn_len < 1e-6 {
                continue; // degenerate
            }
            tri_count += 1;
            let gn = [gn[0] / gn_len, gn[1] / gn_len, gn[2] / gn_len];

            // Geometric normal agrees with vertex normals (same winding convention as cube).
            for vi in [ia, ib, ic] {
                let vn = verts[vi].normal;
                let vn_len = len(vn);
                assert!(vn_len > 1e-4, "{kind:?}: vertex {vi} has zero normal");
                let vn = [vn[0] / vn_len, vn[1] / vn_len, vn[2] / vn_len];
                let d = dot(gn, vn);
                assert!(
                    d > 1e-3,
                    "{kind:?}: tri ({ia},{ib},{ic}) geometric normal {gn:?} disagrees with vertex {vi} normal {vn:?} (dot={d})"
                );
            }

            // Closed/consistent surface (match edges by position).
            let ka = pos_key(pa);
            let kb = pos_key(pb);
            let kc = pos_key(pc);
            for (from, to) in [(ka, kb), (kb, kc), (kc, ka)] {
                if from == to {
                    continue;
                }
                *edge_counts.entry((from, to)).or_insert(0) += 1;
            }
        }

        assert!(tri_count > 0, "{kind:?}: no non-degenerate triangles");

        for ((from, to), count) in &edge_counts {
            assert_eq!(
                *count, 1,
                "{kind:?}: directed edge {from:?}->{to:?} appears {count} times (expected 1)"
            );
            let opposite = edge_counts.get(&(*to, *from)).copied().unwrap_or(0);
            assert_eq!(
                opposite, 1,
                "{kind:?}: edge {from:?}->{to:?} has opposite count {opposite} (not closed/consistent)"
            );
        }
    }
}

#[test]
fn nearest_surface_faces_the_viewer_for_every_shape_and_mirrored_scale() {
    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }
    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn normalize(a: [f32; 3]) -> [f32; 3] {
        let len = dot(a, a).sqrt().max(1e-6);
        [a[0] / len, a[1] / len, a[2] / len]
    }
    // Möller–Trumbore, both windings.
    fn ray_hit(
        origin: [f32; 3],
        dir: [f32; 3],
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
    ) -> Option<(f32, f32, f32)> {
        let e1 = sub(b, a);
        let e2 = sub(c, a);
        let p = cross(dir, e2);
        let det = dot(e1, p);
        if det.abs() < 1e-8 {
            return None;
        }
        let inv = 1.0 / det;
        let s = sub(origin, a);
        let u = dot(s, p) * inv;
        if !(-1e-5..=1.0 + 1e-5).contains(&u) {
            return None;
        }
        let q = cross(s, e1);
        let v = dot(dir, q) * inv;
        if v < -1e-5 || u + v > 1.0 + 1e-5 {
            return None;
        }
        let t = dot(e2, q) * inv;
        (t > 1e-5).then_some((t, u, v))
    }

    for kind in BoxShapeKind::all().iter().copied() {
        let steps = if kind == BoxShapeKind::Stairs { 6 } else { 1 };
        let (verts, idx, _) = build_shape_cpu(kind, [1.0, 1.0], steps);
        for mirrored in [false, true] {
            // Negative scale mirrors positions; the inverse-transpose normal
            // flips on the mirrored axis (what the vertex shaders compute).
            let (positions, normals): (Vec<_>, Vec<_>) = verts
                .iter()
                .map(|vert| {
                    if mirrored {
                        (
                            [-vert.position[0], vert.position[1], vert.position[2]],
                            normalize([-vert.normal[0], vert.normal[1], vert.normal[2]]),
                        )
                    } else {
                        (vert.position, normalize(vert.normal))
                    }
                })
                .unzip();
            let mut hits = 0usize;
            const SAMPLES: usize = 96;
            for sample in 0..SAMPLES {
                let z = 1.0 - 2.0 * (sample as f32 + 0.5) / SAMPLES as f32;
                let r = (1.0 - z * z).max(0.0).sqrt();
                let phi = sample as f32 * 2.399_963_2;
                let dir = [r * phi.cos(), z, r * phi.sin()];
                let origin = [dir[0] * 3.0, dir[1] * 3.0, dir[2] * 3.0];
                let ray_dir = [-dir[0], -dir[1], -dir[2]];
                let mut nearest: Option<(f32, [usize; 3], f32, f32)> = None;
                for tri in idx.as_chunks::<3>().0 {
                    let corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                    if let Some((t, u, v)) = ray_hit(
                        origin,
                        ray_dir,
                        positions[corners[0]],
                        positions[corners[1]],
                        positions[corners[2]],
                    ) && nearest.is_none_or(|(best, _, _, _)| t < best)
                    {
                        nearest = Some((t, corners, u, v));
                    }
                }
                let Some((t, [ia, ib, ic], u, v)) = nearest else {
                    continue;
                };
                let w = 1.0 - u - v;
                let n = normalize([
                    normals[ia][0] * w + normals[ib][0] * u + normals[ic][0] * v,
                    normals[ia][1] * w + normals[ib][1] * u + normals[ic][1] * v,
                    normals[ia][2] * w + normals[ib][2] * u + normals[ic][2] * v,
                ]);
                let face = normalize(cross(
                    sub(positions[ib], positions[ia]),
                    sub(positions[ic], positions[ia]),
                ));
                let outward = if mirrored {
                    [-face[0], -face[1], -face[2]]
                } else {
                    face
                };
                let hit = [
                    origin[0] + ray_dir[0] * t,
                    origin[1] + ray_dir[1] * t,
                    origin[2] + ray_dir[2] * t,
                ];
                let to_eye = normalize(sub(origin, hit));
                assert!(
                    dot(outward, to_eye) > 0.0,
                    "{kind:?} mirrored={mirrored}: nearest face points away, \
                     dot(n,v)={} (back face would leave only back faces visible)",
                    dot(outward, to_eye)
                );
                assert!(
                    dot(n, outward) > 0.0,
                    "{kind:?} mirrored={mirrored}: shading normal disagrees with \
                     the outward face (dot={})",
                    dot(n, outward)
                );
                hits += 1;
            }
            assert!(
                hits > 0,
                "{kind:?} mirrored={mirrored}: no front-facing geometry seen"
            );
        }
    }
}
