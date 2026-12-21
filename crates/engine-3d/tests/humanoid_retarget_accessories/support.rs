#[path = "../common/retarget_models.rs"]
mod retarget_models;
#[path = "../common/retarget_pose.rs"]
mod retarget_pose;

use std::sync::atomic::{AtomicU64, Ordering};

pub(super) use glam::{Mat4, Quat, Vec2, Vec3};
pub(super) use rai_engine_3d::engine3d::config_3d::model_animation::{
    apply_clip_to_locals_retargeted, asset_joint_globals_with_clip,
    asset_joint_globals_with_clip_retargeted,
};
pub(super) use rai_engine_3d::engine3d::config_3d::model_asset::{
    AnimChannel, AnimKeyframe, AnimProperty, AnimationClip, HumanoidBone, HumanoidMap, MAX_JOINTS,
    ModelAsset,
};

pub(super) use retarget_models::{PAIR_NAMES, models};
pub(super) use retarget_pose::{
    bind_globals, build_bind_clip, matrix_is_finite, rot_channel, translation_channel,
};

pub(super) fn target_height(asset: &ModelAsset) -> f32 {
    let map = HumanoidMap::resolve_asset(asset);
    let bind = bind_globals(asset);
    let head_j = map
        .get(HumanoidBone::Head)
        .expect("humanoid Head must resolve");
    let hips_j = map
        .get(HumanoidBone::Hips)
        .expect("humanoid Hips must resolve");
    let head = bind[head_j].to_scale_rotation_translation().2;
    let hips = bind[hips_j].to_scale_rotation_translation().2;
    let feet = [HumanoidBone::FootL, HumanoidBone::FootR]
        .into_iter()
        .filter_map(|b| map.get(b))
        .map(|j| bind[j].to_scale_rotation_translation().2.y)
        .fold(f32::INFINITY, f32::min);
    let height = if feet.is_finite() {
        (head.y - feet).abs()
    } else {
        (head.y - hips.y).abs()
    };
    if height.is_finite() && height > 1e-3 {
        height
    } else {
        1.0
    }
}

/// Nearest ancestor joint in the glTF scene chain (walks non-joint nodes).
fn joint_parent(asset: &ModelAsset, joint: usize) -> Option<usize> {
    let node = *asset.joint_gltf_nodes.get(joint)?;
    let node_to_joint: std::collections::HashMap<usize, usize> = asset
        .joint_gltf_nodes
        .iter()
        .enumerate()
        .map(|(ji, &n)| (n, ji))
        .collect();
    let mut cur = node;
    for _ in 0..512 {
        let parent = *asset.gltf_scene_parents.get(&cur)?;
        if let Some(&pj) = node_to_joint.get(&parent) {
            return Some(pj);
        }
        cur = parent;
    }
    None
}

#[derive(Default)]
pub(super) struct AccessoryLayout {
    pub(super) mapped: Vec<bool>,
    /// Standalone non-humanoid accessory roots (props under structural roots).
    pub(super) accessory_roots: Vec<usize>,
    /// Un-mapped markers that hang beneath a mapped humanoid joint: (joint, mapped parent).
    pub(super) markers: Vec<(usize, usize)>,
}

pub(super) fn classify_target_joints(asset: &ModelAsset) -> AccessoryLayout {
    let joint_count = asset.joint_parents.len().min(MAX_JOINTS);
    let map = HumanoidMap::resolve_asset(asset);
    let mapped: Vec<bool> = (0..joint_count)
        .map(|ji| map.joints.contains(&Some(ji)))
        .collect();
    let parents: Vec<Option<usize>> = (0..joint_count)
        .map(|ji| joint_parent(asset, ji).filter(|&p| p < joint_count && p != ji))
        .collect();

    let mut structural = vec![false; joint_count];
    for ji in 0..joint_count {
        if !mapped[ji] {
            continue;
        }
        let mut cur = ji;
        for _ in 0..=joint_count {
            let Some(parent) = parents[cur] else {
                break;
            };
            if mapped[parent] {
                cur = parent;
                continue;
            }
            if structural[parent] {
                break;
            }
            structural[parent] = true;
            cur = parent;
        }
    }

    let mut descendant_of_mapped = vec![false; joint_count];
    let mut markers = Vec::new();
    for ji in 0..joint_count {
        if mapped[ji] {
            continue;
        }
        let mut cur = ji;
        for _ in 0..=joint_count {
            let Some(parent) = parents[cur] else {
                break;
            };
            if mapped[parent] {
                descendant_of_mapped[ji] = true;
                markers.push((ji, parent));
                break;
            }
            cur = parent;
        }
    }

    let mut accessory_roots = Vec::new();
    for ji in 0..joint_count {
        if mapped[ji] || structural[ji] || descendant_of_mapped[ji] {
            continue;
        }
        let parent_is_structural = match parents[ji] {
            Some(parent) => structural[parent],
            None => true,
        };
        if parent_is_structural {
            accessory_roots.push(ji);
        }
    }

    AccessoryLayout {
        mapped,
        accessory_roots,
        markers,
    }
}

pub(super) fn sampled_rot_channel(joint: usize, duration: f32, rotations: &[Quat]) -> AnimChannel {
    let n = rotations.len();
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Rotation,
        keyframes: rotations
            .iter()
            .enumerate()
            .map(|(i, q)| AnimKeyframe {
                time: if n > 1 {
                    duration * i as f32 / (n - 1) as f32
                } else {
                    0.0
                },
                translation: None,
                rotation: Some([q.x, q.y, q.z, q.w]),
                scale: None,
            })
            .collect(),
    }
}

pub(super) fn sampled_translation_channel(
    joint: usize,
    duration: f32,
    positions: &[Vec3],
) -> AnimChannel {
    let n = positions.len();
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Translation,
        keyframes: positions
            .iter()
            .enumerate()
            .map(|(i, t)| AnimKeyframe {
                time: if n > 1 {
                    duration * i as f32 / (n - 1) as f32
                } else {
                    0.0
                },
                translation: Some([t.x, t.y, t.z]),
                rotation: None,
                scale: None,
            })
            .collect(),
    }
}

pub(super) fn sample_frames(clip: &AnimationClip) -> [f32; 5] {
    let d = clip.duration_s.max(1.0 / 30.0);
    [0.0, 0.2 * d, 0.4 * d, 0.6 * d, 0.85 * d]
}

pub(super) fn relative_transform(parent_global: Mat4, child_global: Mat4) -> Mat4 {
    parent_global.inverse() * child_global
}

pub(super) fn max_pos_diff(a: &[Mat4], b: &[Mat4], indices: impl Iterator<Item = usize>) -> f32 {
    indices
        .filter_map(|ji| {
            if ji >= a.len() || ji >= b.len() {
                return None;
            }
            let pa = a[ji].to_scale_rotation_translation().2;
            let pb = b[ji].to_scale_rotation_translation().2;
            Some((pa - pb).length())
        })
        .fold(0.0, f32::max)
}

pub(super) fn rot_deg(a: Quat, b: Quat) -> f32 {
    if a.length_squared() < 1e-8 || b.length_squared() < 1e-8 {
        return f32::INFINITY;
    }
    a.normalize().angle_between(b.normalize()).to_degrees()
}

static SYNTHETIC_ID: AtomicU64 = AtomicU64::new(900_000);

fn next_synthetic_id() -> u64 {
    SYNTHETIC_ID.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn synthetic_skin_asset(
    names: Vec<String>,
    parents: Vec<Option<usize>>,
    bind_local: Vec<Mat4>,
    ibm_bind: bool,
) -> ModelAsset {
    let joint_count = names.len();
    let joint_gltf_nodes: Vec<usize> = if ibm_bind {
        (0..joint_count).collect()
    } else {
        Vec::new()
    };
    let mut gltf_scene_parents = std::collections::HashMap::new();
    let mut gltf_bind_node_local = std::collections::HashMap::new();
    if ibm_bind {
        for ji in 0..joint_count {
            if let Some(parent) = parents[ji] {
                gltf_scene_parents.insert(ji, parent);
            }
            gltf_bind_node_local.insert(ji, bind_local[ji]);
        }
    }
    // Bind globals from the hierarchy, used for inverse bind matrices.
    let mut globals = vec![Mat4::IDENTITY; joint_count];
    for ji in 0..joint_count {
        let local = bind_local[ji];
        globals[ji] = match parents[ji] {
            Some(parent) => globals[parent] * local,
            None => local,
        };
    }
    let inverse_bind = globals
        .iter()
        .map(|g| g.inverse().to_cols_array_2d())
        .collect();
    ModelAsset {
        instance_id: next_synthetic_id(),
        path: format!("synthetic_{}", if ibm_bind { "ibm" } else { "hier" }),
        joint_parents: parents,
        inverse_bind,
        bind_local,
        joint_prefix_world: vec![Mat4::IDENTITY; joint_count],
        joint_names: names,
        parts: Vec::new(),
        clips: Vec::new(),
        mesh_normalize: Mat4::IDENTITY,
        facing_forward_xz: Vec2::new(0.0, 1.0),
        joint_gltf_nodes,
        gltf_scene_parents,
        gltf_bind_node_local,
        bind_pose_from_ibm: ibm_bind,
    }
}

pub(super) fn required_skeleton_parts() -> (Vec<String>, Vec<Option<usize>>, Vec<Mat4>) {
    // 0 Armature (structural root, un-mapped)
    // 1 Hips
    // 2 Head
    // 3 LeftUpperArm
    // 4 RightUpperArm
    // 5 LeftLowerArm
    // 6 RightLowerArm
    // 7 LeftUpperLeg
    // 8 RightUpperLeg
    // 9 LeftLowerLeg
    // 10 RightLowerLeg
    let names = vec![
        "Armature",
        "mixamorig:Hips",
        "mixamorig:Head",
        "mixamorig:LeftArm",
        "mixamorig:RightArm",
        "mixamorig:LeftForeArm",
        "mixamorig:RightForeArm",
        "mixamorig:LeftUpLeg",
        "mixamorig:RightUpLeg",
        "mixamorig:LeftLeg",
        "mixamorig:RightLeg",
    ];
    let parents = vec![
        None,
        Some(0),
        Some(1),
        Some(1),
        Some(1),
        Some(3),
        Some(4),
        Some(1),
        Some(1),
        Some(7),
        Some(8),
    ];
    let mut bind = vec![Mat4::IDENTITY; 11];
    bind[1] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    bind[2] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
    bind[3] = Mat4::from_translation(Vec3::new(0.2, 0.1, 0.0));
    bind[4] = Mat4::from_translation(Vec3::new(-0.2, 0.1, 0.0));
    bind[5] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    bind[6] = Mat4::from_translation(Vec3::new(-0.25, 0.0, 0.0));
    bind[7] = Mat4::from_translation(Vec3::new(0.1, -0.1, 0.0));
    bind[8] = Mat4::from_translation(Vec3::new(-0.1, -0.1, 0.0));
    bind[9] = Mat4::from_translation(Vec3::new(0.0, -0.45, 0.0));
    bind[10] = Mat4::from_translation(Vec3::new(0.0, -0.45, 0.0));
    (
        names.into_iter().map(str::to_string).collect(),
        parents,
        bind,
    )
}
