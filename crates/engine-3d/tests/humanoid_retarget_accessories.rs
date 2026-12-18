//! Regression tests for humanoid retargeting of non-humanoid accessory bones
//! (props, markers, un-mapped target joints) on real GLB character assets plus
//! a synthetic IBM-bind rig.
//!
//! `fsb_operator.glb` hangs its weapon/pouches/magazines (`Gun_99`,
//! `pouch_*`, `Magazine.*`, `Plane_*`) off the scene root as standalone
//! accessory joints driven by TRS channels in its own clip. Retargeting only
//! maps HumanoidBone joints, so those accessories must stay attached through
//! either source-channel transfer (same-named joints) or a target-humanoid
//! anchor instead of freezing at their bind world position.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use glam::{Mat4, Quat, Vec2, Vec3};
use rai_engine_3d::engine3d::config_3d::model_animation::{
    apply_clip_to_locals_retargeted, asset_joint_globals_with_clip,
    asset_joint_globals_with_clip_retargeted,
};
use rai_engine_3d::engine3d::config_3d::model_asset::{
    AnimChannel, AnimKeyframe, AnimProperty, AnimationClip, HumanoidBone, HumanoidMap, MAX_JOINTS,
    ModelAsset, load_model_asset,
};

const PLAYER_GLB: &str = "assets/Models/player_demo_model.glb";
const SU_GLB: &str = "dev/3D Models/GLB/Characters/su_vgdc.glb";
const FSB_GLB: &str = "dev/3D Models/GLB/Characters/fsb_operator.glb";

const PAIR_NAMES: [(&str, &str); 6] = [
    ("su_vgdc", "player_demo"),
    ("fsb_operator", "player_demo"),
    ("su_vgdc", "fsb_operator"),
    ("fsb_operator", "su_vgdc"),
    ("player_demo", "su_vgdc"),
    ("player_demo", "fsb_operator"),
];

struct Models {
    player: Arc<ModelAsset>,
    su: Option<Arc<ModelAsset>>,
    fsb: Option<Arc<ModelAsset>>,
}

impl Models {
    fn get(&self, name: &str) -> Option<&Arc<ModelAsset>> {
        match name {
            "player_demo" => Some(&self.player),
            "su_vgdc" => self.su.as_ref(),
            "fsb_operator" => self.fsb.as_ref(),
            other => panic!("unknown test model {other}"),
        }
    }

    fn available_pair_count(&self) -> usize {
        PAIR_NAMES
            .iter()
            .filter(|&&(s, t)| self.get(s).is_some() && self.get(t).is_some())
            .count()
    }
}

fn models() -> &'static Models {
    static MODELS: OnceLock<Models> = OnceLock::new();
    MODELS.get_or_init(|| Models {
        player: load_required(PLAYER_GLB),
        su: load_optional(SU_GLB),
        fsb: load_optional(FSB_GLB),
    })
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_required(rel: &str) -> Arc<ModelAsset> {
    let path = repo_root().join(rel);
    load_model_asset(&path, None)
        .unwrap_or_else(|| panic!("model failed to load: {}", path.display()))
}

fn load_optional(rel: &str) -> Option<Arc<ModelAsset>> {
    let path = repo_root().join(rel);
    if !path.exists() {
        eprintln!("[skip] GLB not present: {}", path.display());
        return None;
    }
    Some(
        load_model_asset(&path, None)
            .unwrap_or_else(|| panic!("model failed to load: {}", path.display())),
    )
}

fn matrix_is_finite(m: Mat4) -> bool {
    m.to_cols_array().iter().all(|v| v.is_finite())
}

fn bind_globals(asset: &ModelAsset) -> Vec<Mat4> {
    asset_joint_globals_with_clip(asset, None, 0.0)
}

fn target_height(asset: &ModelAsset) -> f32 {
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
struct AccessoryLayout {
    mapped: Vec<bool>,
    /// Standalone non-humanoid accessory roots (props under structural roots).
    accessory_roots: Vec<usize>,
    /// Un-mapped markers that hang beneath a mapped humanoid joint: (joint, mapped parent).
    markers: Vec<(usize, usize)>,
}

fn classify_target_joints(asset: &ModelAsset) -> AccessoryLayout {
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

fn rot_channel(joint: usize, keys: [(f32, Quat); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Rotation,
        keyframes: keys
            .into_iter()
            .map(|(time, q)| AnimKeyframe {
                time,
                translation: None,
                rotation: Some([q.x, q.y, q.z, q.w]),
                scale: None,
            })
            .collect(),
    }
}

fn translation_channel(joint: usize, keys: [(f32, Vec3); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Translation,
        keyframes: keys
            .into_iter()
            .map(|(time, t)| AnimKeyframe {
                time,
                translation: Some([t.x, t.y, t.z]),
                rotation: None,
                scale: None,
            })
            .collect(),
    }
}

fn scale_channel(joint: usize, keys: [(f32, Vec3); 2]) -> AnimChannel {
    AnimChannel {
        joint_index: joint,
        property: AnimProperty::Scale,
        keyframes: keys
            .into_iter()
            .map(|(time, s)| AnimKeyframe {
                time,
                translation: None,
                rotation: None,
                scale: Some([s.x, s.y, s.z]),
            })
            .collect(),
    }
}

fn sampled_rot_channel(joint: usize, duration: f32, rotations: &[Quat]) -> AnimChannel {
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

fn sampled_translation_channel(joint: usize, duration: f32, positions: &[Vec3]) -> AnimChannel {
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

/// Clip authored from the source rig's own bind locals: playing it reproduces
/// the source bind pose; a correct retarget leaves every target joint in bind.
fn build_bind_clip(source: &ModelAsset, source_map: &HumanoidMap) -> AnimationClip {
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
        name: "__bind_pose".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels,
    }
}

/// Modest authored motion on the source rig so sources without clips (player)
/// still exercise the retarget path.
fn build_motion_clip(source: &ModelAsset, source_map: &HumanoidMap) -> AnimationClip {
    let mut channels = Vec::new();
    if let Some(hips_joint) = source_map.get(HumanoidBone::Hips) {
        let (_, hips_rot, hips_trans) =
            source.bind_local[hips_joint].to_scale_rotation_translation();
        channels.push(rot_channel(
            hips_joint,
            [
                (0.0, hips_rot),
                (
                    1.0,
                    (hips_rot * Quat::from_axis_angle(Vec3::Y, 12.0_f32.to_radians())).normalize(),
                ),
            ],
        ));
        channels.push(translation_channel(
            hips_joint,
            [
                (0.0, hips_trans),
                (1.0, hips_trans + Vec3::new(0.05, -0.02, 0.08)),
            ],
        ));
    }
    let modest = [
        (HumanoidBone::Spine, Vec3::X, 12.0_f32),
        (HumanoidBone::Neck, Vec3::Z, 10.0),
        (HumanoidBone::UpperArmL, Vec3::X, 25.0),
        (HumanoidBone::UpperArmR, Vec3::X, -25.0),
        (HumanoidBone::LowerArmL, Vec3::X, 25.0),
        (HumanoidBone::UpperLegR, Vec3::X, 15.0),
    ];
    for (bone, axis, deg) in modest {
        let Some(joint) = source_map.get(bone) else {
            continue;
        };
        let (_, base_rot, _) = source.bind_local[joint].to_scale_rotation_translation();
        let moved = (base_rot * Quat::from_axis_angle(axis, deg.to_radians())).normalize();
        channels.push(rot_channel(joint, [(0.0, base_rot), (1.0, moved)]));
    }
    AnimationClip {
        name: "__synthetic_motion".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels,
    }
}

fn sample_frames(clip: &AnimationClip) -> [f32; 5] {
    let d = clip.duration_s.max(1.0 / 30.0);
    [0.0, 0.2 * d, 0.4 * d, 0.6 * d, 0.85 * d]
}

fn relative_transform(parent_global: Mat4, child_global: Mat4) -> Mat4 {
    parent_global.inverse() * child_global
}

fn max_pos_diff(a: &[Mat4], b: &[Mat4], indices: impl Iterator<Item = usize>) -> f32 {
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

fn rot_deg(a: Quat, b: Quat) -> f32 {
    if a.length_squared() < 1e-8 || b.length_squared() < 1e-8 {
        return f32::INFINITY;
    }
    a.normalize().angle_between(b.normalize()).to_degrees()
}

#[test]
fn fsb_accessories_are_standalone_and_markers_are_known() {
    // Guards the empirical premise of the regression tests: fsb really has
    // its weapon/pouches/magazines as standalone accessory roots, and the
    // other models expose un-mapped markers beneath mapped humanoid bones.
    let models = models();
    let Some(fsb) = models.get("fsb_operator") else {
        eprintln!("[skip] fsb_operator.glb not present");
        return;
    };
    let layout = classify_target_joints(fsb);
    let names: Vec<String> = layout
        .accessory_roots
        .iter()
        .filter_map(|&ji| fsb.joint_names.get(ji).cloned())
        .collect();
    eprintln!(
        "[accessories] fsb_operator: {} accessory roots, {} markers: {:?}",
        layout.accessory_roots.len(),
        layout.markers.len(),
        names
    );
    let has = |needle: &str| {
        names
            .iter()
            .any(|n| n.to_ascii_lowercase().contains(needle))
    };
    assert!(has("gun"), "fsb Gun_* prop must be a standalone accessory");
    assert!(has("pouch"), "fsb pouch_* props must be standalone");
    assert!(has("magazine"), "fsb Magazine_* props must be standalone");
    assert!(has("plane"), "fsb Plane_* props must be standalone");
    assert_eq!(layout.accessory_roots.len(), 11);
    assert_eq!(layout.markers.len(), 13);

    for name in ["player_demo", "su_vgdc"] {
        if let Some(asset) = models.get(name) {
            let layout = classify_target_joints(asset);
            assert!(
                layout.accessory_roots.is_empty(),
                "{name}: expected no standalone accessories"
            );
            if name == "player_demo" {
                assert_eq!(layout.markers.len(), 13, "player finger/toe/head markers");
            }
        }
    }
}

#[test]
fn retargeted_accessories_follow_animated_humanoid_bones() {
    let registry = models();
    let mut tested_pairs = 0usize;
    let mut tested_accessory_clips = 0usize;
    let mut tested_marker_clips = 0usize;

    for &(source_name, target_name) in &PAIR_NAMES {
        let (Some(source), Some(target)) = (registry.get(source_name), registry.get(target_name))
        else {
            continue;
        };
        tested_pairs += 1;
        let pair = format!("{source_name}->{target_name}");
        let source_map = HumanoidMap::resolve_asset(source);
        let target_bind = bind_globals(target);
        let target_h = target_height(target);
        let layout = classify_target_joints(target);
        let mapped_target_joints: Vec<usize> = (0..target.joint_parents.len().min(MAX_JOINTS))
            .filter(|&ji| layout.mapped[ji])
            .collect();
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);

        let mut clips: Vec<AnimationClip> = source.clips.clone();
        clips.push(build_bind_clip(source, &source_map));
        clips.push(build_motion_clip(source, &source_map));

        for clip in &clips {
            let frames = sample_frames(clip);
            let mut all_globals = Vec::with_capacity(frames.len());
            for &t in &frames {
                let globals =
                    asset_joint_globals_with_clip_retargeted(source, Some(clip), t, target);
                assert_eq!(
                    globals.len(),
                    joint_count,
                    "{pair} [{}] globals len",
                    clip.name
                );
                assert!(
                    globals.iter().all(|m| matrix_is_finite(*m)),
                    "{pair} [{}] t={t}: non-finite retargeted global",
                    clip.name
                );
                all_globals.push(globals);
            }

            // Re-apply through the locals path used by live playback and check
            // finiteness/idempotence with the globals path.
            let mut locals = target.bind_local[..joint_count].to_vec();
            assert!(apply_clip_to_locals_retargeted(
                source,
                clip,
                target,
                0.5 * clip.duration_s.max(1.0 / 30.0),
                &mut locals,
            ));
            assert!(
                locals.iter().all(|m| matrix_is_finite(*m)),
                "{pair} [{}]: non-finite retargeted locals",
                clip.name
            );

            // Un-mapped markers under a mapped humanoid joint keep their bind
            // local and follow the animated parent rigidly.
            if !layout.markers.is_empty() {
                tested_marker_clips += 1;
                for &(marker, parent) in &layout.markers {
                    let rel_bind = relative_transform(target_bind[parent], target_bind[marker]);
                    let (_, rot_bind, pos_bind) = rel_bind.to_scale_rotation_translation();
                    for (frame_i, globals) in all_globals.iter().enumerate() {
                        let rel = relative_transform(globals[parent], globals[marker]);
                        let (_, rot, pos) = rel.to_scale_rotation_translation();
                        let pos_err = (pos - pos_bind).length();
                        let rot_err = rot_deg(rot, rot_bind);
                        assert!(
                            pos_err <= 1e-3 * target_h && rot_err <= 0.5,
                            "{pair} [{}] frame {frame_i}: marker {} detached from parent {} (pos_err={pos_err:.5}, rot_err={rot_err:.2}°)",
                            clip.name,
                            target.joint_names[marker],
                            target.joint_names[parent],
                        );
                    }
                }
            }

            // Standalone accessories (props) must stay attached to some mapped
            // humanoid bone within the tolerance of a rigid attachment, and at
            // bind they must reproduce the target bind pose.
            if !layout.accessory_roots.is_empty() {
                tested_accessory_clips += 1;
                for &prop in &layout.accessory_roots {
                    if clip.name == "__bind_pose" {
                        let bind_pos = target_bind[prop].to_scale_rotation_translation().2;
                        let bind_rot = target_bind[prop].to_scale_rotation_translation().1;
                        for (frame_i, globals) in all_globals.iter().enumerate() {
                            let (scale, rot, pos) = globals[prop].to_scale_rotation_translation();
                            assert!(
                                scale.is_finite() && rot.is_finite() && pos.is_finite(),
                                "{pair} [{}]: non-finite accessory {}",
                                clip.name,
                                target.joint_names[prop]
                            );
                            assert!(
                                (pos - bind_pos).length() <= 1e-3 * target_h
                                    && rot_deg(rot, bind_rot) <= 0.5,
                                "{pair} [{}] frame {frame_i}: accessory {} moved off bind (pos_err={:.5}, rot_err={:.2}°)",
                                clip.name,
                                (pos - bind_pos).length(),
                                rot_deg(rot, bind_rot),
                                target.joint_names[prop],
                            );
                        }
                    }

                    let mut best: Option<(f32, f32, f32, usize)> = None;
                    for &bone in &mapped_target_joints {
                        let bind_dist = (target_bind[prop].to_scale_rotation_translation().2
                            - target_bind[bone].to_scale_rotation_translation().2)
                            .length();
                        let rel_bind = relative_transform(target_bind[bone], target_bind[prop]);
                        let (_, rel_bind_rot, _) = rel_bind.to_scale_rotation_translation();
                        let mut max_dist_drift = 0.0f32;
                        let mut max_rot_drift = 0.0f32;
                        for globals in &all_globals {
                            let prop_pos = globals[prop].to_scale_rotation_translation().2;
                            let bone_pos = globals[bone].to_scale_rotation_translation().2;
                            let dist_drift = ((prop_pos - bone_pos).length() - bind_dist).abs();
                            max_dist_drift = max_dist_drift.max(dist_drift);
                            let rel = relative_transform(globals[bone], globals[prop]);
                            let (_, rel_rot, _) = rel.to_scale_rotation_translation();
                            max_rot_drift = max_rot_drift.max(rot_deg(rel_rot, rel_bind_rot));
                        }
                        let score = max_dist_drift / target_h + max_rot_drift * 1e-3;
                        if best.is_none_or(|(b_score, _, _, _)| score < b_score) {
                            best = Some((score, max_dist_drift, max_rot_drift, bone));
                        }
                    }
                    let Some((_, dist_drift, rot_drift, bone)) = best else {
                        panic!("{pair}: no mapped humanoid bone available for anchor check");
                    };
                    assert!(
                        dist_drift <= 2e-3 * target_h,
                        "{pair} [{}]: accessory {} detached from humanoid bone {} (max distance drift {:.4}, target height {:.3})",
                        clip.name,
                        target.joint_names[prop],
                        target.joint_names[bone],
                        dist_drift,
                        target_h,
                    );
                    assert!(
                        rot_drift <= 4.0,
                        "{pair} [{}]: accessory {} rotated {rot_drift:.2}° relative to humanoid bone {}",
                        clip.name,
                        target.joint_names[prop],
                        target.joint_names[bone],
                    );
                }
            }
        }
    }
    assert_eq!(tested_pairs, models().available_pair_count());
    assert!(
        tested_accessory_clips > 0,
        "fsb_operator target must be exercised"
    );
    assert!(
        tested_marker_clips > 0,
        "un-mapped markers must be exercised"
    );
}

/// A source prop channel that drops the weapon far away from the hand must not
/// disconnect an accessory whose effective target socket is that hand/bone.
#[test]
fn source_detached_prop_channel_does_not_disconnect_target_accessory() {
    let models = models();
    let Some(fsb) = models.get("fsb_operator") else {
        eprintln!("[skip] fsb_operator.glb not present");
        return;
    };
    let Some(clip) = fsb.clips.first() else {
        panic!("fsb_operator must keep its baked Animation clip");
    };
    let map = HumanoidMap::resolve_asset(fsb);
    let hand_r = map
        .get(HumanoidBone::HandR)
        .expect("fsb RightHand must resolve");
    let gun = fsb
        .joint_names
        .iter()
        .position(|n| n == "Gun_99")
        .expect("fsb Gun_99 joint");

    let mut detached = clip.clone();
    detached.name = "__detached_source_prop".to_string();
    detached.channels.retain(|ch| ch.joint_index != gun);
    let (_, gun_bind_rot, gun_bind_pos) = fsb.bind_local[gun].to_scale_rotation_translation();
    let far_pos = gun_bind_pos + Vec3::new(2.0, 0.5, -0.5);
    let far_rot =
        (gun_bind_rot * Quat::from_axis_angle(Vec3::Y, 120.0_f32.to_radians())).normalize();
    detached
        .channels
        .push(rot_channel(gun, [(0.0, gun_bind_rot), (1.0, far_rot)]));
    detached.channels.push(translation_channel(
        gun,
        [(0.0, gun_bind_pos), (1.0, far_pos)],
    ));

    let target_bind = bind_globals(fsb);
    let target_h = target_height(fsb);
    let rel_bind = relative_transform(target_bind[hand_r], target_bind[gun]);
    let (_, rel_bind_rot, rel_bind_pos) = rel_bind.to_scale_rotation_translation();
    let mut source_detached = 0.0f32;
    let mut checked = 0usize;
    for &t in &sample_frames(&detached) {
        let source_globals = asset_joint_globals_with_clip(fsb, Some(&detached), t);
        let src_pos = source_globals[gun].to_scale_rotation_translation().2;
        source_detached = source_detached
            .max((src_pos - target_bind[gun].to_scale_rotation_translation().2).length());
        let retargeted = asset_joint_globals_with_clip_retargeted(fsb, Some(&detached), t, fsb);
        assert!(
            retargeted.iter().all(|m| matrix_is_finite(*m)),
            "fsb detached-prop retarget t={t}: non-finite globals"
        );
        let rel = relative_transform(retargeted[hand_r], retargeted[gun]);
        let (_, rel_rot, rel_pos) = rel.to_scale_rotation_translation();
        let pos_err = (rel_pos - rel_bind_pos).length();
        let rot_err = rot_deg(rel_rot, rel_bind_rot);
        assert!(
            pos_err <= 2e-3 * target_h && rot_err <= 3.0,
            "source detached prop dragged target Gun_99 off HandR at t={t} (pos_err={pos_err:.5}, rot_err={rot_err:.2}°)"
        );
        checked += 1;
    }
    assert!(
        source_detached > 0.5,
        "test clip must detach source Gun_99 (moved {source_detached:.3})"
    );
    assert!(checked >= 5);
}

static SYNTHETIC_ID: AtomicU64 = AtomicU64::new(900_000);

fn next_synthetic_id() -> u64 {
    SYNTHETIC_ID.fetch_add(1, Ordering::Relaxed)
}

fn synthetic_skin_asset(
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

fn required_skeleton_parts() -> (Vec<String>, Vec<Option<usize>>, Vec<Mat4>) {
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

/// IBM-bind rigs compute joint globals with the per-joint IBM formula, so
/// un-mapped descendants must inherit the parent's full motion (rotation +
/// translation) explicitly, and standalone accessories must stay anchored.
#[test]
fn ibm_bind_target_propagates_unmapped_markers_and_accessories() {
    let (mut target_names, mut target_parents, mut target_bind) = required_skeleton_parts();
    // 11 Marker: child of LeftUpperArm (mapped) — un-mapped descendant.
    // 12 Prop: standalone accessory hanging off the structural Armature root.
    target_names.push("Marker".to_string());
    target_names.push("Prop".to_string());
    target_parents.push(Some(3));
    target_parents.push(Some(0));
    target_bind.push(Mat4::from_translation(Vec3::new(0.1, 0.0, 0.0)));
    target_bind.push(Mat4::from_translation(Vec3::new(0.0, 1.05, 0.05)));
    let target = synthetic_skin_asset(target_names, target_parents, target_bind, true);

    let (source_names, source_parents, source_bind) = required_skeleton_parts();
    let hips_bind_pos = source_bind[1].to_scale_rotation_translation().2;
    let source = synthetic_skin_asset(source_names, source_parents, source_bind, false);

    let upper_arm = source
        .joint_names
        .iter()
        .position(|n| n == "mixamorig:LeftArm")
        .expect("source LeftArm");
    let hips = source
        .joint_names
        .iter()
        .position(|n| n == "mixamorig:Hips")
        .expect("source Hips");
    let clip = AnimationClip {
        name: "__ibm_motion".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            rot_channel(
                upper_arm,
                [
                    (0.0, Quat::IDENTITY),
                    (1.0, Quat::from_axis_angle(Vec3::Z, 90.0_f32.to_radians())),
                ],
            ),
            rot_channel(
                hips,
                [
                    (0.0, Quat::IDENTITY),
                    (1.0, Quat::from_axis_angle(Vec3::Y, 35.0_f32.to_radians())),
                ],
            ),
            translation_channel(
                hips,
                [
                    (0.0, hips_bind_pos),
                    (1.0, hips_bind_pos + Vec3::new(0.1, 0.0, 0.2)),
                ],
            ),
        ],
    };

    let bind = bind_globals(&target);
    let globals = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 1.0, &target);
    assert!(globals.iter().all(|m| matrix_is_finite(*m)));
    let marker = 11usize;
    let prop = 12usize;
    let arm = 3usize;
    let hips_target = 1usize;

    // Marker follows its animated parent rigidly (old IBM path froze its
    // world rotation at bind while only translating its position).
    let rel_bind = relative_transform(bind[arm], bind[marker]);
    let rel_anim = relative_transform(globals[arm], globals[marker]);
    let (_, bind_rot, bind_pos) = rel_bind.to_scale_rotation_translation();
    let (_, anim_rot, anim_pos) = rel_anim.to_scale_rotation_translation();
    assert!(
        rot_deg(anim_rot, bind_rot) <= 0.5,
        "IBM marker rotation detached from parent: {:.2}°",
        rot_deg(anim_rot, bind_rot)
    );
    assert!(
        (anim_pos - bind_pos).length() <= 1e-3,
        "IBM marker position detached from parent: {:.5}",
        (anim_pos - bind_pos).length()
    );

    // Standalone accessory stays anchored (nearest bind bone is Hips) and
    // follows Hips' retargeted rotation + translation.
    let prop_rel_bind = relative_transform(bind[hips_target], bind[prop]);
    let prop_rel_anim = relative_transform(globals[hips_target], globals[prop]);
    let (_, prop_bind_rot, prop_bind_pos) = prop_rel_bind.to_scale_rotation_translation();
    let (_, prop_anim_rot, prop_anim_pos) = prop_rel_anim.to_scale_rotation_translation();
    assert!(
        rot_deg(prop_anim_rot, prop_bind_rot) <= 0.5,
        "IBM accessory detached from Hips rotation: {:.2}°",
        rot_deg(prop_anim_rot, prop_bind_rot)
    );
    assert!(
        (prop_anim_pos - prop_bind_pos).length() <= 1e-3,
        "IBM accessory detached from Hips translation: {:.5}",
        (prop_anim_pos - prop_bind_pos).length()
    );
    assert!(
        (globals[prop].to_scale_rotation_translation().2
            - bind[prop].to_scale_rotation_translation().2)
            .length()
            > 0.05,
        "IBM accessory must actually move with the animated body"
    );

    // Local path must match the globals path and stay finite: the IBM formula
    // `global = inverse(IBM) * (local * inverse(bind_local))` is exactly what
    // the skinning palette evaluates.
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        1.0,
        &mut locals,
    ));
    assert!(locals.iter().all(|m| matrix_is_finite(*m)));
    assert_ne!(
        locals[marker], target.bind_local[marker],
        "IBM un-mapped marker local must be driven by its parent's motion"
    );
    assert_ne!(
        locals[prop], target.bind_local[prop],
        "IBM standalone accessory local must be driven by its anchor"
    );
    let locals_globals: Vec<Mat4> = locals
        .iter()
        .enumerate()
        .map(|(ji, local)| {
            let ibm_inv = Mat4::from_cols_array_2d(&target.inverse_bind[ji]).inverse();
            ibm_inv * (*local * target.bind_local[ji].inverse())
        })
        .collect();
    let diff = max_pos_diff(&globals, &locals_globals, 0..target.joint_parents.len());
    assert!(diff <= 1e-5, "IBM locals/globals mismatch: diff {diff:.5}");
}

/// Effective socket inference from native clips must be robust to dropped
/// native poses, hierarchy-parented accessories must keep their parent bind
/// local, and a retargeted clip whose source prop detaches must not pull the
/// accessory off its target anchor.
#[test]
fn native_clip_socket_inference_ignores_dropped_poses_and_hierarchy_parent_wins() {
    let (mut target_names, mut target_parents, mut target_bind) = required_skeleton_parts();
    // 11 WeaponRoot: standalone accessory under the structural Armature root.
    // 12 HierarchyProp: accessory parented to mapped LeftUpperArm (joint 3).
    target_names.push("WeaponRoot".to_string());
    target_names.push("HierarchyProp".to_string());
    target_parents.push(Some(0));
    target_parents.push(Some(3));
    target_bind.push(Mat4::from_translation(Vec3::new(0.25, 1.15, 0.0)));
    target_bind.push(Mat4::from_translation(Vec3::new(0.06, 0.0, 0.0)));
    let mut target = synthetic_skin_asset(target_names, target_parents, target_bind, false);
    let bind_target = bind_globals(&target);
    let target_h = target_height(&target);
    let arm = 3usize;
    let weapon_root = 11usize;
    let hierarchy_prop = 12usize;

    let duration = 1.0f32;
    let sample_count = 9usize;
    let arm_rots: Vec<Quat> = (0..sample_count)
        .map(|i| {
            let frac = i as f32 / (sample_count - 1) as f32;
            Quat::from_axis_angle(Vec3::Z, 60.0_f32.to_radians() * frac)
        })
        .collect();
    let (_, _, arm_bind_trans) = target.bind_local[arm].to_scale_rotation_translation();
    let hips_global = bind_target[1];
    let arm_bind_inv = bind_target[arm].inverse();
    let mut attached_positions = Vec::with_capacity(sample_count);
    let mut attached_rotations = Vec::with_capacity(sample_count);
    for &arm_rot in &arm_rots {
        let local_arm = Mat4::from_scale_rotation_translation(Vec3::ONE, arm_rot, arm_bind_trans);
        let arm_global = hips_global * local_arm;
        let delta = arm_global * arm_bind_inv;
        let desired_prop = delta * bind_target[weapon_root];
        let (_, rot, pos) = desired_prop.to_scale_rotation_translation();
        attached_positions.push(pos);
        attached_rotations.push(rot);
    }
    let native_attached = AnimationClip {
        name: "NativeAttached".to_string(),
        duration_s: duration,
        fps: 30.0,
        channels: vec![
            sampled_rot_channel(arm, duration, &arm_rots),
            sampled_rot_channel(weapon_root, duration, &attached_rotations),
            sampled_translation_channel(weapon_root, duration, &attached_positions),
        ],
    };

    // Native clip where the weapon and the hierarchy child are dropped far
    // from their bones: these frames must be treated as outliers when picking
    // the effective socket and ignored when retargeting them.
    let dropped_pos =
        bind_target[weapon_root].to_scale_rotation_translation().2 + Vec3::new(0.9, 0.4, 0.0);
    let dropped_rot = Quat::from_axis_angle(Vec3::Y, 0.6);
    let child_bind_trans = target.bind_local[hierarchy_prop]
        .to_scale_rotation_translation()
        .2;
    let child_dropped_pos = child_bind_trans + Vec3::new(0.5, 0.2, 0.15);
    let child_dropped_rot = Quat::from_axis_angle(Vec3::Z, 1.2);
    let native_dropped = AnimationClip {
        name: "NativeDropped".to_string(),
        duration_s: duration,
        fps: 30.0,
        channels: vec![
            sampled_rot_channel(arm, duration, &arm_rots),
            sampled_rot_channel(weapon_root, duration, &vec![dropped_rot; sample_count]),
            sampled_translation_channel(weapon_root, duration, &vec![dropped_pos; sample_count]),
            sampled_rot_channel(
                hierarchy_prop,
                duration,
                &vec![child_dropped_rot; sample_count],
            ),
            sampled_translation_channel(
                hierarchy_prop,
                duration,
                &vec![child_dropped_pos; sample_count],
            ),
        ],
    };
    target.clips = vec![native_attached, native_dropped];
    let source = target.clone();

    let rel_bind_weapon = relative_transform(bind_target[arm], bind_target[weapon_root]);
    let (_, rel_bind_weapon_rot, rel_bind_weapon_pos) =
        rel_bind_weapon.to_scale_rotation_translation();
    let rel_bind_child = relative_transform(bind_target[arm], bind_target[hierarchy_prop]);
    let (_, rel_bind_child_rot, rel_bind_child_pos) =
        rel_bind_child.to_scale_rotation_translation();

    // The native dropped clip really moves the source prop and child far away.
    let source_dropped = asset_joint_globals_with_clip(&source, Some(&target.clips[1]), 0.5);
    assert!(
        (source_dropped[weapon_root]
            .to_scale_rotation_translation()
            .2
            - bind_target[weapon_root].to_scale_rotation_translation().2)
            .length()
            > 0.5,
        "NativeDropped must detach the source WeaponRoot"
    );
    assert!(
        (source_dropped[hierarchy_prop]
            .to_scale_rotation_translation()
            .2
            - bind_target[hierarchy_prop]
                .to_scale_rotation_translation()
                .2)
            .length()
            > 0.3,
        "NativeDropped must detach the source HierarchyProp"
    );

    for clip in &target.clips {
        for &t in &sample_frames(clip) {
            let retargeted =
                asset_joint_globals_with_clip_retargeted(&source, Some(clip), t, &target);
            assert!(
                retargeted.iter().all(|m| matrix_is_finite(*m)),
                "[{}] t={t}: non-finite retargeted globals",
                clip.name
            );
            // Inferred socket (LeftUpperArm) was chosen despite NativeDropped.
            let rel_weapon = relative_transform(retargeted[arm], retargeted[weapon_root]);
            let (_, rel_weapon_rot, rel_weapon_pos) = rel_weapon.to_scale_rotation_translation();
            let weapon_pos_err = (rel_weapon_pos - rel_bind_weapon_pos).length();
            let weapon_rot_err = rot_deg(rel_weapon_rot, rel_bind_weapon_rot);
            assert!(
                weapon_pos_err <= 2e-3 * target_h && weapon_rot_err <= 2.0,
                "[{}] t={t}: WeaponRoot detached from inferred socket LeftUpperArm (pos_err={weapon_pos_err:.5}, rot_err={weapon_rot_err:.2}°)",
                clip.name
            );
            // Hierarchy parent is the effective socket: parent bind local wins
            // over the source dropped channel.
            let rel_child = relative_transform(retargeted[arm], retargeted[hierarchy_prop]);
            let (_, rel_child_rot, rel_child_pos) = rel_child.to_scale_rotation_translation();
            let child_pos_err = (rel_child_pos - rel_bind_child_pos).length();
            let child_rot_err = rot_deg(rel_child_rot, rel_bind_child_rot);
            assert!(
                child_pos_err <= 1e-3 * target_h && child_rot_err <= 0.5,
                "[{}] t={t}: HierarchyProp detached from parent LeftUpperArm (pos_err={child_pos_err:.5}, rot_err={child_rot_err:.2}°)",
                clip.name
            );
        }
    }
}
