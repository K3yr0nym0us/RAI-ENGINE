//! Regression tests for humanoid retargeting on the real GLB character assets.
//!
//! Covers every ordered pair among:
//! - `assets/Models/player_demo_model.glb` (shipped player rig, no embedded clips)
//! - `dev/3D Models/GLB/Characters/su_vgdc.glb` (Sketchfab/Mixamo rig, 7 clips)
//! - `dev/3D Models/GLB/Characters/fsb_operator.glb` (27 skins, armature 0.01,
//!   mesh nodes with W=Rx(-90°), fully baked single clip)
//!
//! Tests that need `dev/` assets print an explicit `[skip]` line when a file is
//! absent (CI) and run normally when it is present.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use glam::{Mat4, Quat, Vec3};
use rai_engine_3d::engine3d::config_3d::model_animation::{
    apply_clip_to_locals_retargeted, asset_joint_globals_with_clip,
    asset_joint_globals_with_clip_retargeted, can_retarget, retarget_diagnostics,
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
    MODELS.get_or_init(|| {
        let player = load_required(PLAYER_GLB);
        let su = load_optional(SU_GLB);
        let fsb = load_optional(FSB_GLB);
        Models { player, su, fsb }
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

fn bind_globals(asset: &ModelAsset) -> Vec<Mat4> {
    asset_joint_globals_with_clip(asset, None, 0.0)
}

fn bind_height(asset: &ModelAsset, map: &HumanoidMap) -> f32 {
    let bind = bind_globals(asset);
    let head_j = map
        .get(HumanoidBone::Head)
        .expect("humanoid Head must resolve");
    let head_y = bind[head_j].to_scale_rotation_translation().2.y;
    let feet_y = [HumanoidBone::FootL, HumanoidBone::FootR]
        .into_iter()
        .filter_map(|b| map.get(b))
        .map(|j| bind[j].to_scale_rotation_translation().2.y)
        .fold(f32::INFINITY, f32::min);
    let height = if feet_y.is_finite() {
        (head_y - feet_y).abs()
    } else {
        let hips_j = map
            .get(HumanoidBone::Hips)
            .expect("humanoid Hips must resolve");
        let hips_y = bind[hips_j].to_scale_rotation_translation().2.y;
        (head_y - hips_y).abs()
    };
    assert!(
        height.is_finite() && height > 1e-3,
        "invalid bind height {height} for {}",
        asset.path
    );
    height
}

fn mat4_max_abs_diff(a: &[Mat4], b: &[Mat4]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b.iter())
        .flat_map(|(l, r)| {
            l.to_cols_array()
                .into_iter()
                .zip(r.to_cols_array())
                .map(|(x, y)| (x - y).abs())
        })
        .fold(0.0, f32::max)
}

fn matrix_is_finite(m: Mat4) -> bool {
    m.to_cols_array().iter().all(|v| v.is_finite())
}

fn rot_angle_deg(a: Quat, b: Quat) -> f32 {
    a.normalize().angle_between(b.normalize()).to_degrees()
}

fn mirror_bone(bone: HumanoidBone) -> HumanoidBone {
    use HumanoidBone::*;
    match bone {
        ShoulderL => ShoulderR,
        ShoulderR => ShoulderL,
        UpperArmL => UpperArmR,
        UpperArmR => UpperArmL,
        LowerArmL => LowerArmR,
        LowerArmR => LowerArmL,
        HandL => HandR,
        HandR => HandL,
        UpperLegL => UpperLegR,
        UpperLegR => UpperLegL,
        LowerLegL => LowerLegR,
        LowerLegR => LowerLegL,
        FootL => FootR,
        FootR => FootL,
        ToesL => ToesR,
        ToesR => ToesL,
        Thumb1L => Thumb1R,
        Thumb1R => Thumb1L,
        Thumb2L => Thumb2R,
        Thumb2R => Thumb2L,
        Thumb3L => Thumb3R,
        Thumb3R => Thumb3L,
        Index1L => Index1R,
        Index1R => Index1L,
        Index2L => Index2R,
        Index2R => Index2L,
        Index3L => Index3R,
        Index3R => Index3L,
        Middle1L => Middle1R,
        Middle1R => Middle1L,
        Middle2L => Middle2R,
        Middle2R => Middle2L,
        Middle3L => Middle3R,
        Middle3R => Middle3L,
        Ring1L => Ring1R,
        Ring1R => Ring1L,
        Ring2L => Ring2R,
        Ring2R => Ring2L,
        Ring3L => Ring3R,
        Ring3R => Ring3L,
        Pinky1L => Pinky1R,
        Pinky1R => Pinky1L,
        Pinky2L => Pinky2R,
        Pinky2R => Pinky2L,
        Pinky3L => Pinky3R,
        Pinky3R => Pinky3L,
        Hips | Spine | Spine1 | Chest | Neck | Head => bone,
    }
}

fn rotation_joints(clip: &AnimationClip) -> HashSet<usize> {
    clip.channels
        .iter()
        .filter(|c| matches!(c.property, AnimProperty::Rotation))
        .map(|c| c.joint_index)
        .collect()
}

fn channel_joints(clip: &AnimationClip) -> HashSet<usize> {
    clip.channels.iter().map(|c| c.joint_index).collect()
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

/// Clip authored from the source rig's own bind locals: playing it reproduces
/// the source bind pose exactly, so a correct retarget must leave the target in
/// its own bind pose (delta 0 on every mapped bone).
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
        let local = source.bind_local[joint];
        let (scale, rot, trans) = local.to_scale_rotation_translation();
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

/// Modest authored motion on the source rig: a few mapped bones rotate by
/// 10–25° around their bind local rotations and Hips translates a few cm.
/// Unanimated mapped bones have no channel at all.
fn build_motion_clip(source: &ModelAsset, source_map: &HumanoidMap) -> AnimationClip {
    let mut channels = Vec::new();
    let hips_joint = source_map
        .get(HumanoidBone::Hips)
        .expect("humanoid Hips must resolve");
    let (_, hips_rot, hips_trans) = source.bind_local[hips_joint].to_scale_rotation_translation();
    channels.push(rot_channel(
        hips_joint,
        [
            (0.0, hips_rot),
            (
                1.0,
                (hips_rot * Quat::from_axis_angle(Vec3::Y, 8.0_f32.to_radians())).normalize(),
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

    let modest_rotations = [
        (HumanoidBone::Spine, Vec3::Y, 10.0_f32),
        (HumanoidBone::Neck, Vec3::Z, 10.0),
        (HumanoidBone::UpperArmL, Vec3::X, 20.0),
        (HumanoidBone::LowerArmL, Vec3::X, 25.0),
        (HumanoidBone::UpperLegR, Vec3::X, 15.0),
    ];
    for (bone, axis, deg) in modest_rotations {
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

/// Real source clips plus one synthetic motion clip used to validate known
/// modest rotations and a clip with mapped bones that have no channels.
fn test_clips(source: &ModelAsset, source_map: &HumanoidMap) -> Vec<AnimationClip> {
    let mut clips = source.clips.clone();
    clips.push(build_motion_clip(source, source_map));
    clips
}

fn frames_for_clip(clip: &AnimationClip) -> [f32; 4] {
    let duration = clip.duration_s.max(1.0 / 30.0);
    [0.0, 0.25 * duration, 0.5 * duration, 0.75 * duration]
}

fn for_each_available_pair(
    mut f: impl FnMut(&str, &Arc<ModelAsset>, &str, &Arc<ModelAsset>),
) -> usize {
    let models = models();
    let mut tested = 0usize;
    for (source_name, target_name) in PAIR_NAMES {
        let (Some(source), Some(target)) = (models.get(source_name), models.get(target_name))
        else {
            eprintln!(
                "[skip] pair {source_name}->{target_name}: missing GLB in dev/3D Models/GLB/Characters"
            );
            continue;
        };
        tested += 1;
        f(source_name, source, target_name, target);
    }
    tested
}

#[test]
fn can_retarget_and_plan_build_for_all_glb_pairs() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let diag = retarget_diagnostics(source, target);
        eprintln!(
            "[gate] {pair}: gate={} mirrored={} ratio={:.5} mapped={} src_ibm={} tgt_ibm={}",
            diag.gate_passed,
            diag.mirrored,
            diag.height_ratio,
            diag.mapped_bones,
            diag.source_bind_pose_from_ibm,
            diag.target_bind_pose_from_ibm
        );

        assert!(
            diag.gate_passed,
            "{pair}: gate rejected: {:?}",
            diag.rejection_reason
        );
        assert_eq!(diag.rejection_reason, None, "{pair}: rejection reason");
        assert_eq!(
            can_retarget(source, target),
            diag.gate_passed,
            "{pair}: can_retarget mismatch"
        );
        assert!(
            can_retarget(source, target),
            "{pair}: can_retarget must be true"
        );
        assert!(
            diag.source_missing_required.is_empty(),
            "{pair}: source missing required {:?}",
            diag.source_missing_required
        );
        assert!(
            diag.target_missing_required.is_empty(),
            "{pair}: target missing required {:?}",
            diag.target_missing_required
        );
        assert_eq!(
            diag.mapped_bones,
            HumanoidBone::COUNT,
            "{pair}: complete rigs must map all canonical bones"
        );
        assert!(diag.alignment.is_finite(), "{pair}: non-finite alignment");
        let align_len = diag.alignment.length();
        assert!(
            (align_len - 1.0).abs() < 1e-3,
            "{pair}: alignment not unit quaternion (len {align_len})"
        );

        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let source_h = bind_height(source, &source_map);
        let target_h = bind_height(target, &target_map);
        let expected_ratio = target_h / source_h;
        assert!(
            diag.height_ratio.is_finite() && diag.height_ratio > 0.0,
            "{pair}: invalid height_ratio {}",
            diag.height_ratio
        );
        let factor = diag.height_ratio / expected_ratio;
        assert!(
            (0.5..=2.0).contains(&factor),
            "{pair}: height_ratio {:.5} implausible (bind heights {:.3}/{:.3} => {:.5}, factor {:.3}x)",
            diag.height_ratio,
            target_h,
            source_h,
            expected_ratio,
            factor
        );

        let clip = test_clips(source, &source_map)
            .into_iter()
            .next()
            .expect("at least one test clip");
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);
        let mut locals = target.bind_local[..joint_count].to_vec();
        let ran = apply_clip_to_locals_retargeted(source, &clip, target, 0.0, &mut locals);
        assert!(ran, "{pair}: retarget plan must build and apply");
        assert!(
            locals.iter().all(|m| matrix_is_finite(*m)),
            "{pair}: retarget produced non-finite locals"
        );
    });
    assert_eq!(
        tested,
        models().available_pair_count(),
        "every pair with present GLBs must be exercised"
    );
    if tested < 6 {
        eprintln!("[skip] only {tested}/6 pairs exercised (missing dev GLBs)");
    }
}

#[test]
fn rest_clip_keeps_target_bind_pose_for_all_glb_pairs() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let diag = retarget_diagnostics(source, target);
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let target_h = bind_height(target, &target_map);
        let bind_clip = build_bind_clip(source, &source_map);
        let target_bind = bind_globals(target);
        let globals =
            asset_joint_globals_with_clip_retargeted(source, Some(&bind_clip), 0.0, target);
        assert_eq!(
            globals.len(),
            target.joint_parents.len().min(MAX_JOINTS),
            "{pair}: globals length"
        );

        for bone in HumanoidBone::ALL {
            let source_bone = if diag.mirrored {
                mirror_bone(bone)
            } else {
                bone
            };
            let (Some(source_joint), Some(target_joint)) =
                (source_map.get(source_bone), target_map.get(bone))
            else {
                continue;
            };
            let _ = source_joint;
            let retargeted = globals[target_joint];
            let bind = target_bind[target_joint];
            assert!(
                matrix_is_finite(retargeted),
                "{pair}: {bone:?} non-finite rest pose matrix"
            );
            let (_, ret_rot, ret_pos) = retargeted.to_scale_rotation_translation();
            let (_, bind_rot, bind_pos) = bind.to_scale_rotation_translation();
            let rot_deg = rot_angle_deg(ret_rot, bind_rot);
            let pos_err = (ret_pos - bind_pos).length();
            assert!(
                rot_deg <= 2.0,
                "{pair}: rest clip rotates target {bone:?} by {rot_deg:.2}° from bind (expected ~0)"
            );
            assert!(
                pos_err <= 0.01 * target_h + 1e-4,
                "{pair}: rest clip moves target {bone:?} by {pos_err:.5} (target height {target_h:.3})"
            );
        }
    });
    assert_eq!(tested, models().available_pair_count());
}

#[test]
fn clip_poses_stay_within_target_scale_and_transfer_world_rotations() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let diag = retarget_diagnostics(source, target);
        assert!(diag.gate_passed, "{pair}: gate rejected");
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let target_h = bind_height(target, &target_map);
        let target_bind = bind_globals(target);
        let source_bind = bind_globals(source);
        let hips_joint = target_map
            .get(HumanoidBone::Hips)
            .expect("target Hips must resolve");
        let target_bind_hips = target_bind[hips_joint].to_scale_rotation_translation().2;

        for clip in test_clips(source, &source_map) {
            let is_synthetic = clip.name.starts_with("__");
            for time in frames_for_clip(&clip) {
                let globals =
                    asset_joint_globals_with_clip_retargeted(source, Some(&clip), time, target);
                let source_anim = asset_joint_globals_with_clip(source, Some(&clip), time);
                assert_eq!(
                    globals.len(),
                    target.joint_parents.len().min(MAX_JOINTS),
                    "{pair} [{}] t={time}: globals length",
                    clip.name
                );

                for bone in HumanoidBone::ALL {
                    let source_bone = if diag.mirrored {
                        mirror_bone(bone)
                    } else {
                        bone
                    };
                    let (Some(source_joint), Some(target_joint)) =
                        (source_map.get(source_bone), target_map.get(bone))
                    else {
                        continue;
                    };
                    let retargeted = globals[target_joint];
                    assert!(
                        matrix_is_finite(retargeted),
                        "{pair} [{}] t={time}: {bone:?} non-finite global",
                        clip.name
                    );
                    let (ret_scale, ret_rot, ret_pos) = retargeted.to_scale_rotation_translation();
                    let bind = target_bind[target_joint];
                    let (bind_scale, bind_rot, _) = bind.to_scale_rotation_translation();

                    let scale_delta = (ret_scale - bind_scale).abs();
                    let scale_dev = (scale_delta.x / bind_scale.x.abs().max(1e-6))
                        .max(scale_delta.y / bind_scale.y.abs().max(1e-6))
                        .max(scale_delta.z / bind_scale.z.abs().max(1e-6));
                    assert!(
                        scale_dev <= 1.0,
                        "{pair} [{}] t={time}: {bone:?} scale changed {}x vs bind {:?} -> {:?}",
                        clip.name,
                        scale_dev,
                        bind_scale,
                        ret_scale
                    );

                    let pos_from_bind_hips = (ret_pos - target_bind_hips).length();
                    assert!(
                        pos_from_bind_hips <= 3.0 * target_h,
                        "{pair} [{}] t={time}: {bone:?} at {ret_pos:?} is {:.3} from bind Hips (target height {:.3})",
                        clip.name,
                        pos_from_bind_hips,
                        target_h
                    );
                    if bone == HumanoidBone::Hips {
                        let hips_drift = (ret_pos - target_bind_hips).length();
                        assert!(
                            hips_drift <= 2.5 * target_h,
                            "{pair} [{}] t={time}: Hips drifted {:.3} from bind {target_bind_hips:?} -> {ret_pos:?} (target height {:.3})",
                            clip.name,
                            hips_drift,
                            target_h
                        );
                    }

                    // World-space rotation delta contract: target delta
                    // (relative to target bind) must match the source delta
                    // (relative to source bind) aligned into target space.
                    let source_anim_mat = source_anim[source_joint];
                    assert!(
                        matrix_is_finite(source_anim_mat),
                        "{pair} [{}] t={time}: source {source_bone:?} non-finite",
                        clip.name
                    );
                    let (_, source_anim_rot, _) = source_anim_mat.to_scale_rotation_translation();
                    let (_, source_bind_rot, _) =
                        source_bind[source_joint].to_scale_rotation_translation();
                    let source_delta =
                        source_anim_rot.normalize() * source_bind_rot.normalize().inverse();
                    let aligned = diag.alignment * source_delta * diag.alignment.inverse();
                    let expected = (aligned * bind_rot.normalize()).normalize();
                    let actual = ret_rot.normalize();
                    let transfer_err = actual.angle_between(expected).to_degrees();
                    assert!(
                        transfer_err <= 5.0,
                        "{pair} [{}] t={time}: {bone:?} rotation delta error {transfer_err:.2}° (rotation offset vs bind {:.2}°)",
                        clip.name,
                        rot_angle_deg(actual, bind_rot)
                    );

                    let from_bind_deg = rot_angle_deg(actual, bind_rot);
                    if is_synthetic {
                        // Modest authored rotations (<=25° local, <=45° chain)
                        // must not arrive as a ~90–180° bind-space twist.
                        assert!(
                            from_bind_deg <= 90.0,
                            "{pair} [{}] t={time}: {bone:?} synthetic motion rotated {from_bind_deg:.2}° from target bind (max authored chain ~45°)",
                            clip.name
                        );
                    }
                    // Real clips (e.g. su_vgdc "Roll" at 176° from bind) can
                    // legitimately rotate a whole limb/body far from the bind
                    // pose; the world-delta check above validates those
                    // rotations without capping the authored pose.
                }
            }
        }
    });
    assert_eq!(tested, models().available_pair_count());
}

#[test]
fn hips_motion_between_frames_is_bounded_by_target_scale() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let diag = retarget_diagnostics(source, target);
        assert!(diag.gate_passed, "{pair}: gate rejected");
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let target_h = bind_height(target, &target_map);
        let hips_joint = target_map
            .get(HumanoidBone::Hips)
            .expect("target Hips must resolve");
        let bind_hips = bind_globals(target)[hips_joint]
            .to_scale_rotation_translation()
            .2;

        for clip in test_clips(source, &source_map) {
            let mut samples = Vec::new();
            for time in frames_for_clip(&clip) {
                let globals =
                    asset_joint_globals_with_clip_retargeted(source, Some(&clip), time, target);
                let hips = globals[hips_joint];
                assert!(
                    matrix_is_finite(hips),
                    "{pair} [{}] t={time}: non-finite Hips global",
                    clip.name
                );
                let pos = hips.to_scale_rotation_translation().2;
                let drift = (pos - bind_hips).length();
                assert!(
                    drift <= 2.5 * target_h,
                    "{pair} [{}] t={time}: Hips at {pos:?} is {drift:.3} from bind {bind_hips:?} (target height {:.3})",
                    clip.name,
                    target_h
                );
                samples.push((time, pos));
            }
            for i in 0..samples.len() {
                for j in (i + 1)..samples.len() {
                    let (t0, p0) = samples[i];
                    let (t1, p1) = samples[j];
                    let displacement = (p1 - p0).length();
                    assert!(
                        displacement <= 2.5 * target_h,
                        "{pair} [{}]: Hips moved {displacement:.3} between t={t0:.3} and t={t1:.3} (target height {:.3})",
                        clip.name,
                        target_h
                    );
                }
            }
        }
    });
    assert_eq!(tested, models().available_pair_count());
}

#[test]
fn bones_without_clip_channels_stay_at_target_bind_local() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let diag = retarget_diagnostics(source, target);
        assert!(diag.gate_passed, "{pair}: gate rejected");
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let target_h = bind_height(target, &target_map);
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);

        let mut checked_bones = 0usize;
        for clip in test_clips(source, &source_map) {
            let rotation_joints = rotation_joints(&clip);
            let animated_joints = channel_joints(&clip);
            let time = 0.5 * clip.duration_s.max(1.0 / 30.0);
            let mut locals = target.bind_local[..joint_count].to_vec();
            let ran = apply_clip_to_locals_retargeted(source, &clip, target, time, &mut locals);
            assert!(ran, "{pair} [{}]: retarget must run", clip.name);
            assert!(
                locals.iter().all(|m| matrix_is_finite(*m)),
                "{pair} [{}]: non-finite locals",
                clip.name
            );

            for bone in HumanoidBone::ALL {
                let source_bone = if diag.mirrored {
                    mirror_bone(bone)
                } else {
                    bone
                };
                let (Some(source_joint), Some(target_joint)) =
                    (source_map.get(source_bone), target_map.get(bone))
                else {
                    continue;
                };
                if rotation_joints.contains(&source_joint) {
                    continue;
                }
                checked_bones += 1;
                let local = locals[target_joint];
                let bind_local = target.bind_local[target_joint];
                let (_, local_rot, local_trans) = local.to_scale_rotation_translation();
                let (_, bind_rot, bind_trans) = bind_local.to_scale_rotation_translation();
                let rot_err = rot_angle_deg(local_rot, bind_rot);
                assert!(
                    rot_err <= 2.0,
                    "{pair} [{}] t={time}: {bone:?} has no rotation channel but target local rotated {rot_err:.2}° from bind",
                    clip.name
                );
                if !animated_joints.contains(&source_joint) {
                    let pos_err = (local_trans - bind_trans).length();
                    let pos_tol = 0.002 * bind_trans.length().max(1.0);
                    assert!(
                        pos_err <= pos_tol,
                        "{pair} [{}] t={time}: {bone:?} has no channels but target local translated by {pos_err:.5} (tol {pos_tol:.5}, target height {target_h:.3})",
                        clip.name
                    );
                }
            }
        }
        assert!(
            checked_bones > 0,
            "{pair}: synthetic motion clip must include mapped bones without channels"
        );
    });
    assert_eq!(tested, models().available_pair_count());
}

#[test]
fn same_instant_retarget_is_deterministic_and_idempotent() {
    let tested = for_each_available_pair(|source_name, source, target_name, target| {
        let pair = format!("{source_name}->{target_name}");
        let source_map = HumanoidMap::resolve_asset(source);
        let target_map = HumanoidMap::resolve_asset(target);
        let _ = target_map;
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);

        for clip in test_clips(source, &source_map) {
            let duration = clip.duration_s.max(1.0 / 30.0);
            let time = 0.5 * duration;
            let other_time = 0.25 * duration;

            let g1 = asset_joint_globals_with_clip_retargeted(source, Some(&clip), time, target);
            let g2 = asset_joint_globals_with_clip_retargeted(source, Some(&clip), time, target);
            let g_diff = mat4_max_abs_diff(&g1, &g2);
            assert!(
                g_diff <= 1e-6,
                "{pair} [{}]: same instant retarget changed by {g_diff:.3e}",
                clip.name
            );

            let mut locals1 = target.bind_local[..joint_count].to_vec();
            let mut locals2 = target.bind_local[..joint_count].to_vec();
            assert!(apply_clip_to_locals_retargeted(
                source,
                &clip,
                target,
                time,
                &mut locals1
            ));
            assert!(apply_clip_to_locals_retargeted(
                source,
                &clip,
                target,
                time,
                &mut locals2
            ));
            let fresh_diff = mat4_max_abs_diff(&locals1, &locals2);
            assert!(
                fresh_diff <= 1e-5,
                "{pair} [{}]: fresh apply not deterministic (diff {fresh_diff:.3e})",
                clip.name
            );

            let mut reapplied = locals1.clone();
            assert!(apply_clip_to_locals_retargeted(
                source,
                &clip,
                target,
                time,
                &mut reapplied
            ));
            let reapply_diff = mat4_max_abs_diff(&locals1, &reapplied);
            assert!(
                reapply_diff <= 1e-5,
                "{pair} [{}]: reapplying same instant changed pose by {reapply_diff:.3e}",
                clip.name
            );

            let mut interleaved = locals1.clone();
            assert!(apply_clip_to_locals_retargeted(
                source,
                &clip,
                target,
                other_time,
                &mut interleaved
            ));
            assert!(apply_clip_to_locals_retargeted(
                source,
                &clip,
                target,
                time,
                &mut interleaved
            ));
            let interleaved_diff = mat4_max_abs_diff(&locals1, &interleaved);
            assert!(
                interleaved_diff <= 1e-5,
                "{pair} [{}]: retarget depends on previously applied instant (diff {interleaved_diff:.3e})",
                clip.name
            );
        }
    });
    assert_eq!(tested, models().available_pair_count());
}
