//! Per-frame fidelity: whatever the two rigs look like at rest, the retargeted
//! bones must point where the source bones point, as seen by each character.

use super::*;
use crate::engine3d::config_3d::model_asset::HumanoidBone as B;

/// (bone, parent, offset from the parent in character space for a T-pose).
const SKELETON: &[(B, Option<B>, [f32; 3])] = &[
    (B::Hips, None, [0.0, 1.0, 0.0]),
    (B::Spine, Some(B::Hips), [0.0, 0.2, 0.0]),
    (B::Chest, Some(B::Spine), [0.0, 0.25, 0.0]),
    (B::Head, Some(B::Chest), [0.0, 0.3, 0.0]),
    (B::UpperArmL, Some(B::Chest), [0.2, 0.15, 0.0]),
    (B::LowerArmL, Some(B::UpperArmL), [0.3, 0.0, 0.0]),
    (B::HandL, Some(B::LowerArmL), [0.25, 0.0, 0.0]),
    (B::UpperArmR, Some(B::Chest), [-0.2, 0.15, 0.0]),
    (B::LowerArmR, Some(B::UpperArmR), [-0.3, 0.0, 0.0]),
    (B::HandR, Some(B::LowerArmR), [-0.25, 0.0, 0.0]),
    (B::UpperLegL, Some(B::Hips), [0.1, -0.05, 0.0]),
    (B::LowerLegL, Some(B::UpperLegL), [0.0, -0.45, 0.0]),
    (B::FootL, Some(B::LowerLegL), [0.0, -0.45, 0.0]),
    (B::ToesL, Some(B::FootL), [0.0, -0.05, 0.15]),
    (B::UpperLegR, Some(B::Hips), [-0.1, -0.05, 0.0]),
    (B::LowerLegR, Some(B::UpperLegR), [0.0, -0.45, 0.0]),
    (B::FootR, Some(B::LowerLegR), [0.0, -0.45, 0.0]),
    (B::ToesR, Some(B::FootR), [0.0, -0.05, 0.15]),
];

const SEGMENTS: &[(B, B)] = &[
    (B::UpperArmL, B::LowerArmL),
    (B::LowerArmL, B::HandL),
    (B::UpperArmR, B::LowerArmR),
    (B::LowerArmR, B::HandR),
    (B::UpperLegL, B::LowerLegL),
    (B::LowerLegL, B::FootL),
    (B::UpperLegR, B::LowerLegR),
    (B::LowerLegR, B::FootR),
    (B::Hips, B::Head),
];

#[derive(Clone, Copy)]
struct RigSpec {
    /// Bone lengths relative to the reference skeleton.
    size: f32,
    arm_length: f32,
    /// Arm angle below horizontal in the modelled (skin bind) pose.
    arms_down: f32,
    /// World orientation of the character (facing and axis convention).
    facing: Quat,
    /// Every joint gets an arbitrary bone-axis convention when set.
    twisted_axes: bool,
    /// The node-rest pose is mid-motion instead of the modelled pose.
    posed_rest: bool,
    /// Skin bind stored Z-up in other units, as exporters often do.
    skin_space: Mat4,
}

const PLAIN: RigSpec = RigSpec {
    size: 1.0,
    arm_length: 1.0,
    arms_down: 0.0,
    facing: Quat::IDENTITY,
    twisted_axes: false,
    posed_rest: false,
    skin_space: Mat4::IDENTITY,
};

fn joint(bone: B) -> usize {
    SKELETON
        .iter()
        .position(|(b, ..)| *b == bone)
        .expect("bone in skeleton")
}

fn is_arm(bone: B) -> bool {
    matches!(bone, B::LowerArmL | B::HandL | B::LowerArmR | B::HandR)
}

/// World rotation and position of every joint for a pose given as world-space
/// swings (character frame) applied on top of the T-pose, parent first.
fn pose(spec: RigSpec, arms_down: f32, swings: &[(B, Quat)]) -> Vec<(Quat, Vec3)> {
    let mut swing = vec![Quat::IDENTITY; SKELETON.len()];
    let mut out: Vec<(Quat, Vec3)> = Vec::new();
    let mut positions = vec![Vec3::ZERO; SKELETON.len()];
    for (index, (bone, parent, offset)) in SKELETON.iter().enumerate() {
        let mut offset = Vec3::from(*offset) * spec.size;
        if is_arm(*bone) {
            offset *= spec.arm_length;
        }
        let inherited = parent.map_or(Quat::IDENTITY, |p| swing[joint(p)]);
        positions[index] = match parent {
            Some(p) => positions[joint(*p)] + inherited * offset,
            None => offset,
        };
        let lowered = match bone {
            B::UpperArmL => Quat::from_rotation_z(-arms_down),
            B::UpperArmR => Quat::from_rotation_z(arms_down),
            _ => Quat::IDENTITY,
        };
        let own = swings
            .iter()
            .find(|(b, _)| b == bone)
            .map_or(Quat::IDENTITY, |(_, q)| *q);
        swing[index] = own * inherited * lowered;
        let axes = if spec.twisted_axes {
            Quat::from_euler(
                glam::EulerRot::XYZ,
                0.7 * index as f32,
                1.3,
                -0.4 * index as f32,
            )
        } else {
            Quat::IDENTITY
        };
        out.push((
            spec.facing * swing[index] * axes,
            spec.facing * positions[index],
        ));
    }
    out
}

fn locals(world: &[(Quat, Vec3)]) -> Vec<Mat4> {
    let matrix = |i: usize| Mat4::from_rotation_translation(world[i].0, world[i].1);
    SKELETON
        .iter()
        .enumerate()
        .map(|(i, (_, parent, _))| match parent {
            Some(p) => matrix(joint(*p)).inverse() * matrix(i),
            None => matrix(i),
        })
        .collect()
}

fn walk_swings(phase: f32) -> Vec<(B, Quat)> {
    let s = (phase * std::f32::consts::TAU).sin();
    let x = Quat::from_rotation_x;
    vec![
        (B::Spine, Quat::from_rotation_y(0.2 * s)),
        (B::UpperArmL, x(0.6 * s) * Quat::from_rotation_z(-1.2)),
        (B::LowerArmL, x(-0.5 - 0.3 * s)),
        (B::UpperArmR, x(-0.6 * s) * Quat::from_rotation_z(1.2)),
        (B::LowerArmR, x(-0.5 + 0.3 * s)),
        (B::UpperLegL, x(-0.5 * s)),
        (B::LowerLegL, x(0.4 + 0.4 * s)),
        (B::UpperLegR, x(0.5 * s)),
        (B::LowerLegR, x(0.4 - 0.4 * s)),
    ]
}

fn rig(spec: RigSpec) -> ModelAsset {
    let names: Vec<&str> = SKELETON.iter().map(|(bone, ..)| bone.as_str()).collect();
    let modelled = pose(spec, spec.arms_down, &[]);
    let rest = if spec.posed_rest {
        pose(spec, spec.arms_down, &walk_swings(0.15))
    } else {
        modelled.clone()
    };
    let mut asset = simple_rig(&names, locals(&rest));
    asset.joint_parents = SKELETON
        .iter()
        .map(|(_, parent, _)| parent.map(joint))
        .collect();
    asset.inverse_bind = modelled
        .iter()
        .map(|(rotation, position)| {
            (spec.skin_space * Mat4::from_rotation_translation(*rotation, *position))
                .inverse()
                .to_cols_array_2d()
        })
        .collect();
    asset
}

/// The walk as an animation authored on the rig described by `spec`.
fn walk_clip(spec: RigSpec) -> AnimationClip {
    let frames: Vec<Vec<Mat4>> = (0..=12)
        .map(|f| {
            let mut world = pose(spec, 0.0, &walk_swings(f as f32 / 12.0));
            let travel = spec.facing * Vec3::new(0.0, 0.05, 0.4) * (f as f32 / 12.0) * spec.size;
            for (_, position) in &mut world {
                *position += travel;
            }
            locals(&world)
        })
        .collect();
    let channels = (0..SKELETON.len())
        .flat_map(|ji| {
            let keys = |translation: bool| {
                frames
                    .iter()
                    .enumerate()
                    .map(|(f, frame)| {
                        let (_, r, t) = frame[ji].to_scale_rotation_translation();
                        AnimKeyframe {
                            time: f as f32 / 12.0,
                            translation: translation.then(|| t.to_array()),
                            rotation: (!translation).then(|| r.to_array()),
                            scale: None,
                        }
                    })
                    .collect()
            };
            [
                AnimChannel {
                    joint_index: ji,
                    property: AnimProperty::Translation,
                    keyframes: keys(true),
                },
                AnimChannel {
                    joint_index: ji,
                    property: AnimProperty::Rotation,
                    keyframes: keys(false),
                },
            ]
        })
        .collect();
    AnimationClip {
        id: "walk".to_string(),
        name: "walk".to_string(),
        duration_s: 1.0,
        fps: 12.0,
        channels,
    }
}

fn assert_follows(source_spec: RigSpec, target_spec: RigSpec) {
    let source = rig(source_spec);
    let target = rig(target_spec);
    let clip = walk_clip(source_spec);
    for frame in 0..=12 {
        let time = frame as f32 / 12.0;
        let source_globals = asset_joint_globals_with_clip(&source, Some(&clip), time);
        let target_globals =
            asset_joint_globals_with_clip_retargeted(&source, Some(&clip), time, &target);
        let seen = |globals: &[Mat4], spec: RigSpec, bone: B| {
            spec.facing.inverse() * globals[joint(bone)].transform_point3(Vec3::ZERO)
        };
        for &(from, to) in SEGMENTS {
            let direction = |globals: &[Mat4], spec| {
                (seen(globals, spec, to) - seen(globals, spec, from)).normalize()
            };
            let error = direction(&source_globals, source_spec)
                .angle_between(direction(&target_globals, target_spec))
                .to_degrees();
            assert!(error < 0.1, "frame {frame} {from:?}->{to:?}: {error} deg");
        }
        // Hips travel and height scale with the legs.
        let hips = seen(&target_globals, target_spec, B::Hips) / target_spec.size;
        let expected = seen(&source_globals, source_spec, B::Hips) / source_spec.size;
        assert!(
            (hips - expected).length() < 1e-3,
            "frame {frame} hips {hips:?} vs {expected:?}"
        );
    }
}

#[test]
fn same_skeleton_is_reproduced() {
    assert_follows(PLAIN, PLAIN);
}

#[test]
fn modelled_pose_difference_does_not_offset_the_arms() {
    let a_pose = RigSpec {
        arms_down: 0.8,
        ..PLAIN
    };
    assert_follows(PLAIN, a_pose);
    assert_follows(a_pose, PLAIN);
}

#[test]
fn posed_node_rest_does_not_leak_into_the_motion() {
    let posed = RigSpec {
        posed_rest: true,
        ..PLAIN
    };
    assert_follows(posed, PLAIN);
    assert_follows(PLAIN, posed);
}

#[test]
fn proportions_axes_facing_and_skin_space_are_independent() {
    let other = RigSpec {
        size: 100.0,
        arm_length: 1.4,
        arms_down: 0.6,
        facing: Quat::from_rotation_y(FRAC_PI_2),
        twisted_axes: true,
        posed_rest: true,
        skin_space: Mat4::from_scale_rotation_translation(
            Vec3::splat(0.01),
            Quat::from_rotation_x(-FRAC_PI_2),
            Vec3::ZERO,
        ),
    };
    assert_follows(PLAIN, other);
    assert_follows(other, PLAIN);
}

#[test]
fn hips_is_the_joint_that_carries_legs_and_torso() {
    let mut asset = simple_rig(
        &["Pelvis", "Hip", "Waist", "Head", "L_Thigh", "R_Thigh"],
        vec![Mat4::IDENTITY; 6],
    );
    // Character Creator: Hip -> { Pelvis -> thighs, Waist -> Head }.
    asset.joint_parents = vec![Some(1), None, Some(1), Some(2), Some(0), Some(0)];
    asset.joint_names[4] = "LeftUpperLeg".to_string();
    asset.joint_names[5] = "RightUpperLeg".to_string();
    let map = HumanoidMap::resolve_asset(&asset);
    assert_eq!(map.get(B::Hips), Some(1));
}
