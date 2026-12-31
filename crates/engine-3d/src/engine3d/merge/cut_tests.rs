use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use glam::{Quat, Vec3};

use super::cut::{CutGeometry, CutShape, cut_extrusion_range, cut_intersects_mesh, subtract_cut};
use super::data::MergedMesh;
use crate::engine3d::config_3d::sculpt::figure_mesh;
use crate::engine3d::config_3d::sculpt::geometry::raycast;
use crate::engine3d::ecs::Transform;
use crate::engine3d::ipc::BoxShapeSnapshot;

const SHAPES: [CutShape; 4] = [
    CutShape::Circle,
    CutShape::Square,
    CutShape::Rectangle,
    CutShape::Triangle,
];

fn cube() -> MergedMesh {
    figure_mesh(&BoxShapeSnapshot {
        shape: "cube".to_string(),
        width: 1.0,
        height: 1.0,
        depth: 1.0,
        ..Default::default()
    })
}

fn cut(
    mesh: &MergedMesh,
    transform: &Transform,
    geometry: CutGeometry,
) -> Result<MergedMesh, String> {
    subtract_cut(
        mesh,
        transform,
        &geometry,
        &AtomicBool::new(false),
        |_, _| {},
    )
}

fn front_cut(shape: CutShape, width: f32, height: f32, depth: Option<f32>) -> CutGeometry {
    CutGeometry {
        shape,
        position: Vec3::new(0.0, 0.0, 0.5),
        normal: Vec3::new(0.0, 0.0, -1.0),
        width,
        height,
        depth,
        rotation_degrees: 0.0,
    }
}

fn triangles(mesh: &MergedMesh) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    mesh.submeshes.iter().flat_map(|sub| {
        sub.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| Vec3::from_array(sub.positions[i as usize])))
    })
}

fn assert_watertight(mesh: &MergedMesh) {
    let key = |p: Vec3| (p * 10_000.0).round().as_ivec3().to_array();
    let mut edges: HashMap<([i32; 3], [i32; 3]), i32> = HashMap::new();
    for t in triangles(mesh) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            if a != b {
                *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
    }
    let open = edges.values().filter(|&&v| v != 0).count();
    assert_eq!(open, 0, "open edges");
}

fn volume(mesh: &MergedMesh) -> f32 {
    triangles(mesh)
        .map(|t| t[0].dot(t[1].cross(t[2])) / 6.0)
        .sum()
}

fn ray_hits(mesh: &MergedMesh, origin: Vec3, direction: Vec3) -> bool {
    raycast(mesh, Vec3::ONE, origin, direction).is_some()
}

#[test]
fn every_shape_cuts_through_and_keeps_a_watertight_textured_solid() {
    let source = cube();
    for shape in SHAPES {
        let result = cut(
            &source,
            &Transform::default(),
            front_cut(shape, 0.4, 0.3, None),
        )
        .unwrap_or_else(|error| panic!("{} through cut: {error}", shape.key()));
        result.validate().expect("valid cut mesh");
        assert_watertight(&result);
        assert!(volume(&result) < 0.99, "{} removed no volume", shape.key());
        assert!(
            !ray_hits(&result, Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0)),
            "{} hole is closed",
            shape.key()
        );
        assert!(
            ray_hits(
                &result,
                Vec3::new(0.45, 0.45, 2.0),
                Vec3::new(0.0, 0.0, -1.0)
            ),
            "{} cut the outer cube",
            shape.key()
        );
        assert!(
            result.origin.is_some(),
            "{} lost its reset origin",
            shape.key()
        );
        assert_eq!(result.submeshes[0].color, source.submeshes[0].color);
        assert_eq!(
            result.submeshes[0].texture_path,
            source.submeshes[0].texture_path
        );
    }
}

#[test]
fn every_shape_cuts_a_partial_blind_hole() {
    let source = cube();
    let through_volume = volume(
        &cut(
            &source,
            &Transform::default(),
            front_cut(CutShape::Square, 0.4, 0.4, None),
        )
        .expect("through"),
    );
    for shape in SHAPES {
        let result = cut(
            &source,
            &Transform::default(),
            front_cut(shape, 0.4, 0.4, Some(0.25)),
        )
        .unwrap_or_else(|error| panic!("{} partial cut: {error}", shape.key()));
        assert_watertight(&result);
        let partial_volume = volume(&result);
        assert!(partial_volume < 0.99, "{} removed nothing", shape.key());
        assert!(
            partial_volume > through_volume,
            "{} partial cut removed as much as a through cut",
            shape.key()
        );
        let hit = raycast(
            &result,
            Vec3::ONE,
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(0.0, 0.0, -1.0),
        )
        .expect("blind hole bottom must remain");
        assert!(
            (hit.0 - 1.75).abs() < 0.02,
            "{} blind hole depth wrong: {}",
            shape.key(),
            hit.0
        );
    }
}

#[test]
fn a_cut_that_misses_or_deletes_the_whole_object_is_rejected() {
    let source = cube();
    let miss = CutGeometry {
        shape: CutShape::Circle,
        position: Vec3::new(3.0, 0.0, 0.0),
        normal: Vec3::new(0.0, 0.0, -1.0),
        width: 0.2,
        height: 0.2,
        depth: None,
        rotation_degrees: 0.0,
    };
    let error = cut(&source, &Transform::default(), miss).expect_err("miss must fail");
    assert!(error.contains("missed"), "{error}");

    let whole = CutGeometry {
        shape: CutShape::Square,
        position: Vec3::new(0.0, 0.0, 0.0),
        normal: Vec3::new(0.0, 0.0, -1.0),
        width: 2.0,
        height: 2.0,
        depth: None,
        rotation_degrees: 0.0,
    };
    let error = cut(&source, &Transform::default(), whole).expect_err("whole delete must fail");
    assert!(error.contains("whole object"), "{error}");
}

#[test]
fn an_entity_can_be_cut_twice_and_stays_closed() {
    let source = cube();
    let first = cut(
        &source,
        &Transform::default(),
        CutGeometry {
            shape: CutShape::Circle,
            position: Vec3::new(0.2, 0.0, 0.5),
            normal: Vec3::new(0.0, 0.0, -1.0),
            width: 0.2,
            height: 0.2,
            depth: None,
            rotation_degrees: 0.0,
        },
    )
    .expect("first cut");
    let second = cut(
        &first,
        &Transform::default(),
        CutGeometry {
            shape: CutShape::Square,
            position: Vec3::new(-0.2, 0.0, 0.5),
            normal: Vec3::new(0.0, 0.0, -1.0),
            width: 0.2,
            height: 0.2,
            depth: None,
            rotation_degrees: 0.0,
        },
    )
    .expect("second cut");
    assert_watertight(&second);
    for x in [0.2, -0.2] {
        assert!(
            !ray_hits(&second, Vec3::new(x, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0)),
            "hole at x={x} is closed"
        );
    }
    assert!(volume(&second) < volume(&first));
}

#[test]
fn a_rotated_object_is_cut_in_world_space_and_keeps_its_transform() {
    let source = cube();
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
    let transform = Transform {
        position: Vec3::new(2.0, 1.0, -3.0),
        rotation,
        scale: Vec3::ONE,
    };
    let world_position = transform.position + rotation * Vec3::new(0.0, 0.0, 0.5);
    let result = cut(
        &source,
        &transform,
        CutGeometry {
            shape: CutShape::Circle,
            position: world_position,
            normal: rotation * Vec3::new(0.0, 0.0, -1.0),
            width: 0.25,
            height: 0.25,
            depth: None,
            rotation_degrees: 15.0,
        },
    )
    .expect("rotated cut");
    assert_watertight(&result);
    // The result stays in the entity's local space, so the local ray through
    // the cut face centre passes through the hole.
    assert!(!ray_hits(
        &result,
        Vec3::new(0.0, 0.0, 2.0),
        Vec3::new(0.0, 0.0, -1.0)
    ));
    assert!(volume(&result) < 0.99);
}

#[test]
fn intersection_matches_the_real_cutter_volume() {
    let source = cube();
    let transform = Transform::default();
    let hit = front_cut(CutShape::Circle, 0.4, 0.4, Some(0.25));
    assert!(cut_intersects_mesh(&source, &transform, &hit));
    let miss = CutGeometry {
        position: Vec3::new(2.0, 0.0, 0.5),
        ..hit
    };
    assert!(!cut_intersects_mesh(&source, &transform, &miss));
    let shallow = CutGeometry {
        position: Vec3::new(0.0, 0.0, 0.9),
        depth: Some(0.05),
        ..hit
    };
    assert!(!cut_intersects_mesh(&source, &transform, &shallow));
    let whole = front_cut(CutShape::Square, 3.0, 3.0, None);
    assert!(cut_intersects_mesh(&source, &transform, &whole));
}

#[test]
fn extrusion_range_matches_depth_and_through_bounds() {
    let source = cube();
    let transform = Transform::default();
    let normal = Vec3::new(0.0, 0.0, -1.0);
    let position = Vec3::new(0.0, 0.0, 0.5);
    let (start, end) = cut_extrusion_range(&source, &transform, position, normal, Some(0.25))
        .expect("depth range");
    assert!((end - start - 0.252).abs() < 1e-3, "margined depth");
    let (start, end) =
        cut_extrusion_range(&source, &transform, position, normal, None).expect("through range");
    assert!(
        (end - start - 1.004).abs() < 1e-3,
        "whole cube plus margins"
    );
}
