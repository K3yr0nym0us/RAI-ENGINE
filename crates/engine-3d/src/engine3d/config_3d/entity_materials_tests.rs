use super::*;

fn submesh(
    color: [f32; 4],
    texture: Option<&str>,
    repeat: [f32; 2],
    uv: [f32; 2],
) -> MergedSubmesh {
    MergedSubmesh {
        color,
        texture_path: texture.map(str::to_string),
        texture_repeat: repeat,
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![uv; 3],
        indices: vec![0, 1, 2],
    }
}

fn mesh(submeshes: Vec<MergedSubmesh>, origin: Option<SculptOrigin>) -> MergedMesh {
    MergedMesh {
        submeshes,
        parts: vec![crate::engine3d::merge::data::MergedPart {
            center: [0.5, 0.5, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            half: [0.5, 0.5, 0.0],
        }],
        origin,
    }
}

#[test]
fn report_materials_dedups_by_material_and_keeps_stable_index() {
    let white = [1.0, 1.0, 1.0, 1.0];
    let mesh = mesh(
        vec![
            submesh(
                white,
                Some("textures/shapes/lib_brick.raiasset"),
                [2.0, 2.0],
                [0.0, 0.0],
            ),
            submesh([0.2, 0.4, 0.6, 1.0], None, [1.0, 1.0], [0.0, 0.0]),
            submesh(
                white,
                Some("textures/shapes/lib_brick.raiasset"),
                [2.0, 2.0],
                [0.0, 0.0],
            ),
        ],
        None,
    );
    let (materials, total) = report_materials(&mesh);
    assert_eq!(total, 2);
    assert_eq!(materials.len(), 2);
    assert_eq!(materials[0].index, 0);
    assert_eq!(materials[0].texture.as_deref(), Some("library:brick"));
    assert_eq!(materials[0].texture_repeat, [2.0, 2.0]);
    assert_eq!(materials[1].index, 1);
    assert!(materials[1].texture.is_none());
    assert_eq!(materials[1].color, [0.2, 0.4, 0.6, 1.0]);
}

#[test]
fn report_materials_caps_the_list_and_reports_the_total() {
    let submeshes: Vec<MergedSubmesh> = (0..(MAX_LISTED_MATERIALS + 3))
        .map(|i| {
            submesh(
                [i as f32 / 64.0, 0.0, 0.0, 1.0],
                None,
                [1.0, 1.0],
                [0.0, 0.0],
            )
        })
        .collect();
    let (materials, total) = report_materials(&mesh(submeshes, None));
    assert_eq!(materials.len(), MAX_LISTED_MATERIALS);
    assert_eq!(total, (MAX_LISTED_MATERIALS + 3) as u32);
    assert_eq!(
        materials.last().map(|m| m.index),
        Some((MAX_LISTED_MATERIALS - 1) as u32)
    );
}

#[test]
fn changing_repeat_rescales_uvs_to_keep_real_size_tiling() {
    let mut sub = submesh([1.0; 4], None, [2.0, 1.0], [0.5, 0.25]);
    replace_submesh_material(&mut sub, Some("x.raiasset".into()), [0.5; 4], [4.0, 2.0]);
    assert_eq!(sub.texture_repeat, [4.0, 2.0]);
    assert!((sub.uvs[0][0] - 1.0).abs() < 1e-6);
    assert!((sub.uvs[0][1] - 0.5).abs() < 1e-6);
}

#[test]
fn applying_material_keeps_sculpt_reset_origin_consistent() {
    let shape = BoxShapeSnapshot {
        shape: "cube".into(),
        color: [0.8, 0.8, 0.8, 1.0],
        texture_repeat: [1.0, 1.0],
        ..Default::default()
    };
    let mut sculpted = mesh(
        vec![submesh(shape.color, None, [1.0, 1.0], [0.0, 0.0])],
        Some(SculptOrigin::Figure(shape)),
    );
    let key = material_key(
        sculpted.submeshes[0].color,
        None,
        sculpted.submeshes[0].texture_repeat,
    );
    let replacement: Replacement = (
        key,
        Some("textures/shapes/lib_brick.raiasset".into()),
        [1.0, 0.5, 0.25, 1.0],
        [2.0, 2.0],
    );
    apply_replacements_to_origin(&mut sculpted, std::slice::from_ref(&replacement));
    match sculpted.origin.as_ref() {
        Some(SculptOrigin::Figure(shape)) => {
            assert_eq!(shape.color, [1.0, 0.5, 0.25, 1.0]);
            assert_eq!(
                shape.texture_path.as_deref(),
                Some("textures/shapes/lib_brick.raiasset")
            );
            assert_eq!(shape.texture_repeat, [2.0, 2.0]);
        }
        other => panic!("unexpected origin: {other:?}"),
    }
}
