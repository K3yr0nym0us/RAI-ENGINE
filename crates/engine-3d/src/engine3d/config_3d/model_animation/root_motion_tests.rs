use super::*;
use crate::engine3d::config_3d::model_asset::AnimChannel;
use std::collections::HashMap;

pub(super) fn test_asset() -> ModelAsset {
    ModelAsset {
        instance_id: model_asset::next_model_asset_id(),
        path: String::new(),
        joint_parents: vec![None],
        inverse_bind: vec![Mat4::IDENTITY.to_cols_array_2d()],
        bind_local: vec![Mat4::IDENTITY],
        joint_prefix_world: vec![Mat4::IDENTITY],
        joint_names: vec!["root".to_string()],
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

pub(super) fn translation_clip() -> AnimationClip {
    AnimationClip {
        id: "walk".to_string(),
        name: "walk".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![AnimChannel {
            joint_index: 0,
            property: AnimProperty::Translation,
            keyframes: vec![
                AnimKeyframe {
                    time: 0.0,
                    translation: Some([0.0, 0.0, 0.0]),
                    rotation: None,
                    scale: None,
                },
                AnimKeyframe {
                    time: 1.0,
                    translation: Some([2.0, 0.0, 0.0]),
                    rotation: None,
                    scale: None,
                },
            ],
        }],
    }
}

#[test]
fn root_motion_devuelve_desplazamiento_interpolado() {
    let asset = test_asset();
    let clip = translation_clip();
    let (delta, rotation) = root_motion_delta(&asset, &clip, 0.0, 0.5).unwrap();
    assert!((delta.x - 1.0).abs() < 1e-5, "delta = {delta:?}");
    assert!(delta.y.abs() < 1e-5 && delta.z.abs() < 1e-5);
    assert!((rotation.w - 1.0).abs() < 1e-5);
}

#[test]
fn root_motion_sin_canal_de_traslacion_es_neutro() {
    let asset = test_asset();
    let clip = AnimationClip {
        channels: Vec::new(),
        ..translation_clip()
    };
    assert!(root_motion_delta(&asset, &clip, 0.0, 0.5).is_none());
}

#[test]
fn root_joint_ignora_joints_sin_canales_y_prefiere_root_en_empate() {
    let mut asset = test_asset();
    asset.joint_parents = vec![None, None, None];
    asset.inverse_bind = vec![Mat4::IDENTITY.to_cols_array_2d(); 3];
    asset.bind_local = vec![Mat4::IDENTITY; 3];
    asset.joint_prefix_world = vec![Mat4::IDENTITY; 3];
    asset.joint_names = vec!["Hips".into(), "root".into(), "otro".into()];
    let mut clip = translation_clip();
    clip.channels[0].joint_index = 1;
    assert_eq!(root_joint_index(&asset, &clip), Some(1));

    clip.channels.push(AnimChannel {
        joint_index: 0,
        property: AnimProperty::Rotation,
        keyframes: vec![AnimKeyframe {
            time: 0.0,
            translation: None,
            rotation: Some([0.0, 0.0, 0.0, 1.0]),
            scale: None,
        }],
    });
    assert_eq!(root_joint_index(&asset, &clip), Some(1));
}

#[test]
fn root_joint_prefiere_hips_aunque_armature_sea_mas_alto() {
    let mut asset = test_asset();
    asset.joint_parents = vec![None, Some(0)];
    asset.inverse_bind = vec![Mat4::IDENTITY.to_cols_array_2d(); 2];
    asset.bind_local = vec![Mat4::IDENTITY; 2];
    asset.joint_prefix_world = vec![Mat4::IDENTITY; 2];
    asset.joint_names = vec!["RaptorArmature".into(), "Hips".into()];
    let mut clip = translation_clip();
    clip.channels[0].joint_index = 1;
    clip.channels.push(AnimChannel {
        joint_index: 0,
        property: AnimProperty::Translation,
        keyframes: clip.channels[0].keyframes.clone(),
    });
    assert_eq!(root_joint_index(&asset, &clip), Some(1));
}
