use super::*;
use crate::engine3d::config_3d::model_asset::AnimChannel;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

#[test]
fn active_model_clip_drives_pose_and_finish_returns_to_bind() {
    let (mut source, target) = selected_test_rigs();
    let key = |time: f32, rotation: Quat| AnimKeyframe {
        time,
        translation: None,
        rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
        scale: None,
    };
    // Like many authored clips (e.g. "Walking"), its first frame is the
    // bind/T-pose; only advancing time moves the pose away from it.
    let clip = AnimationClip {
        name: "walk".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![AnimChannel {
            joint_index: UPPER_ARM_L,
            property: AnimProperty::Rotation,
            keyframes: vec![
                key(0.0, Quat::IDENTITY),
                key(1.0, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            ],
        }],
    };
    source.clips = vec![clip];
    let source = Arc::new(source);
    let binding = test_binding(Some(Arc::clone(&source)));
    let bind = asset_joint_globals_with_clip(&target, None, 0.0);

    let pose_at_start = asset_joint_globals_with_clip_selected(
        binding.primary_source_asset(),
        Some(&source.clips[0]),
        0.0,
        &target,
    );
    assert_matrices_close(&pose_at_start, &bind);

    let mut active = ActiveModelClip {
        clip_name: "walk".to_string(),
        time_s: 0.0,
        loop_: false,
        playing: true,
        finished: false,
        blend_from: None,
    };
    // A script calling play_animation("walk") every tick must not restart
    // the clip at t=0 while it is already playing.
    assert!(model_clip_play_is_noop(Some(&active), "walk"));
    assert!(!model_clip_play_is_noop(Some(&active), "other"));
    assert!(!model_clip_play_is_noop(None, "walk"));

    let (mid_time, finished) =
        advance_model_clip_time(active.time_s, 0.5, source.clips[0].duration_s, active.loop_);
    assert!(!finished);
    active.time_s = mid_time;
    let pose_mid = asset_joint_globals_with_clip_selected(
        binding.primary_source_asset(),
        Some(&source.clips[0]),
        active.time_s,
        &target,
    );
    assert!(
        pose_mid[UPPER_ARM_L] != bind[UPPER_ARM_L],
        "the active clip must control the pose once time advances"
    );

    let (end_time, finished) =
        advance_model_clip_time(active.time_s, 0.5, source.clips[0].duration_s, active.loop_);
    assert!(finished && (end_time - 1.0).abs() < 1e-6);
    active.time_s = end_time;
    active.playing = false;
    active.finished = true;
    assert!(!active.is_playing());
    assert!(!model_clip_play_is_noop(Some(&active), "walk"));

    // Once finished, update_skinned_animations falls back to the bind pose
    // (clip None) instead of keeping the last animated pose.
    let restored =
        asset_joint_globals_with_clip_selected(binding.primary_source_asset(), None, 0.0, &target);
    assert_matrices_close(&restored, &bind);
}

#[test]
fn retarget_mirror_detection_falls_back_without_toes() {
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
    source_bind[UPPER_ARM_R] = Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
    let mut source = simple_rig(&source_names(), source_bind);
    source.facing_forward_xz = glam::Vec2::new(0.0, 1.0);

    let mut target_bind = source.bind_local.clone();
    target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
    target_bind[UPPER_ARM_R] = Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
    let mut target = simple_rig(&target_names(), target_bind.clone());
    target.facing_forward_xz = glam::Vec2::new(0.0, 1.0);
    assert!(source_map_has_no_toes(&source));
    assert!(retarget_diagnostics(&source, &target).mirrored);

    let clip = AnimationClip {
        name: "raise".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::Z, FRAC_PI_4),
        )],
    };
    let mut locals = target_bind;
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals
    ));
    // Source Left drives target Right under mirrored mapping.
    assert_eq!(locals[UPPER_ARM_L], target.bind_local[UPPER_ARM_L]);
    assert_ne!(locals[UPPER_ARM_R], target.bind_local[UPPER_ARM_R]);
}

#[test]
fn root_lock_is_world_space_on_rotated_x90_armature() {
    let mut bind = vec![Mat4::IDENTITY; JOINTS];
    bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.3, 0.0));
    let target = gltf_scene_rig(
        &target_names(),
        bind.clone(),
        Mat4::from_rotation_x(-FRAC_PI_2),
        Mat4::IDENTITY,
    );
    let bind_globals = asset_joint_globals_with_locals(&target, &bind);
    let bind_world = bind_globals[HIPS].transform_point3(Vec3::ZERO);

    let mut locals = bind.clone();
    locals[HIPS] = Mat4::from_translation(Vec3::new(0.4, 0.9, -0.3));
    let before_globals = asset_joint_globals_with_locals(&target, &locals);
    let before_world = before_globals[HIPS].transform_point3(Vec3::ZERO);
    lock_root_planar_translation(&mut locals, &target, HIPS);
    let after_globals = asset_joint_globals_with_locals(&target, &locals);
    let after_world = after_globals[HIPS].transform_point3(Vec3::ZERO);
    assert!(
        (after_world.x - bind_world.x).abs() < 1e-5,
        "{after_world:?} vs {:?}",
        bind_world
    );
    assert!(
        (after_world.z - bind_world.z).abs() < 1e-5,
        "{after_world:?} vs {:?}",
        bind_world
    );
    assert!(
        (after_world.y - before_world.y).abs() < 1e-5,
        "{after_world:?} vs {before_world:?}"
    );
}

#[test]
fn relaxed_gate_retargets_rig_without_spine_or_feet() {
    let names = [
        "Hips",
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
    ];
    let mut bind = vec![Mat4::IDENTITY; names.len()];
    bind[0] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    bind[2] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    let source = simple_rig(&names, bind.clone());
    let target = simple_rig(&names, bind.clone());
    assert!(can_retarget(&source, &target));
    assert_eq!(
        retarget_diagnostics(&source, &target).rejection_reason,
        None
    );
    let clip = AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            1,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };
    let mut locals = bind.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals
    ));
    assert_ne!(locals[1], bind[1], "Chest covers torso without Spine");
}

#[test]
fn retarget_plan_cache_reuses_identical_plan_and_results() {
    let (source, target) = selected_test_rigs();
    let clip = selected_test_clip();
    let plan_a = cached_retarget_plan(&source, &target, JOINTS);
    let plan_b = cached_retarget_plan(&source, &target, JOINTS);
    assert!(Arc::ptr_eq(&plan_a, &plan_b));
    let mut first = target.bind_local.clone();
    let mut second = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source, &clip, &target, 0.25, &mut first
    ));
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.25,
        &mut second
    ));
    assert_eq!(first, second);
}

#[test]
fn keyframe_binary_search_matches_linear_scan() {
    let keys: Vec<AnimKeyframe> = [0.0, 0.25, 0.5, 1.0]
        .iter()
        .map(|&time| AnimKeyframe {
            time,
            translation: Some([time, time * 2.0, -time]),
            rotation: None,
            scale: None,
        })
        .collect();
    for t in [-0.1, 0.0, 0.1, 0.25, 0.4, 0.5, 0.75, 1.0, 1.5] {
        let sample = sample_translation(&keys, t).expect("sampled");
        let clamped = t.clamp(0.0, 1.0);
        assert_vec_close(sample, Vec3::new(clamped, clamped * 2.0, -clamped));
    }
}

#[test]
fn relative_height_ratio_is_origin_shift_invariant() {
    let make_source = |shift: f32| {
        let bind = rig_bind_local();
        let mut asset = simple_rig(&source_names(), bind);
        asset.joint_prefix_world = vec![Mat4::from_translation(Vec3::new(0.0, shift, 0.0)); JOINTS];
        asset
    };
    let (_, target) = selected_test_rigs();
    let clip = AnimationClip {
        name: "run".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            HIPS,
            [0.0, 1.0, 0.0],
            [0.2, 1.1, 0.0],
        )],
    };
    let source_plain = make_source(0.0);
    let source_shifted = make_source(50.0);
    assert!(
        (retarget_diagnostics(&source_plain, &target).height_ratio
            - retarget_diagnostics(&source_shifted, &target).height_ratio)
            .abs()
            < 1e-5
    );
    let mut plain_locals = target.bind_local.clone();
    let mut shifted_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source_plain,
        &clip,
        &target,
        0.5,
        &mut plain_locals
    ));
    assert!(apply_clip_to_locals_retargeted(
        &source_shifted,
        &clip,
        &target,
        0.5,
        &mut shifted_locals
    ));
    assert_matrices_close(&plain_locals, &shifted_locals);
}

#[test]
fn retarget_clip_validation_rejects_unknown_clip_without_body_change() {
    let (mut source, _target) = selected_test_rigs();
    source.clips = vec![selected_test_clip()];
    assert_eq!(
        validate_retarget_clip(&source, Some("missing")),
        Err("clip_not_found".to_string())
    );
    assert_eq!(validate_retarget_clip(&source, Some("wave")), Ok(()));
    assert_eq!(validate_retarget_clip(&source, None), Ok(()));
    assert_eq!(validate_retarget_clip(&source, Some("  ")), Ok(()));
}

#[test]
fn unresolved_per_clip_entry_does_not_mask_resolved_model_wide_fallback() {
    let (source, mut target) = selected_test_rigs();
    target.clips = vec![selected_test_clip()];
    let source_asset = Arc::new(source);
    let mut binding = test_binding(Some(Arc::clone(&source_asset)));
    binding.retarget_clips = vec![RetargetClipBinding {
        clip: "wave".to_string(),
        source_model_id: "missing_source".to_string(),
        source_asset: None,
    }];
    let (selected, restriction) = binding.retarget_for_clip("wave");
    assert!(
        selected.is_some(),
        "model-wide fallback must win when per-clip is unresolved"
    );
    assert_eq!(restriction, None);

    let lookup = PoseRetargetLookup::from_binding(&binding);
    let (lookup_source, lookup_restriction) = lookup.for_clip("wave");
    assert!(lookup_source.is_some());
    assert_eq!(lookup_restriction, None);
}

#[test]
fn merged_clip_names_include_source_only_and_metadata_uses_source_timing() {
    let (mut source, mut target) = selected_test_rigs();
    let named = |name: &str, duration_s: f32, fps: f32| AnimationClip {
        name: name.to_string(),
        duration_s,
        fps,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };
    source.clips = vec![
        named("wave", 1.5, 24.0),
        named("run", 2.5, 24.0),
        named("jump", 3.5, 24.0),
    ];
    target.clips = vec![named("run", 4.0, 30.0), named("idle", 5.0, 30.0)];
    let source_asset = Arc::new(source);
    let mut binding = test_binding(None);
    binding.retarget_clips = vec![RetargetClipBinding {
        clip: "wave".to_string(),
        source_model_id: "test_source".to_string(),
        source_asset: Some(Arc::clone(&source_asset)),
    }];
    assert_eq!(
        merged_model_clip_names(&target, &binding),
        vec!["run", "idle", "wave"]
    );
    let target_infos: Vec<ModelClipInfoEvent> = target
        .clips
        .iter()
        .map(|c| ModelClipInfoEvent {
            name: c.name.clone(),
            duration_s: c.duration_s,
            fps: c.fps,
            root_motion: false,
        })
        .collect();
    let merged = merge_retarget_clip_infos(&target_infos, &binding, &target, |_| false);
    let run = merged.iter().find(|c| c.name == "run").expect("run row");
    assert_eq!(run.duration_s, 4.0, "unsent homonym keeps target metadata");
    let merged_wide =
        merge_source_clip_infos(&target_infos, Some(&source_asset), &target, None, |_| false);
    let run_wide = merged_wide
        .iter()
        .find(|c| c.name == "run")
        .expect("run row");
    assert_eq!(run_wide.duration_s, 2.5);
    assert_eq!(run_wide.fps, 24.0);
}

#[test]
fn entity_retarget_remove_transfer_clears_clip_or_all() {
    let mut state = EntityRetarget {
        model_wide: Some("wide".to_string()),
        clips: Vec::new(),
    };
    state.upsert_clip("hero", "wave");
    state.upsert_clip("hero", "jump");
    assert_eq!(
        state.remove_transfer(Some("wave")),
        Some("hero".to_string())
    );
    assert_eq!(state.clips.len(), 1);
    assert_eq!(state.clips[0].clip, "jump");
    assert_eq!(state.remove_transfer(Some("missing")), None);
    assert_eq!(state.remove_transfer(None), Some("hero".to_string()));
    assert!(state.is_empty());
}

#[test]
fn root_motion_delta_sums_across_loop_wrap_and_large_dt() {
    let mut asset = root_motion_tests::test_asset();
    asset.clips = vec![root_motion_tests::translation_clip()];
    let clip = asset.clips[0].clone();
    // clip: translation 0 -> 2 over 1s.
    let (wrap_delta, _) =
        root_motion_delta_over_interval(None, None, &asset, "walk", 0.9, 0.2, 1.0, true)
            .expect("wrap delta");
    assert!((wrap_delta.x - 0.4).abs() < 1e-4, "{wrap_delta:?}");
    let (large_delta, _) =
        root_motion_delta_over_interval(None, None, &asset, "walk", 0.0, 2.2, 1.0, true)
            .expect("large dt delta");
    assert!((large_delta.x - 4.4).abs() < 1e-3, "{large_delta:?}");
    let _ = clip;
}

#[test]
fn noncanonical_root_above_hips_maps_to_hips_and_locks_planar() {
    let mut source_names_ext: Vec<String> = vec!["Root".to_string()];
    source_names_ext.extend(source_names().iter().map(|n| n.to_string()));
    let refs: Vec<&str> = source_names_ext.iter().map(String::as_str).collect();
    let source_joints = refs.len();
    let mut source_bind = vec![Mat4::IDENTITY; source_joints];
    let hips = 1;
    let head = 4;
    source_bind[hips] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[head] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    let mut source = simple_rig(&refs, source_bind);
    source.joint_parents[hips] = Some(0);
    source.clips = vec![AnimationClip {
        name: "run".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            0,
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
        )],
    }];
    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    let target = simple_rig(&target_names(), target_bind.clone());
    let clip = source.clips[0].clone();
    assert_eq!(
        mapped_target_root_joint(&source, &clip, &target),
        Some(HIPS)
    );
    let (delta, _) =
        root_motion_delta_selected_by_name(Some(&source), None, &target, "run", 0.0, 1.0)
            .expect("root motion through mapped Hips");
    assert!((delta.x - 2.0).abs() < 1e-4, "{delta:?}");

    let effective =
        effective_clip_by_name(Some(&source), None, &target, "run").expect("source-only resolves");
    let mut locals = target_bind.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        1.0,
        &mut locals
    ));
    lock_root_planar_translation_selected(&mut locals, &target, &effective);
    let (_, _, hips_t) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_t, Vec3::new(0.0, 1.0, 0.0));
}
