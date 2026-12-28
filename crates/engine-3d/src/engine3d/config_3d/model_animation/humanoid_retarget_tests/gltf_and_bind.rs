use super::*;
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4};

#[test]
fn phase3b_unmapped_source_root_falls_back_to_legacy_lock_and_delta() {
    // Source root is Chest (optional bone); the target rig resolves
    // every required bone but has no Chest, so the source root has no
    // mapped counterpart: lock/delta use the plain target pair.
    let (source, target) = unmapped_root_test_rigs();

    let source_clip = &source.clips[0];
    let target_clip = &target.clips[0];
    assert_eq!(root_joint_index(&source, source_clip), Some(2)); // Chest in source space
    assert_eq!(
        mapped_target_root_joint(&source, source_clip, &target),
        None
    );

    // The pose clip is still the retargeted source clip...
    let effective = effective_clip(Some(&source), None, &target, target_clip);
    assert!(effective.source.is_some());
    assert!(std::ptr::eq(effective.clip, source_clip));

    // ...but delta is the exact plain target delta.
    assert_eq!(
        root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0),
        root_motion_delta(&target, target_clip, 0.0, 1.0)
    );

    // And the lock falls back to the plain target root (Hips):
    // XZ pinned to bind, Y preserved.
    let mut locals = target.bind_local.clone();
    locals[HIPS] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
    lock_root_planar_translation_selected(&mut locals, &target, &effective);
    let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_translation, Vec3::new(0.0, 0.7, 0.0));
}

#[test]
fn phase3b_reresolving_with_source_clip_input_still_locks_legacy_target_root() {
    // Regression for the write-path composition bug: update used to
    // hand the already-effective (source) clip to
    // `write_joint_matrices_all_parts`, whose re-resolution then
    // stored that source clip as `EffectiveClip::target_clip`. In
    // the unmapped-root scenario the lock fallback read
    // `root_joint_index(target, source_clip)` — a raw source-space
    // index — while the entity delta (computed from the real target
    // clip) used the plain target root: lock and delta decoupled.
    // This composes exactly that re-resolution input; it is red on
    // the pre-fix code (target_clip stays the source clip, lock
    // pins joint 2) and green after the fix (caller passes the
    // target clip and `effective_clip` normalizes either homonym
    // reference back to the target asset's own clip).
    let (source, target) = unmapped_root_test_rigs();
    let source_clip = &source.clips[0];
    let target_clip = &target.clips[0];
    assert_eq!(
        mapped_target_root_joint(&source, source_clip, &target),
        None
    );
    // Raw source index read in target space vs. the real target root.
    assert_eq!(root_joint_index(&target, source_clip), Some(2));
    assert_eq!(root_joint_index(&target, target_clip), Some(HIPS));

    let effective = effective_clip(Some(&source), None, &target, source_clip);
    assert!(effective.source.is_some());
    assert!(std::ptr::eq(effective.clip, source_clip));
    let effective_target_clip = effective.target_clip.expect("target homonym clip");
    assert!(std::ptr::eq(effective_target_clip, target_clip));
    assert_eq!(root_joint_index(&target, effective_target_clip), Some(HIPS));
    // Same root the delta fallback uses (real target clip path).
    assert_eq!(
        root_joint_index(&target, effective_target_clip),
        root_joint_index(&target, target_clip)
    );
    assert_eq!(
        root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0),
        root_motion_delta(&target, target_clip, 0.0, 1.0)
    );

    let mut locals = target.bind_local.clone();
    locals[HIPS] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
    locals[2] = Mat4::from_translation(Vec3::new(5.0, 0.7, 5.0));
    lock_root_planar_translation_selected(&mut locals, &target, &effective);
    let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_translation, Vec3::new(0.0, 0.7, 0.0));
    // Joint 2 (the raw source index) must remain untouched.
    let (_, _, raw_translation) = locals[2].to_scale_rotation_translation();
    assert_vec_close(raw_translation, Vec3::new(5.0, 0.7, 5.0));
}

/// glTF scene-hierarchy rigs (the real imported shape): `joint_parents`
#[test]
fn gltf_scene_hierarchy_retarget_changes_pose_and_matches_world_delta() {
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    source_bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    let source = gltf_scene_rig(&source_names(), source_bind, Mat4::IDENTITY, Mat4::IDENTITY);

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.4, 0.0));
    target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.15, 0.0, 0.0),
    );
    target_bind[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.2, 0.0));
    let target = gltf_scene_rig(
        &target_names(),
        target_bind.clone(),
        Mat4::from_rotation_x(FRAC_PI_2),
        Mat4::from_rotation_translation(
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
            Vec3::new(0.1, 0.0, 0.0),
        ),
    );

    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.2, 1.1, -0.4]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(LOWER_LEG_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
        ],
    };

    // Self-retarget invariance on the glTF scene path: retargeting a rig
    // onto itself must reproduce its own animated globals exactly.
    let own_globals = asset_joint_globals_with_clip(&source, Some(&clip), 0.0);
    let self_globals = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &source);
    assert_matrices_close(&self_globals, &own_globals);

    let mut locals = target_bind.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals,
    ));
    for ji in [UPPER_ARM_L, LOWER_LEG_L] {
        assert!(
            locals[ji] != target_bind[ji],
            "joint {ji} local must differ from bind under the retargeted clip"
        );
    }

    // World rotation at UpperArmL must equal the world-space delta
    // premultiplied onto the target bind world rotation.
    let src_anim = asset_joint_globals_with_clip(&source, Some(&clip), 0.0);
    let src_bind = asset_joint_globals_with_clip(&source, None, 0.0);
    let tgt_bind = asset_joint_globals_with_clip(&target, None, 0.0);
    let (_, src_anim_rot, _) = src_anim[UPPER_ARM_L].to_scale_rotation_translation();
    let (_, src_bind_rot, _) = src_bind[UPPER_ARM_L].to_scale_rotation_translation();
    let (_, tgt_bind_rot, _) = tgt_bind[UPPER_ARM_L].to_scale_rotation_translation();
    let desired = src_anim_rot * src_bind_rot.inverse() * tgt_bind_rot;
    let retargeted = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &target);
    let (_, got_rot, _) = retargeted[UPPER_ARM_L].to_scale_rotation_translation();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        assert_vec_close(got_rot * axis, desired * axis);
    }
    // The descendant LowerArmL follows its animated parent: its world
    // pose must differ from the target bind world pose.
    assert!(retargeted[LOWER_ARM_L] != tgt_bind[LOWER_ARM_L]);
}

/// Regression for FBX/Sketchfab glTF rigs: joint nodes
/// sit in a posed stance while the skin bind pose encoded in IBM differs
/// (and may live in another axis/frame). Positions MUST come from the
/// space of the animated hierarchy globals (`node-rest` when
/// `bind_pose_from_ibm == false`); taking `inv(IBM)` here used to mix
/// spaces and fold a constant static delta into every frame. The IBM only
/// tells which pose the mesh was modelled in.
#[test]
fn retarget_uses_same_bind_space_as_animated_globals() {
    // Source node-rest stance: Spine bent 90° around X; UpperArmL child of
    // Spine inherits that bend.
    let mut source_rest = vec![Mat4::IDENTITY; JOINTS];
    source_rest[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_rest[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
    source_rest[SPINE] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        Vec3::new(0.0, 0.2, 0.0),
    );
    source_rest[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    source_rest[LOWER_LEG_L] = Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    let source_rest_rig = gltf_scene_rig(
        &source_names(),
        source_rest.clone(),
        Mat4::IDENTITY,
        Mat4::IDENTITY,
    );
    // A populated skin IBM (neutral T-pose) that differs from node-rest
    // but is NOT the renderer bind path (`bind_pose_from_ibm == false`).
    let t_pose_local: Vec<Mat4> = source_rest
        .iter()
        .map(|local| Mat4::from_translation(local.to_scale_rotation_translation().2))
        .collect();
    let t_pose_rig = gltf_scene_rig(
        &source_names(),
        t_pose_local,
        Mat4::IDENTITY,
        Mat4::IDENTITY,
    );
    let t_pose_globals = asset_joint_globals_with_locals(&t_pose_rig, &t_pose_rig.bind_local);
    let source = mark_as_skin_bound(source_rest_rig, &t_pose_globals);

    let mut target = gltf_scene_rig(
        &target_names(),
        vec![Mat4::IDENTITY; JOINTS],
        Mat4::IDENTITY,
        Mat4::IDENTITY,
    );
    let target_bind = asset_joint_globals_with_locals(&target, &target.bind_local);
    target = mark_as_skin_bound(target, &target_bind);

    let spine_world = |clip: &AnimationClip| {
        let mut locals = target.bind_local.clone();
        assert!(apply_clip_to_locals_retargeted(
            &source,
            clip,
            &target,
            0.0,
            &mut locals,
        ));
        let globals = asset_joint_globals_with_locals(&target, &locals);
        globals[SPINE].to_scale_rotation_translation().1
    };
    // The node-rest stance is just another pose: the target takes it.
    let bent = spine_world(&AnimationClip {
        id: "rest".to_string(),
        name: "rest".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            SPINE,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    });
    let expected = Quat::from_axis_angle(Vec3::X, FRAC_PI_2);
    assert_vec_close(bent * Vec3::Y, expected * Vec3::Y);
    // And the pose the mesh was modelled in leaves the target in its own.
    let straight = spine_world(&AnimationClip {
        id: "straight".to_string(),
        name: "straight".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(SPINE, Quat::IDENTITY)],
    });
    assert_vec_close(straight * Vec3::Y, Vec3::Y);
    assert_vec_close(straight * Vec3::Z, Vec3::Z);
}

/// Regression for rotated-armature glTF chains: the source Hips
/// translation lives in a rotated armature frame. It must be transferred
/// as a world-space displacement into the target parent frame, not copied
/// verbatim into the target's local axes (which mapped vertical/forward
/// motion to the wrong world axes).
#[test]
fn retarget_maps_hips_translation_through_world_frame() {
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.8, 0.0));
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    let source = gltf_scene_rig(
        &source_names(),
        source_bind,
        Mat4::from_rotation_y(FRAC_PI_2),
        Mat4::IDENTITY,
    );

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.4, 0.0));
    target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.15, 0.0, 0.0));
    let target = gltf_scene_rig(
        &target_names(),
        target_bind.clone(),
        Mat4::IDENTITY,
        Mat4::IDENTITY,
    );

    let clip = AnimationClip {
        id: "run".to_string(),
        name: "run".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            HIPS,
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.2],
        )],
    };

    let mut locals = target_bind.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        1.0,
        &mut locals,
    ));
    let (_, _, hips_local) = locals[HIPS].to_scale_rotation_translation();
    // The source armature turns the character towards +X, so its local +Z is
    // forward: the target, facing +Z, moves forward too. Height ratio is 0.5.
    assert_vec_close(hips_local, Vec3::new(0.0, 0.5, 0.1));

    let globals = asset_joint_globals_with_locals(&target, &locals);
    let (_, _, hips_world) = globals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_world, Vec3::new(0.0, 0.5, 0.1));
}

/// Regression for left/right-mirrored humanoid rigs: when the target's
/// `Left*` bones sit on the opposite lateral side of the source's, lateral
/// rotations must be cross-mapped (source Left drives target Right and
/// vice versa) or arms/legs rotate inward instead of outward.
#[test]
fn retarget_cross_maps_left_right_on_mirrored_rest_skeletons() {
    let canonical_names: Vec<String> = HumanoidBone::ALL
        .iter()
        .map(|bone| bone.as_str().to_string())
        .collect();
    let name_refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
    let bone_index = |names: &[String], bone: HumanoidBone| -> usize {
        names
            .iter()
            .position(|name| name == bone.as_str())
            .expect("canonical bone name")
    };

    let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
    source_bind[bone_index(&canonical_names, HumanoidBone::Hips)] =
        Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::Head)] =
        Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::UpperArmL)] =
        Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::UpperArmR)] =
        Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::LowerArmL)] =
        Mat4::from_translation(Vec3::new(0.5, 1.4, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::LowerArmR)] =
        Mat4::from_translation(Vec3::new(-0.5, 1.4, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::FootL)] =
        Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::FootR)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
    source_bind[bone_index(&canonical_names, HumanoidBone::ToesL)] =
        Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
    source_bind[bone_index(&canonical_names, HumanoidBone::ToesR)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
    let source = test_asset(&name_refs, source_bind);

    let mut target_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
    target_bind[bone_index(&canonical_names, HumanoidBone::Hips)] =
        Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::Head)] =
        Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::UpperArmL)] =
        Mat4::from_translation(Vec3::new(-0.15, 1.4, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::UpperArmR)] =
        Mat4::from_translation(Vec3::new(0.15, 1.4, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::LowerArmL)] =
        Mat4::from_translation(Vec3::new(-0.4, 1.4, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::LowerArmR)] =
        Mat4::from_translation(Vec3::new(0.4, 1.4, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::FootL)] =
        Mat4::from_translation(Vec3::new(-0.08, 0.1, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::FootR)] =
        Mat4::from_translation(Vec3::new(0.08, 0.1, 0.0));
    target_bind[bone_index(&canonical_names, HumanoidBone::ToesL)] =
        Mat4::from_translation(Vec3::new(-0.08, 0.1, 0.12));
    target_bind[bone_index(&canonical_names, HumanoidBone::ToesR)] =
        Mat4::from_translation(Vec3::new(0.08, 0.1, 0.12));
    let target = test_asset(&name_refs, target_bind.clone());

    let source_upper_l = bone_index(&canonical_names, HumanoidBone::UpperArmL);
    let clip = AnimationClip {
        id: "raise".to_string(),
        name: "raise".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            source_upper_l,
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
        )],
    };

    let mut locals = target_bind;
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals,
    ));
    let globals = asset_joint_globals_with_locals(&target, &locals);
    let target_upper_r = bone_index(&canonical_names, HumanoidBone::UpperArmR);
    let target_upper_l = bone_index(&canonical_names, HumanoidBone::UpperArmL);
    let (_, rot_r, _) = globals[target_upper_r].to_scale_rotation_translation();
    assert_vec_close(
        rot_r * Vec3::X,
        Vec3::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0),
    );
    let (_, rot_l, _) = globals[target_upper_l].to_scale_rotation_translation();
    assert_vec_close(rot_l * Vec3::X, Vec3::X);
}
