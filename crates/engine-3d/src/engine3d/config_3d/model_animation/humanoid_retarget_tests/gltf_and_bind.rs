use super::*;
use std::collections::HashMap;
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, PI};

#[test]
fn phase3b_unmapped_source_root_falls_back_to_legacy_lock_and_delta() {
    // Source root is Chest (optional bone); the target rig resolves
    // every required bone but has no Chest, so the source root has no
    // mapped counterpart: lock/delta use the legacy target pair.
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

    // ...but delta is the exact legacy target delta.
    assert_eq!(
        root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0),
        root_motion_delta(&target, target_clip, 0.0, 1.0)
    );

    // And the lock falls back to the legacy target root (Hips):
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
    // clip) used the legacy target root: lock and delta decoupled.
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
    // Raw source index read in target space vs. the real legacy root.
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

/// Regression for FBX/Sketchfab glTF rigs (su_vgdc.glb style): joint nodes
/// sit in a posed stance while the skin bind pose encoded in IBM differs
/// (and may live in another axis/frame). The retarget bind MUST share the
/// space of the animated hierarchy globals (`node-rest` when
/// `bind_pose_from_ibm == false`); taking `inv(IBM)` here used to mix
/// spaces and fold a constant static delta into every frame.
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

    // Clip equal to the source node-rest pose -> identity delta on target.
    let bind_clip = AnimationClip {
        name: "rest".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(UPPER_ARM_L, Quat::IDENTITY),
        ],
    };
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &bind_clip,
        &target,
        0.0,
        &mut locals,
    ));
    assert_matrices_close(&locals, &target.bind_local);
    let globals = asset_joint_globals_with_locals(&target, &locals);
    let (_, spine_bind_rot, _) = globals[SPINE].to_scale_rotation_translation();
    assert_vec_close(spine_bind_rot * Vec3::Y, Vec3::Y);
    assert_vec_close(spine_bind_rot * Vec3::X, Vec3::X);

    // Clip that straightens Spine to identity is a -90° X delta relative
    // to the node-rest Spine (not zero relative to the IBM T-pose).
    let straight_clip = AnimationClip {
        name: "straight".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(SPINE, Quat::IDENTITY)],
    };
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &straight_clip,
        &target,
        0.0,
        &mut locals,
    ));
    let globals = asset_joint_globals_with_locals(&target, &locals);
    let (_, spine_rot, _) = globals[SPINE].to_scale_rotation_translation();
    let expected = Quat::from_axis_angle(Vec3::X, -FRAC_PI_2);
    assert_vec_close(spine_rot * Vec3::Y, expected * Vec3::Y);
    assert_vec_close(spine_rot * Vec3::Z, expected * Vec3::Z);
}

/// Regression for su_vgdc-style armature chains: the source Hips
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
    // Source armature rotates local +Z to world +X; height ratio is 0.5.
    assert_vec_close(hips_local, Vec3::new(0.1, 0.5, 0.0));

    let globals = asset_joint_globals_with_locals(&target, &locals);
    let (_, _, hips_world) = globals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_world, Vec3::new(0.1, 0.5, 0.0));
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

#[test]
#[ignore = "usa dev/3D Models/GLB/Characters/su_vgdc.glb, que no está en todos los entornos"]
fn su_vgdc_run_retargets_with_skin_bind_and_drives_chest() {
    let source_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dev/3D Models/GLB/Characters/su_vgdc.glb");
    let source = model_asset::load_model_asset(&source_path, None).expect("su_vgdc.glb loads");
    let target_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
    let target =
        model_asset::load_model_asset(&target_path, None).expect("player_demo_model.glb loads");

    let source_map = HumanoidMap::resolve_asset(&source);
    assert_eq!(
        source_map.get(HumanoidBone::Chest),
        source
            .joint_names
            .iter()
            .position(|n| n == "mixamorig:Spine2_04"),
        "Spine2_04 must resolve to Chest"
    );
    assert!(can_retarget(&source, &target));
    let target_map = HumanoidMap::resolve_asset(&target);

    let run = source
        .clips
        .iter()
        .find(|clip| clip.name == "Run")
        .expect("Run clip");
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        run,
        &target,
        0.3,
        &mut locals,
    ));
    let globals = asset_joint_globals_with_locals(&target, &locals);

    // Chest is driven by source Spine2 instead of staying in bind pose.
    let chest = target_map.get(HumanoidBone::Chest).expect("target Chest");
    assert!(
        (locals[chest] - target.bind_local[chest])
            .to_cols_array()
            .iter()
            .any(|v| v.abs() > 1e-3),
        "target Chest local must be driven by source Spine2"
    );
    // The player model's rest skeleton is left/right-mirrored relative to
    // su_vgdc (source Left is +X, target Left is -X), so source LeftArm
    // drives target RightUpperArm. Bind comes from the node-rest hierarchy
    // (same space as the animated globals), so Run's offset at frame 0 is
    // a plausible limb delta, not a 90°+ twisted pose.
    let upper = target_map
        .get(HumanoidBone::UpperArmR)
        .expect("target UpperArmR");
    let (_, upper_rot, _) = globals[upper].to_scale_rotation_translation();
    let angle_deg = upper_rot.angle_between(Quat::IDENTITY).to_degrees();
    assert!(
        (5.0..100.0).contains(&angle_deg),
        "target UpperArmR rotation {angle_deg}° should stay in a plausible range"
    );
    // Source RightArm drives target LeftUpperArm under the mirror mapping.
    let upper_left = target_map
        .get(HumanoidBone::UpperArmL)
        .expect("target UpperArmL");
    let (_, upper_left_rot, _) = globals[upper_left].to_scale_rotation_translation();
    let angle_left_deg = upper_left_rot.angle_between(Quat::IDENTITY).to_degrees();
    assert!(
        (10.0..140.0).contains(&angle_left_deg),
        "target UpperArmL rotation {angle_left_deg}° should come from source RightArm"
    );
    // Hips follow source Run crouch relative to the skin bind T-pose.
    let hips = target_map.get(HumanoidBone::Hips).expect("target Hips");
    let (_, _, hips_pos) = globals[hips].to_scale_rotation_translation();
    let (_, _, hips_bind) = target.bind_local[hips].to_scale_rotation_translation();
    assert!(
        hips_pos.y < hips_bind.y - 0.08,
        "target Hips should lower for the run crouch: {} vs bind {}",
        hips_pos.y,
        hips_bind.y
    );
}

#[test]
fn shipped_demo_player_precocido_accepts_retargeted_clip() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Models/player_demo_model.raiasset");
    let loaded =
        crate::engine3d::assets::load::load_raiasset_cpu(&path).expect("demo raiasset loads");
    let target = loaded.anim_asset.expect("demo anim asset");
    let (mut source, _unused) = selected_test_rigs();
    source.clips = vec![selected_test_clip()];

    let effective = effective_clip_by_name(Some(&source), Some("wave"), &target, "wave")
        .expect("sent clip resolves on demo receiver");
    assert!(
        effective.source.is_some(),
        "gate must pass for demo receiver"
    );

    let joint_count = target.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target.bind_local[..joint_count].to_vec();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        0.0,
        &mut locals,
    ));
    // The demo rest skeleton may be L/R-mirrored relative to the synthetic
    // source (facing metadata differs); the animated source LeftArm maps
    // to the mirrored target side (or same side when not mirrored).
    let mirrored = retarget_diagnostics(&source, &target).mirrored;
    let upper_bone = if mirrored {
        HumanoidBone::UpperArmR
    } else {
        HumanoidBone::UpperArmL
    };
    let upper = HumanoidMap::resolve_asset(&target)
        .get(upper_bone)
        .expect("demo mapped upper arm");
    assert_ne!(
        locals[upper], target.bind_local[upper],
        "demo mapped upper arm local must differ from bind"
    );
    let globals = retarget_asset_globals(&target, &locals[..joint_count]);
    let bind_globals = retarget_asset_globals(&target, &target.bind_local[..joint_count]);
    assert_ne!(globals[upper], bind_globals[upper]);
}

#[test]
fn shipped_demo_player_glb_self_retarget_invariant() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Models/player_demo_model.glb");
    let target = crate::engine3d::config_3d::model_asset::load_model_asset(&path, None)
        .expect("demo glb loads");
    assert!(can_retarget(&target, &target), "demo rig self-gate");
    // Synthetic clip authored on the demo rig itself (joint indices from
    // its own humanoid map), like a real sender clip.
    let map = HumanoidMap::resolve_asset(&target);
    let upper = map.get(HumanoidBone::UpperArmL).expect("upper arm");
    let lower = map.get(HumanoidBone::LowerArmL).expect("lower arm");
    let hips = map.get(HumanoidBone::Hips).expect("hips");
    let clip = AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(hips, [0.1, 0.05, 0.2]),
            rotation_channel(upper, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(lower, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
        ],
    };
    let own = asset_joint_globals_with_clip(&target, Some(&clip), 0.0);
    let retargeted = asset_joint_globals_with_clip_retargeted(&target, Some(&clip), 0.0, &target);
    assert_matrices_close(&retargeted, &own);
    let bind_globals = asset_joint_globals_with_clip(&target, None, 0.0);
    assert_ne!(
        retargeted[upper], bind_globals[upper],
        "retargeted globals must differ from bind at UpperArmL"
    );
}

/// Regression for the "movement attempts but the base pose does not
/// change" report: a sender GLB whose rotation accessors are quantized
/// (I16 normalized, as meshoptimizer-style exporters emit) must keep its
/// rotation channels through parsing. Dropping them left a clip with
/// only the Hips translation channel: root motion still moved the
/// entity while every limb stayed exactly in bind pose.
#[test]
fn quantized_rotation_clip_retargets_instead_of_staying_in_bind_pose() {
    use crate::engine3d::config_3d::model_asset;
    // Minimal GLB: node 0 = Hips (F32 translation channel), node 1 =
    // LeftArm (I16-normalized rotation channel, identity -> RotX90).
    let mut bin: Vec<u8> = Vec::new();
    for t in [0.0f32, 1.0] {
        bin.extend_from_slice(&t.to_le_bytes());
    }
    for v in [[0.0f32, 1.0, 0.0], [0.5, 1.0, 0.0]] {
        for c in v {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    const HALF: i16 = 23170; // sqrt(2)/2 * 32767
    for q in [[0i16, 0, 0, 32767], [HALF, 0, 0, HALF]] {
        for c in q {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let json = format!(
        r#"{{"asset":{{"version":"2"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"name":"mixamorig:Hips","children":[1]}},{{"name":"mixamorig:LeftArm"}}],"buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":8}},{{"buffer":0,"byteOffset":8,"byteLength":24}},{{"buffer":0,"byteOffset":32,"byteLength":16}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":2,"type":"SCALAR","min":[0.0],"max":[1.0]}},{{"bufferView":1,"componentType":5126,"count":2,"type":"VEC3"}},{{"bufferView":2,"componentType":5122,"count":2,"type":"VEC4","normalized":true}}],"animations":[{{"name":"wave","channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}},{{"sampler":1,"target":{{"node":1,"path":"rotation"}}}}],"samplers":[{{"input":0,"output":1}},{{"input":0,"output":2}}]}}]}}"#,
        bin.len()
    );
    let json_padded = json.len().div_ceil(4) * 4;
    let bin_padded = bin.len().div_ceil(4) * 4;
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(b"glTF");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&((12 + 8 + json_padded + 8 + bin_padded) as u32).to_le_bytes());
    bytes.extend_from_slice(&(json_padded as u32).to_le_bytes());
    bytes.extend_from_slice(b"JSON");
    bytes.extend_from_slice(json.as_bytes());
    bytes.resize(bytes.len() + (json_padded - json.len()), b' ');
    bytes.extend_from_slice(&(bin_padded as u32).to_le_bytes());
    bytes.extend_from_slice(b"BIN\0");
    bytes.extend_from_slice(&bin);
    bytes.resize(bytes.len() + (bin_padded - bin.len()), 0);
    let path = std::env::temp_dir().join(format!(
        "rai_quantized_rot_{}_{}.glb",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::write(&path, &bytes).expect("write quantized glb");
    let file = model_asset::import_gltf_uncached(&path).expect("import quantized glb");
    let anim = file.doc.animations().next().expect("one animation");
    let node_to_joint: HashMap<usize, usize> = [(0, HIPS), (1, UPPER_ARM_L)].into_iter().collect();
    let clip = model_asset::parse_gltf_animation(&anim, &file.buffers, &node_to_joint)
        .expect("clip parses");
    let _ = std::fs::remove_file(&path);

    let rotation = clip
        .channels
        .iter()
        .find(|c| matches!(c.property, AnimProperty::Rotation) && c.joint_index == UPPER_ARM_L)
        .expect("quantized rotation channel must survive parsing");
    let last = rotation.keyframes.last().expect("rotation keys");
    let rot = last.rotation.expect("rotation values");
    assert!((rot[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
    assert!(rot[1].abs() < 1e-3 && rot[2].abs() < 1e-3);
    assert!((rot[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);

    // Full retarget chain at t=1 (RotX90 keyframe): the pose must leave
    // bind at UpperArmL, not only move Hips/root.
    let (mut source, target) = selected_test_rigs();
    source.clips = vec![clip];
    let effective = effective_clip_by_name(Some(&source), Some("wave"), &target, "wave")
        .expect("sent clip resolves");
    assert!(effective.source.is_some());
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        1.0,
        &mut locals,
    ));
    assert_ne!(
        locals[UPPER_ARM_L], target.bind_local[UPPER_ARM_L],
        "retargeted UpperArmL must differ from bind under the quantized clip"
    );
    let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
    let (_, _, hips_bind) = target.bind_local[HIPS].to_scale_rotation_translation();
    assert!(
        (hips_translation - hips_bind).length() > 0.1,
        "root translation must survive too: {hips_translation:?} vs bind {hips_bind:?}"
    );
}

#[test]
fn retarget_aligns_bind_frame_for_rotated_target_armature() {
    for angle in [FRAC_PI_2, -FRAC_PI_2, PI] {
        let bind = rig_bind_local();
        let source = gltf_scene_rig(
            &source_names(),
            bind.clone(),
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );
        let mut plain_target = gltf_scene_rig(
            &target_names(),
            bind.clone(),
            Mat4::IDENTITY,
            Mat4::IDENTITY,
        );
        plain_target.facing_forward_xz = glam::Vec2::X;
        let mut rotated_target = gltf_scene_rig(
            &target_names(),
            bind.clone(),
            Mat4::from_rotation_y(angle),
            Mat4::IDENTITY,
        );
        // Mesh facing metadata rotates with the armature node.
        rotated_target.facing_forward_xz = glam::Vec2::new(angle.cos(), -angle.sin());

        let clip = AnimationClip {
            name: "wave".to_string(),
            duration_s: 1.0,
            fps: 30.0,
            channels: vec![
                translation_channel(HIPS, [0.2, 1.1, -0.3]),
                rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            ],
        };

        let plain =
            asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &plain_target);
        let rotated =
            asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &rotated_target);
        let armature = Mat4::from_rotation_y(angle);
        let expected: Vec<Mat4> = plain.iter().map(|global| armature * *global).collect();
        assert_matrices_close(&rotated, &expected);
        let diag = retarget_diagnostics(&source, &rotated_target);
        assert!(
            (diag.alignment.angle_between(Quat::from_rotation_y(angle))).abs() < 1e-4,
            "angle {angle}: alignment {:?}",
            diag.alignment
        );
    }
}
