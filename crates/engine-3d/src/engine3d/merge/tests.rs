use std::collections::HashMap;

use std::sync::atomic::{AtomicBool, Ordering};

use glam::{Quat, Vec3};

use super::data::{MergedMesh, MergedPart, MergedSubmesh, SculptOrigin};
use super::sources::{figure_solid, merged_solid};
use super::union::{
    MERGE_CANCELLED, Material, SourceSolid, Union, union_solids, union_solids_with_progress,
};
use crate::engine3d::ecs::Transform;
use crate::engine3d::engine::load_proyect::SavedEntity3D;
use crate::engine3d::ipc::BoxShapeSnapshot;

type Figure = (&'static str, [f32; 4], Vec3, Quat, Vec3);

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn cube(color: [f32; 4], position: [f32; 3]) -> Figure {
    (
        "cube",
        color,
        Vec3::from_array(position),
        Quat::IDENTITY,
        Vec3::ONE,
    )
}

fn solids(figures: &[Figure]) -> (Vec<SourceSolid>, Vec<Material>) {
    let mut materials = Vec::new();
    let solids = figures
        .iter()
        .map(|&(shape, color, position, rotation, scale)| {
            let snapshot = BoxShapeSnapshot {
                shape: shape.to_string(),
                color,
                ..Default::default()
            };
            let transform = Transform {
                position,
                rotation,
                scale,
            };
            figure_solid(&snapshot, &transform, &mut materials).expect("solid")
        })
        .collect();
    (solids, materials)
}

fn union(figures: &[Figure]) -> Union {
    let (solids, materials) = solids(figures);
    union_solids(&solids, &materials).expect("union")
}

fn triangles(mesh: &MergedMesh) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    mesh.submeshes.iter().flat_map(|sub: &MergedSubmesh| {
        sub.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| Vec3::from_array(sub.positions[i as usize])))
    })
}

/// Every directed edge is cancelled by the opposite one across all submeshes.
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

fn area(mesh: &MergedMesh) -> f32 {
    triangles(mesh)
        .map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5)
        .sum()
}

fn submesh_area(sub: &MergedSubmesh) -> f32 {
    sub.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| Vec3::from_array(sub.positions[i as usize]));
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}

type TexturedFigure<'a> = (&'a str, [f32; 4], [f32; 2], [f32; 3]);

fn textured_solids(figures: &[TexturedFigure<'_>]) -> (Vec<SourceSolid>, Vec<Material>) {
    let mut materials = Vec::new();
    let solids = figures
        .iter()
        .map(|&(texture, color, repeat, position)| {
            let snapshot = BoxShapeSnapshot {
                shape: "cube".to_string(),
                color,
                texture_path: Some(texture.to_string()),
                texture_repeat: repeat,
                ..Default::default()
            };
            let transform = Transform {
                position: Vec3::from_array(position),
                ..Default::default()
            };
            figure_solid(&snapshot, &transform, &mut materials).expect("solid")
        })
        .collect();
    (solids, materials)
}

fn assert_textured_submesh(
    mesh: &MergedMesh,
    texture: &str,
    color: [f32; 4],
    repeat: [f32; 2],
    expected_area: f32,
) {
    let sub = mesh
        .submeshes
        .iter()
        .find(|sub| sub.texture_path.as_deref() == Some(texture))
        .unwrap_or_else(|| panic!("missing submesh for {texture}"));
    assert_eq!(sub.color, color);
    assert_eq!(sub.texture_repeat, repeat);
    assert_close(submesh_area(sub), expected_area);
    for axis in 0..2 {
        let max_uv = sub.uvs.iter().map(|uv| uv[axis]).fold(f32::MIN, f32::max);
        let min_uv = sub.uvs.iter().map(|uv| uv[axis]).fold(f32::MAX, f32::min);
        assert_close(min_uv, 0.0);
        assert_close(max_uv, repeat[axis]);
    }
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 2e-2,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn flush_cubes_weld_and_lose_the_shared_faces() {
    let out = union(&[cube(RED, [0.0; 3]), cube(BLUE, [1.0, 0.0, 0.0])]);
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 2.0);
    // Two 1 m cubes minus the two hidden contact faces.
    assert_close(area(&out.mesh), 10.0);
    assert_eq!(out.mesh.submeshes.len(), 2);
    assert_eq!(out.mesh.parts.len(), 2);
    assert!((out.pivot.x - 0.5).abs() < 1e-6);
}

#[test]
fn placement_gap_and_partial_contact_still_weld() {
    let out = union(&[cube(RED, [0.0; 3]), cube(RED, [1.0002, 0.5, 0.25])]);
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 2.0);
    assert_close(area(&out.mesh), 12.0 - 2.0 * 0.5 * 0.75);
}

#[test]
fn overlapping_volume_is_removed() {
    let out = union(&[cube(RED, [0.0; 3]), cube(BLUE, [0.5, 0.0, 0.0])]);
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 1.5);
    assert_close(area(&out.mesh), 8.0);
}

#[test]
fn touching_cubes_remove_hidden_faces_and_keep_each_material_texture() {
    let brick = ("library:brick", RED, [2.0, 1.0], [0.0; 3]);
    let wood = ("library:wood", BLUE, [1.0, 3.0], [1.0, 0.0, 0.0]);
    let (solids, materials) = textured_solids(&[brick, wood]);
    let out = union_solids(&solids, &materials).expect("union");
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 2.0);
    assert_close(area(&out.mesh), 10.0);
    assert_eq!(out.mesh.submeshes.len(), 2);
    assert_textured_submesh(&out.mesh, brick.0, RED, brick.2, 5.0);
    assert_textured_submesh(&out.mesh, wood.0, BLUE, wood.2, 5.0);
}

#[test]
fn overlapping_cubes_remove_internal_faces_and_keep_each_material_texture() {
    let brick = ("library:brick", RED, [2.0, 1.0], [0.0; 3]);
    let wood = ("library:wood", BLUE, [1.0, 3.0], [0.5, 0.0, 0.0]);
    let (solids, materials) = textured_solids(&[brick, wood]);
    let out = union_solids(&solids, &materials).expect("union");
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 1.5);
    assert_close(area(&out.mesh), 8.0);
    assert_eq!(out.mesh.submeshes.len(), 2);
    // Each material keeps its outer face and its own tiling; their areas no
    // longer sum with the removed internal faces.
    for (texture, color, repeat) in [(brick.0, RED, brick.2), (wood.0, BLUE, wood.2)] {
        let sub = out
            .mesh
            .submeshes
            .iter()
            .find(|sub| sub.texture_path.as_deref() == Some(texture))
            .unwrap_or_else(|| panic!("missing submesh for {texture}"));
        assert_eq!(sub.color, color);
        assert_eq!(sub.texture_repeat, repeat);
        assert!(submesh_area(sub) > 0.0);
        let max_u = sub.uvs.iter().map(|uv| uv[0]).fold(f32::MIN, f32::max);
        let max_v = sub.uvs.iter().map(|uv| uv[1]).fold(f32::MIN, f32::max);
        assert_close(max_u, repeat[0]);
        assert_close(max_v, repeat[1]);
    }
}

#[test]
fn rounded_cubes_fuse_into_a_closed_solid() {
    let rounded = BoxShapeSnapshot {
        shape: "cube".to_string(),
        color: RED,
        edge_radii: Some([0.15; 12]),
        ..Default::default()
    };
    let sharp = BoxShapeSnapshot {
        color: BLUE,
        ..Default::default()
    };
    let mut materials = Vec::new();
    let first = figure_solid(&rounded, &Transform::default(), &mut materials).expect("rounded");
    let second = figure_solid(
        &sharp,
        &Transform {
            position: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        },
        &mut materials,
    )
    .expect("sharp");
    let out = union_solids(&[first, second], &materials).expect("rounded union");
    assert_watertight(&out.mesh);
    // The fillets remove a little volume from the rounded half; nothing overlaps.
    let rounded_volume = volume(&out.mesh);
    assert!(
        rounded_volume > 1.8 && rounded_volume <= 2.01,
        "{rounded_volume}"
    );
    assert_eq!(out.mesh.submeshes.len(), 2);
}

#[test]
fn non_watertight_sources_are_rejected_explicitly() {
    let open = MergedMesh {
        submeshes: vec![MergedSubmesh {
            color: RED,
            texture_path: None,
            texture_repeat: [1.0, 1.0],
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            indices: vec![0, 1, 2],
        }],
        parts: vec![MergedPart {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            half: [0.5; 3],
        }],
        origin: None,
    };
    let mut materials = Vec::new();
    let bad = merged_solid(&open, &Transform::default(), &mut materials).expect("source solid");
    let good = figure_solid(
        &BoxShapeSnapshot::default(),
        &Transform::default(),
        &mut materials,
    )
    .expect("cube");
    let error = union_solids(&[bad, good], &materials).expect_err("open mesh must fail");
    assert!(
        error.contains("closed solid") || error.contains("no volume"),
        "{error}"
    );
}

#[test]
fn disjoint_parts_stay_in_one_mesh() {
    let out = union(&[cube(RED, [0.0; 3]), cube(RED, [3.0, 0.0, 0.0])]);
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 2.0);
    assert_eq!(out.mesh.submeshes.len(), 1);
}

#[test]
fn rotated_flush_parts_merge() {
    let turn = Quat::from_rotation_y(0.7);
    let side = turn * Vec3::X;
    let out = union(&[
        ("cube", RED, Vec3::ZERO, turn, Vec3::ONE),
        ("cube", BLUE, side, turn, Vec3::ONE),
    ]);
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 2.0);
    assert_close(area(&out.mesh), 10.0);
}

#[test]
fn arch_on_cube_keeps_the_opening() {
    let out = union(&[
        cube(RED, [0.0, 0.0, 0.0]),
        (
            "arch",
            BLUE,
            Vec3::new(0.0, 1.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        ),
    ]);
    assert_watertight(&out.mesh);
    // A ray along Z through the opening hits nothing; through the cube it does.
    let hits = |point: Vec3| {
        triangles(&out.mesh).any(|t| {
            let p = point - out.pivot.as_vec3();
            let side = |a: Vec3, b: Vec3| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let (s0, s1, s2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
            (s0 > 1e-6 && s1 > 1e-6 && s2 > 1e-6) || (s0 < -1e-6 && s1 < -1e-6 && s2 < -1e-6)
        })
    };
    assert!(!hits(Vec3::new(0.01, 0.67, 0.0)), "arch opening was filled");
    assert!(hits(Vec3::new(0.01, 0.01, 0.0)), "cube face is missing");
}

#[test]
fn every_figure_pair_unites_into_a_closed_solid() {
    for kind in crate::engine3d::mesh::BoxShapeKind::all() {
        let name = kind.as_str();
        let out = union(&[
            cube(RED, [0.0; 3]),
            (
                name,
                BLUE,
                Vec3::new(0.3, 0.8, 0.1),
                Quat::IDENTITY,
                Vec3::ONE,
            ),
        ]);
        assert_watertight(&out.mesh);
        assert!(volume(&out.mesh) > 1.0, "{name}");
    }
}

#[test]
fn uvs_and_materials_survive_and_merged_meshes_merge_again() {
    let mut first = union(&[cube(RED, [0.0; 3]), cube(BLUE, [1.0, 0.0, 0.0])]);
    first.mesh.origin = Some(SculptOrigin::Figure(BoxShapeSnapshot::default()));
    for sub in &first.mesh.submeshes {
        assert!(
            sub.uvs
                .iter()
                .flatten()
                .all(|v| (-1e-4..=1.0001).contains(v))
        );
    }
    let mut materials = Vec::new();
    let again = merged_solid(
        &first.mesh,
        &Transform {
            position: first.pivot.as_vec3(),
            ..Default::default()
        },
        &mut materials,
    )
    .expect("merged source");
    let third = figure_solid(
        &BoxShapeSnapshot {
            color: RED,
            ..Default::default()
        },
        &Transform {
            position: Vec3::new(0.0, 1.0, 0.0),
            ..Default::default()
        },
        &mut materials,
    )
    .expect("figure");
    let out = union_solids(&[again, third], &materials).expect("second union");
    assert_watertight(&out.mesh);
    assert_close(volume(&out.mesh), 3.0);
    assert_eq!(out.mesh.parts.len(), 3);
    assert_eq!(out.mesh.submeshes.len(), 2);
    assert!(out.mesh.origin.is_none());
}

#[test]
fn persisted_mesh_round_trips_and_rejects_bad_data() {
    let mesh = union(&[cube(RED, [0.0; 3]), cube(BLUE, [1.0, 0.0, 0.0])]).mesh;
    let json = serde_json::to_string(&mesh).expect("serialize");
    let back: MergedMesh = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, mesh);
    assert!(back.validate().is_ok());

    let mut broken = mesh.clone();
    broken.submeshes[0].indices[0] = u32::MAX;
    assert!(broken.validate().is_err());
    let mut broken = mesh.clone();
    broken.submeshes[0].positions[0][0] = f32::NAN;
    assert!(broken.validate().is_err());
    let mut broken = mesh.clone();
    broken.submeshes[0].uvs.pop();
    assert!(broken.validate().is_err());
    let mut broken = mesh;
    broken.parts.clear();
    assert!(broken.validate().is_err());
}

#[test]
fn merged_mesh_survives_the_manifest_schema() {
    let mesh = union(&[cube(RED, [0.0; 3]), cube(BLUE, [1.0, 0.0, 0.0])]).mesh;
    let manifest = serde_json::json!({
        "id": 4, "name": "Merged", "category": "object", "model": super::MERGED_MARKER,
        "position": [0.5, 0.0, 0.0], "scale": [1.0, 1.0, 1.0], "merged_mesh": mesh,
    });
    let entity: SavedEntity3D = serde_json::from_value(manifest).expect("entity");
    let saved = serde_json::to_value(&entity).expect("serialize");
    let again: SavedEntity3D = serde_json::from_value(saved).expect("reload");
    assert_eq!(again.merged_mesh.as_deref(), Some(&mesh));
    assert_eq!(
        crate::engine3d::entity_save_meta::entity_path_marker(&again.model),
        Some(super::MERGED_MARKER)
    );
}

#[test]
fn figure_glass_alpha_survives_manifest_and_merge() {
    let shape = BoxShapeSnapshot {
        color: [0.3, 0.6, 1.0, 0.4],
        ..Default::default()
    };
    let manifest = serde_json::json!({
        "id": 6, "name": "Glass", "category": "object", "model": "[Box]",
        "position": [0.0, 0.0, 0.0], "scale": [1.0, 1.0, 1.0],
        "box_shape": shape,
    });
    let entity: SavedEntity3D = serde_json::from_value(manifest).expect("entity");
    assert_eq!(
        entity.box_shape.as_ref().map(|shape| shape.color),
        Some([0.3, 0.6, 1.0, 0.4])
    );
    let saved = serde_json::to_value(&entity).expect("serialize");
    let again: SavedEntity3D = serde_json::from_value(saved).expect("reload");
    assert_eq!(
        again.box_shape.as_ref().map(|shape| shape.color),
        Some([0.3, 0.6, 1.0, 0.4])
    );
    let out = union(&[
        (
            "cube",
            [0.3, 0.6, 1.0, 0.4],
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ONE,
        ),
        cube(RED, [1.0, 0.0, 0.0]),
    ]);
    assert!(
        out.mesh
            .submeshes
            .iter()
            .any(|sub| (sub.color[3] - 0.4).abs() < 1e-6),
        "merged submesh keeps the per-material glass alpha"
    );
}

#[test]
fn collider_triangles_follow_scale_and_mirroring() {
    let mesh = union(&[cube(RED, [0.0; 3]), cube(RED, [1.0, 0.0, 0.0])]).mesh;
    let (vertices, tris) = mesh.collision_triangles(Vec3::new(-2.0, 1.0, 1.0));
    let volume: f32 = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| vertices[i as usize]);
            a.dot(b.cross(c)) / 6.0
        })
        .sum();
    assert_close(volume, 4.0);
}

#[test]
fn union_reports_progress_per_piece() {
    let (solids, materials) = solids(&[
        cube(RED, [0.0; 3]),
        cube(BLUE, [1.0, 0.0, 0.0]),
        cube(RED, [3.0, 0.0, 0.0]),
    ]);
    let mut progress = Vec::new();
    let out = union_solids_with_progress(
        &solids,
        &materials,
        &AtomicBool::new(false),
        |done, total| progress.push((done, total)),
    )
    .expect("union");
    assert_close(volume(&out.mesh), 3.0);
    assert_eq!(progress, vec![(1, 3), (2, 3), (3, 3)]);
}

#[test]
fn union_stops_between_pieces_when_cancelled() {
    let (solids, materials) = solids(&[
        cube(RED, [0.0; 3]),
        cube(BLUE, [1.0, 0.0, 0.0]),
        cube(RED, [3.0, 0.0, 0.0]),
    ]);
    let cancel = AtomicBool::new(false);
    let mut progress = Vec::new();
    let error = union_solids_with_progress(&solids, &materials, &cancel, |done, _| {
        progress.push(done);
        cancel.store(true, Ordering::Relaxed);
    })
    .expect_err("cancelled");
    assert_eq!(error, MERGE_CANCELLED);
    assert_eq!(progress, vec![1]);
}
