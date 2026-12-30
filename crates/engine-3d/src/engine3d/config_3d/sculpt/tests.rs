use std::collections::HashMap;

use glam::Vec3;
use rai_engine_core::sculpt::SculptMode;

use super::geometry::{Dab, Limits, apply_dab, mirrored, raycast, triangle_count, vertex_count};
use super::{SculptState, figure_mesh, original_state};
use crate::engine3d::ipc::BoxShapeSnapshot;
use crate::engine3d::merge::data::{MergedMesh, SculptOrigin};
use crate::engine3d::mesh::BoxShapeKind;

fn figure(shape: &str) -> BoxShapeSnapshot {
    BoxShapeSnapshot {
        shape: shape.to_string(),
        ..Default::default()
    }
}

fn dab(mode: SculptMode, center: Vec3) -> Dab {
    Dab {
        mode,
        center,
        radius: 0.4,
        falloff: 0.75,
        amount: 0.3,
        direction: None,
        invert: false,
    }
}

fn run(mesh: &mut MergedMesh, d: &Dab) -> super::geometry::DabResult {
    apply_dab(mesh, Vec3::ONE, d, 0.1, Limits::default())
}

/// Every geometric edge is shared by an even number of triangles.
fn assert_watertight(mesh: &MergedMesh) {
    let key = |p: [f32; 3]| p.map(|v| (v * 2_000.0).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for sub in &mesh.submeshes {
        for tri in sub.indices.as_chunks::<3>().0 {
            let k = tri.map(|i| key(sub.positions[i as usize]));
            for e in 0..3 {
                let (a, b) = (k[e], k[(e + 1) % 3]);
                if a == b {
                    continue;
                }
                let (edge, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
                *edges.entry(edge).or_default() += sign;
            }
        }
    }
    let open = edges.values().filter(|&&v| v != 0).count();
    assert_eq!(open, 0, "open edges");
}

fn max_y(mesh: &MergedMesh) -> f32 {
    mesh.bounds().1.y
}

#[test]
fn sculpted_figure_keeps_glass_alpha_and_reset_restores_it() {
    let mut shape = figure("sphere");
    shape.color = [0.3, 0.6, 1.0, 0.35];
    let mut mesh = figure_mesh(&shape);
    assert_eq!(mesh.submeshes[0].color[3], 0.35);
    run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    assert_eq!(mesh.submeshes[0].color[3], 0.35);
    let reset = original_state(&mesh, [1.0; 3]).expect("figures have a reset state");
    assert_eq!(reset.box_shape.expect("figure shape").color[3], 0.35);
}

#[test]
fn resetting_a_sculpted_figure_updates_size_and_real_tiling_after_rescale() {
    let material = rai_engine_core::texture_library::materials()
        .first()
        .expect("texture library has materials");
    let mut shape = figure("cube");
    shape.texture_path = Some(format!(
        "{}{}",
        rai_engine_core::texture_library::REFERENCE_PREFIX,
        material.id
    ));
    shape.texture_repeat = rai_engine_core::texture_library::default_repeat(
        "cube",
        [1.0, 1.0, 1.0],
        material.tile_meters,
    );
    let mut mesh = figure_mesh(&shape);
    run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    let reset = original_state(&mesh, [2.0, 1.0, 3.0]).expect("figures have a reset state");
    let reset = reset.box_shape.expect("figure shape");
    assert_eq!([reset.width, reset.height, reset.depth], [2.0, 1.0, 3.0]);
    assert_eq!(
        reset.texture_repeat,
        rai_engine_core::texture_library::default_repeat(
            "cube",
            [2.0, 1.0, 3.0],
            material.tile_meters
        )
    );
}

#[test]
fn every_figure_converts_to_a_valid_mesh_and_stays_closed_when_sculpted() {
    for kind in BoxShapeKind::all() {
        let mut mesh = figure_mesh(&figure(kind.as_str()));
        mesh.validate().expect("valid conversion");
        let top = mesh.bounds().1;
        for mode in SculptMode::ALL {
            let mut d = dab(mode, Vec3::new(0.0, top.y, 0.0));
            d.radius = 0.6;
            run(&mut mesh, &d);
        }
        mesh.validate().expect("valid after sculpting");
        assert_watertight(&mesh);
    }
}

#[test]
fn a_cube_is_subdivided_only_where_brushed() {
    let mut mesh = figure_mesh(&figure("cube"));
    let before = triangle_count(&mesh);
    let result = run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    assert!(result.changed && !result.capped);
    assert!(triangle_count(&mesh) > before * 4);
    // The bottom face is out of reach: still its two triangles.
    let bottom = mesh.submeshes[0]
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| {
            t.iter()
                .all(|&i| mesh.submeshes[0].positions[i as usize][1] < -0.499)
        })
        .count();
    assert!(bottom <= 8, "bottom triangles: {bottom}");
    assert_watertight(&mesh);
}

#[test]
fn pull_raises_push_sinks_and_invert_swaps_them() {
    let top = Vec3::new(0.0, 0.5, 0.0);
    let mut pulled = figure_mesh(&figure("cube"));
    run(&mut pulled, &dab(SculptMode::Pull, top));
    assert!((max_y(&pulled) - 0.62).abs() < 0.01, "{}", max_y(&pulled));

    let mut pushed = figure_mesh(&figure("cube"));
    run(&mut pushed, &dab(SculptMode::Push, top));
    assert!((max_y(&pushed) - 0.5).abs() < 1e-5);
    let centre = raycast(
        &pushed,
        Vec3::ONE,
        Vec3::new(0.001, 3.0, 0.002),
        Vec3::NEG_Y,
    );
    assert!((centre.expect("hit").0 - 2.62).abs() < 0.01, "{centre:?}");

    let mut inverted = figure_mesh(&figure("cube"));
    let mut d = dab(SculptMode::Push, top);
    d.invert = true;
    run(&mut inverted, &d);
    assert!((max_y(&inverted) - max_y(&pulled)).abs() < 1e-5);
}

#[test]
fn inflate_moves_along_each_normal() {
    let mut mesh = figure_mesh(&figure("sphere"));
    run(
        &mut mesh,
        &dab(SculptMode::Inflate, Vec3::new(0.5, 0.0, 0.0)),
    );
    assert!(mesh.bounds().1.x > 0.6);
    assert!(mesh.bounds().0.x > -0.51);
}

#[test]
fn smooth_and_flatten_reduce_a_bump_and_pinch_gathers_points() {
    let top = Vec3::new(0.0, 0.5, 0.0);
    let mut bump = figure_mesh(&figure("cube"));
    run(&mut bump, &dab(SculptMode::Pull, top));
    let height = max_y(&bump);
    for mode in [SculptMode::Smooth, SculptMode::Flatten] {
        let mut mesh = bump.clone();
        let mut d = dab(mode, Vec3::new(0.0, height, 0.0));
        d.amount = 1.0;
        for _ in 0..8 {
            run(&mut mesh, &d);
        }
        assert!(max_y(&mesh) < height - 0.02, "{mode:?}");
    }
    let mut pinched = bump.clone();
    let mut d = dab(SculptMode::Pinch, top);
    d.amount = 1.0;
    let near = |mesh: &MergedMesh| {
        mesh.submeshes[0]
            .positions
            .iter()
            .filter(|p| p[1] > 0.4 && p[0].hypot(p[2]) < 0.1)
            .count()
    };
    let before = near(&pinched);
    assert!(run(&mut pinched, &d).changed);
    assert!(near(&pinched) > before);
}

#[test]
fn caps_stop_subdivision_and_keep_the_mesh_closed() {
    let mut mesh = figure_mesh(&figure("cube"));
    let limits = Limits {
        vertices: 200,
        triangles: 200,
    };
    let mut capped = false;
    for _ in 0..4 {
        let result = apply_dab(
            &mut mesh,
            Vec3::ONE,
            &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)),
            0.01,
            limits,
        );
        capped |= result.capped;
    }
    assert!(capped);
    assert!(vertex_count(&mesh) <= 200 && triangle_count(&mesh) <= 200);
    assert_watertight(&mesh);
}

#[test]
fn normals_stay_hard_on_cube_edges_and_unit_length_on_the_bump() {
    let mut mesh = figure_mesh(&figure("cube"));
    run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    let sub = &mesh.submeshes[0];
    for n in &sub.normals {
        assert!((Vec3::from_array(*n).length() - 1.0).abs() < 1e-3);
    }
    assert!(sub.normals.iter().any(|n| n[1] > 0.99), "flat top kept");
}

#[test]
fn a_dab_away_from_the_surface_changes_nothing() {
    let mut mesh = figure_mesh(&figure("cube"));
    let before = mesh.clone();
    let result = run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(9.0, 9.0, 9.0)));
    assert!(!result.changed);
    assert_eq!(mesh, before);
}

#[test]
fn brush_radius_is_measured_with_the_entity_scale() {
    let scale = Vec3::new(4.0, 1.0, 1.0);
    let mut mesh = figure_mesh(&figure("cube"));
    apply_dab(
        &mut mesh,
        scale,
        &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)),
        0.1,
        Limits::default(),
    );
    // Stored unscaled: the 0.4 m brush covers only 0.1 local units in x.
    let lifted = mesh.submeshes[0]
        .positions
        .iter()
        .filter(|p| p[1] > 0.5001)
        .map(|p| p[0].abs())
        .fold(0.0, f32::max);
    assert!(lifted > 0.0 && lifted <= 0.1001, "{lifted}");
}

#[test]
fn mirrored_dabs_keep_the_shape_symmetric() {
    let d = dab(SculptMode::Pull, Vec3::new(0.3, 0.5, 0.0));
    let dabs = mirrored(d, [true, false, false]);
    assert_eq!(dabs.len(), 2);
    assert_eq!(mirrored(d, [false, false, true]).len(), 1);
    let mut mesh = figure_mesh(&figure("cube"));
    for d in dabs {
        run(&mut mesh, &d);
    }
    let lift = |x: f32| {
        3.0 - raycast(&mesh, Vec3::ONE, Vec3::new(x, 3.0, 0.001), Vec3::NEG_Y)
            .expect("hit")
            .0
    };
    assert!((lift(0.3) - lift(-0.3)).abs() < 0.02);
    assert!(lift(0.3) > 0.55);
}

#[test]
fn a_sculpted_figure_survives_save_and_load_and_resets_to_the_original() {
    let shape = figure("cylinder");
    let mut mesh = figure_mesh(&shape);
    run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    let json = serde_json::to_string(&mesh).expect("serialize");
    let loaded: MergedMesh = serde_json::from_str(&json).expect("deserialize");
    loaded.validate().expect("valid");
    assert_eq!(loaded, mesh);
    let state = original_state(&loaded, [2.0, 3.0, 4.0]).expect("resettable");
    let SculptState { box_shape, mesh } = state;
    assert!(mesh.is_none());
    let restored = box_shape.expect("figure");
    assert_eq!(restored.shape, "cylinder");
    assert_eq!(
        [restored.width, restored.height, restored.depth],
        [2.0, 3.0, 4.0]
    );
}

#[test]
fn a_textured_figure_keeps_its_texture_and_tiling_when_sculpted_and_reset() {
    let path = "assets/textures/shapes/red_brick.raiasset";
    let shape = BoxShapeSnapshot {
        texture_path: Some(path.to_string()),
        texture_repeat: [3.0, 2.0],
        ..figure("cube")
    };
    let mut mesh = figure_mesh(&shape);
    run(&mut mesh, &dab(SculptMode::Pull, Vec3::new(0.0, 0.5, 0.0)));
    let sub = &mesh.submeshes[0];
    assert_eq!(sub.texture_path.as_deref(), Some(path));
    let max_uv = |axis: usize| sub.uvs.iter().map(|uv| uv[axis]).fold(0.0, f32::max);
    assert_eq!([max_uv(0), max_uv(1)], [3.0, 2.0]);
    let restored = original_state(&mesh, [1.0; 3])
        .and_then(|state| state.box_shape)
        .expect("figure");
    assert_eq!(restored.texture_path.as_deref(), Some(path));
    assert_eq!(restored.texture_repeat, [3.0, 2.0]);
}

#[test]
fn a_nested_origin_is_rejected() {
    let base = figure_mesh(&figure("cube"));
    let mut outer = base.clone();
    outer.origin = Some(SculptOrigin::Merged(Box::new(base)));
    assert!(outer.validate().is_err(), "origin with its own origin");
}
