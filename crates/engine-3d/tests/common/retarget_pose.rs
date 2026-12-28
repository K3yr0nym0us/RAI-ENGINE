use std::collections::HashSet;

use glam::Mat4;
use rai_engine_3d::engine3d::config_3d::model_animation::asset_joint_globals_with_clip;
use rai_engine_3d::engine3d::config_3d::model_asset::{
    AnimationClip, HumanoidBone, HumanoidMap, ModelAsset,
};

#[path = "retarget_channels.rs"]
mod retarget_channels;

pub use retarget_channels::{rot_channel, scale_channel, translation_channel};

pub fn matrix_is_finite(m: Mat4) -> bool {
    m.to_cols_array().iter().all(|v| v.is_finite())
}

pub fn bind_globals(asset: &ModelAsset) -> Vec<Mat4> {
    asset_joint_globals_with_clip(asset, None, 0.0)
}

/// Clip authored from the source rig's own bind locals: playing it reproduces
/// the source bind pose; a correct retarget leaves every target joint in bind.
pub fn build_bind_clip(source: &ModelAsset, source_map: &HumanoidMap) -> AnimationClip {
    let mut channels = Vec::new();
    let mut seen = HashSet::new();
    for bone in HumanoidBone::ALL {
        let Some(joint) = source_map.get(bone) else {
            continue;
        };
        if !seen.insert(joint) {
            continue;
        }
        let (scale, rot, trans) = source.bind_local[joint].to_scale_rotation_translation();
        channels.push(rot_channel(joint, [(0.0, rot), (1.0, rot)]));
        channels.push(translation_channel(joint, [(0.0, trans), (1.0, trans)]));
        channels.push(scale_channel(joint, [(0.0, scale), (1.0, scale)]));
    }
    AnimationClip {
        id: "__bind_pose".to_string(),
        name: "__bind_pose".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels,
    }
}
