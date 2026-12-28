use super::*;
use crate::engine3d::config_3d::model_asset::AnimChannel;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

// Joint positions shared by the source/target test rigs below:
// 0 Hips, 1 Spine, 2 Chest, 3 Head, 4/5 UpperArm L/R,
// 6/7 LowerArm L/R, 8/9 UpperLeg L/R, 10/11 LowerLeg L/R, 12/13 Foot L/R.
pub(super) const JOINTS: usize = 14;
pub(super) const HIPS: usize = 0;
pub(super) const SPINE: usize = 1;
pub(super) const HEAD: usize = 3;
pub(super) const UPPER_ARM_L: usize = 4;
pub(super) const UPPER_ARM_R: usize = 5;
pub(super) const LOWER_ARM_L: usize = 6;
pub(super) const LOWER_LEG_L: usize = 10;

pub(super) fn source_names() -> [&'static str; JOINTS] {
    [
        "mixamorig:Hips",
        "mixamorig:Spine",
        "mixamorig:Spine2",
        "mixamorig:Head",
        "mixamorig:LeftArm",
        "mixamorig:RightArm",
        "mixamorig:LeftForeArm",
        "mixamorig:RightForeArm",
        "mixamorig:LeftUpLeg",
        "mixamorig:RightUpLeg",
        "mixamorig:LeftLeg",
        "mixamorig:RightLeg",
        "mixamorig:LeftFoot",
        "mixamorig:RightFoot",
    ]
}

pub(super) fn target_names() -> [&'static str; JOINTS] {
    [
        "Hips",
        "Spine",
        "Chest",
        "Head",
        "LeftUpperArm",
        "RightUpperArm",
        "LeftLowerArm",
        "RightLowerArm",
        "LeftUpperLeg",
        "RightUpperLeg",
        "LeftLowerLeg",
        "RightLowerLeg",
        "LeftFoot",
        "RightFoot",
    ]
}

pub(super) fn test_asset(names: &[&str], bind_local: Vec<Mat4>) -> ModelAsset {
    ModelAsset {
        instance_id: model_asset::next_model_asset_id(),
        path: String::new(),
        joint_parents: vec![None; names.len()],
        inverse_bind: vec![Mat4::IDENTITY.to_cols_array_2d(); names.len()],
        bind_local,
        joint_prefix_world: vec![Mat4::IDENTITY; names.len()],
        joint_names: names.iter().map(|n| n.to_string()).collect(),
        parts: Vec::new(),
        clips: Vec::new(),
        mesh_normalize: Mat4::IDENTITY,
        facing_forward_xz: glam::Vec2::X,
        joint_gltf_nodes: Vec::new(),
        gltf_scene_parents: HashMap::new(),
        gltf_bind_node_local: HashMap::new(),
        bind_pose_from_ibm: false,
    }
}

pub(super) fn rotation_channel(joint_index: usize, rotation: Quat) -> AnimChannel {
    let key = |time: f32| AnimKeyframe {
        time,
        translation: None,
        rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
        scale: None,
    };
    AnimChannel {
        joint_index,
        property: AnimProperty::Rotation,
        keyframes: vec![key(0.0), key(1.0)],
    }
}

pub(super) fn translation_channel(joint_index: usize, translation: [f32; 3]) -> AnimChannel {
    let key = |time: f32| AnimKeyframe {
        time,
        translation: Some(translation),
        rotation: None,
        scale: None,
    };
    AnimChannel {
        joint_index,
        property: AnimProperty::Translation,
        keyframes: vec![key(0.0), key(1.0)],
    }
}

pub(super) fn moving_translation_channel(
    joint_index: usize,
    from: [f32; 3],
    to: [f32; 3],
) -> AnimChannel {
    let key = |time: f32, translation: [f32; 3]| AnimKeyframe {
        time,
        translation: Some(translation),
        rotation: None,
        scale: None,
    };
    AnimChannel {
        joint_index,
        property: AnimProperty::Translation,
        keyframes: vec![key(0.0, from), key(1.0, to)],
    }
}

pub(super) fn assert_matrices_close(actual: &[Mat4], expected: &[Mat4]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (a, b)) in actual.iter().zip(expected.iter()).enumerate() {
        let (ac, bc) = (a.to_cols_array_2d(), b.to_cols_array_2d());
        for col in 0..4 {
            for row in 0..4 {
                assert!(
                    (ac[col][row] - bc[col][row]).abs() < 1e-5,
                    "joint {index} entry [{col}][{row}]: {} vs {}",
                    ac[col][row],
                    bc[col][row]
                );
            }
        }
    }
}

pub(super) fn assert_vec_close(actual: Vec3, expected: Vec3) {
    assert!(
        (actual - expected).length() < 1e-5,
        "{actual:?} vs {expected:?}"
    );
}

pub(super) fn test_binding(source_asset: Option<Arc<ModelAsset>>) -> ModelAnimationBinding {
    ModelAnimationBinding {
        asset_path: String::new(),
        part_gpu_indices: Vec::new(),
        part_tex_layers: Vec::new(),
        part_mr_tex_layers: Vec::new(),
        part_ao_tex_layers: Vec::new(),
        part_emissive_tex_layers: Vec::new(),
        part_normal_tex_layers: Vec::new(),
        tex_layer: u32::MAX,
        retarget_clips: source_asset
            .map(|asset| RetargetClipBinding {
                clip_id: "wave".to_string(),
                source_model_id: "test_source".to_string(),
                source_asset: Some(asset),
            })
            .into_iter()
            .collect(),
    }
}

pub(super) fn selected_test_rigs() -> (ModelAsset, ModelAsset) {
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    let source = test_asset(&source_names(), source_bind);

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
    target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.15, 0.0, 0.0),
    );
    let target = test_asset(&target_names(), target_bind);
    (source, target)
}

pub(super) fn selected_test_clip() -> AnimationClip {
    AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.2, 1.1, -0.4]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
        ],
    }
}

/// Rigs for the unmapped-root scenario: the source clip's only channel
/// sits on Chest (joint 2, optional bone) and the target rig resolves
/// every required bone but has no Chest, so the source root (Chest)
/// has no mapped counterpart. The target homonym instead animates
/// Hips (joint 0) 0 -> 4 on X. Source indices: 2 = Chest; target
/// indices (13 joints): 0 = Hips, 2 = Head (shifted up).
pub(super) fn unmapped_root_test_rigs() -> (ModelAsset, ModelAsset) {
    let (mut source, _unused) = selected_test_rigs();
    source.clips = vec![AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            2,
            [0.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        )],
    }];

    let target_names_no_chest: Vec<&str> = target_names()
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 2)
        .map(|(_, name)| *name)
        .collect();
    let mut target_bind = vec![Mat4::IDENTITY; target_names_no_chest.len()];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[2] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0)); // Head, shifted up
    let mut target = test_asset(&target_names_no_chest, target_bind);
    assert!(HumanoidMap::resolve_asset(&target).is_retargetable());
    target.clips = vec![AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            HIPS,
            [0.0, 0.5, 0.0],
            [4.0, 0.5, 0.0],
        )],
    }];
    (source, target)
}

/// all `None`, parents only exist as `gltf_scene_parents` chains through
/// non-joint nodes (an `Armature` root and an intermediate node between
/// Chest and UpperArmL), and bind locals are the joint nodes' locals.
pub(super) fn gltf_scene_rig(
    names: &[&str],
    bind_local: Vec<Mat4>,
    armature_bind: Mat4,
    between_bind: Mat4,
) -> ModelAsset {
    // Joint node ids 0..JOINTS; 100 = Armature root, 101 = intermediate
    // between Chest (2) and UpperArmL (4).
    let mut parents: HashMap<usize, usize> = HashMap::new();
    parents.insert(0, 100);
    parents.insert(1, 0);
    parents.insert(2, 1);
    parents.insert(3, 2);
    parents.insert(4, 101);
    parents.insert(101, 2);
    parents.insert(5, 2);
    parents.insert(6, 4);
    parents.insert(7, 5);
    parents.insert(8, 0);
    parents.insert(9, 0);
    parents.insert(10, 8);
    parents.insert(11, 9);
    parents.insert(12, 10);
    parents.insert(13, 11);
    let mut bind_node_local: HashMap<usize, Mat4> = HashMap::new();
    bind_node_local.insert(100, armature_bind);
    bind_node_local.insert(101, between_bind);
    for (ji, local) in bind_local.iter().enumerate() {
        bind_node_local.insert(ji, *local);
    }
    let mut asset = test_asset(names, bind_local);
    asset.joint_gltf_nodes = (0..JOINTS).collect();
    asset.gltf_scene_parents = parents;
    asset.gltf_bind_node_local = bind_node_local;
    asset
}

pub(super) fn mark_as_skin_bound(mut asset: ModelAsset, bind_world: &[Mat4]) -> ModelAsset {
    asset.inverse_bind = bind_world
        .iter()
        .map(|global| global.inverse().to_cols_array_2d())
        .collect();
    asset.parts = vec![crate::engine3d::config_3d::model_asset::SkinnedMeshPart {
        name: "bind_marker".to_string(),
        material_index: 0,
        mesh: crate::engine3d::config_3d::model_asset::SkinnedMeshData {
            vertices: Vec::new(),
            indices: Vec::new(),
            rgba: Vec::new(),
            width: 0,
            height: 0,
        },
        mesh_bind_world: Mat4::IDENTITY,
        inverse_bind: asset.inverse_bind.clone(),
        base_color_factor: [1.0; 4],
        emissive_factor: [0.0; 3],
        normal_scale: 1.0,
        alpha_mode: 0,
        alpha_cutoff: 0.5,
    }];
    asset
}

pub(super) fn simple_rig(names: &[&str], bind_local: Vec<Mat4>) -> ModelAsset {
    test_asset(names, bind_local)
}

pub(super) fn rig_bind_local() -> Vec<Mat4> {
    let mut bind = vec![Mat4::IDENTITY; JOINTS];
    bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    bind[LOWER_ARM_L] = Mat4::from_translation(Vec3::new(0.3, 0.0, 0.0));
    bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    bind
}

pub(super) fn source_map_has_no_toes(asset: &ModelAsset) -> bool {
    let map = HumanoidMap::resolve_asset(asset);
    map.get(HumanoidBone::ToesL).is_none() && map.get(HumanoidBone::ToesR).is_none()
}

pub(super) fn synthetic_rest_clip(asset: &ModelAsset) -> AnimationClip {
    let mut channels = Vec::new();
    for (ji, local) in asset
        .bind_local
        .iter()
        .take(asset.joint_parents.len().min(MAX_JOINTS))
        .enumerate()
    {
        let (_, r, t) = local.to_scale_rotation_translation();
        channels.push(AnimChannel {
            joint_index: ji,
            property: AnimProperty::Rotation,
            keyframes: vec![AnimKeyframe {
                time: 0.0,
                translation: None,
                rotation: Some([r.x, r.y, r.z, r.w]),
                scale: None,
            }],
        });
        channels.push(AnimChannel {
            joint_index: ji,
            property: AnimProperty::Translation,
            keyframes: vec![AnimKeyframe {
                time: 0.0,
                translation: Some([t.x, t.y, t.z]),
                rotation: None,
                scale: None,
            }],
        });
    }
    AnimationClip {
        id: "rest".to_string(),
        name: "rest".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels,
    }
}

pub(super) fn max_local_matrix_delta(a: &[Mat4], b: &[Mat4]) -> f32 {
    a.iter()
        .zip(b.iter())
        .flat_map(|(x, y)| {
            let xc = x.to_cols_array();
            let yc = y.to_cols_array();
            (0..16).map(move |i| (xc[i] - yc[i]).abs())
        })
        .fold(0.0f32, f32::max)
}

mod clip_and_cache;
mod core_retarget;
mod fidelity;
mod gltf_and_bind;
mod phase3b;
mod runtime_and_data;
