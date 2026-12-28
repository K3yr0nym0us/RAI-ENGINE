use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

#[test]
fn retarget_identity_same_rig_matches_original_animation() {
    let mut bind = vec![Mat4::IDENTITY; JOINTS];
    bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.25, 0.0, 0.0),
    );
    bind[LOWER_LEG_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::X, PI / 6.0),
        Vec3::new(0.0, -0.4, 0.0),
    );
    let asset = test_asset(&source_names(), bind.clone());
    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.1, 1.02, 0.05]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(LOWER_LEG_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
        ],
    };

    let mut expected = bind.clone();
    apply_clip_to_locals(&clip, 0.0, &mut expected);
    let mut actual = bind;
    assert!(apply_clip_to_locals_retargeted(
        &asset,
        &clip,
        &asset,
        0.0,
        &mut actual
    ));
    assert_matrices_close(&actual, &expected);

    let globals = asset_joint_globals_with_clip(&asset, Some(&clip), 0.0);
    let retargeted = asset_joint_globals_with_clip_retargeted(&asset, Some(&clip), 0.0, &asset);
    assert_matrices_close(&retargeted, &globals);
}

#[test]
fn retarget_compensates_bind_rotation_and_scales_hips_by_height() {
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    source_bind[LOWER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Y, FRAC_PI_2),
        Vec3::new(0.3, 0.0, 0.0),
    );
    let source = test_asset(&source_names(), source_bind);

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
    target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.15, 0.0, 0.0),
    );
    target_bind[LOWER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        Vec3::new(0.2, 0.0, 0.0),
    );
    let target = test_asset(&target_names(), target_bind.clone());

    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.2, 1.1, -0.4]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            // Animation equals the source bind pose for this bone.
            rotation_channel(LOWER_ARM_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_2)),
        ],
    };

    let mut locals = target_bind;
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals
    ));

    // UpperArmL (flat rig, world == local): the source bone underwent
    // the world rotation RotX90 from its identity bind, so the
    // world-space delta premultiplies RotX90 onto the target bind
    // RotZ90: RotX90 * RotZ90 (X->Z, Y->-X, Z->-Y). A naive copy would
    // keep X->X; the old local-frame delta would give RotZ90 * RotX90.
    let (_, upper_rot, upper_translation) = locals[UPPER_ARM_L].to_scale_rotation_translation();
    assert_vec_close(upper_rot * Vec3::X, Vec3::Z);
    assert_vec_close(upper_rot * Vec3::Y, -Vec3::X);
    assert_vec_close(upper_rot * Vec3::Z, -Vec3::Y);
    // Non-Hips bones keep the target bind translation.
    assert_vec_close(upper_translation, Vec3::new(0.15, 0.0, 0.0));

    // LowerArmL animated exactly at source bind -> target bind pose.
    let (_, lower_rot, _) = locals[LOWER_ARM_L].to_scale_rotation_translation();
    assert_vec_close(lower_rot * Vec3::Y, Vec3::Z);
    assert_vec_close(lower_rot * Vec3::Z, -Vec3::Y);

    // Hips: target bind + (anim - source bind) * (0.9 / 1.8).
    let (_, _, hips_translation) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_translation, Vec3::new(0.1, 0.55, -0.2));
}

#[test]
fn retarget_without_humanoid_map_falls_back_to_legacy_behavior() {
    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[UPPER_ARM_L] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.15, 0.0, 0.0),
    );
    let target = test_asset(&target_names(), target_bind.clone());
    let generic_names: Vec<String> = (0..JOINTS).map(|i| format!("bone{i:02}")).collect();
    let generic_name_refs: Vec<&str> = generic_names.iter().map(String::as_str).collect();
    let source = test_asset(&generic_name_refs, vec![Mat4::IDENTITY; JOINTS]);

    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };

    let mut expected = target_bind.clone();
    apply_clip_to_locals(&clip, 0.0, &mut expected);
    let mut actual = target_bind;
    assert!(!apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut actual
    ));
    assert_matrices_close(&actual, &expected);
}

#[test]
fn retarget_bind_pose_from_ibm_uses_inverse_bind_bind_pose() {
    // IBM rigs carry TRS ≈ identity in bind_local; the true bind pose
    // lives in the inverse bind matrices. Retarget derives both rigs'
    // bind globals from IBM and transfers the world delta.
    let source_bind_global = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Z, FRAC_PI_2),
        Vec3::new(0.25, 0.0, 0.0),
    );
    let mut source = test_asset(&source_names(), vec![Mat4::IDENTITY; JOINTS]);
    source.bind_pose_from_ibm = true;
    source.inverse_bind[UPPER_ARM_L] = source_bind_global.inverse().to_cols_array_2d();

    let mut target = test_asset(&target_names(), vec![Mat4::IDENTITY; JOINTS]);
    target.bind_pose_from_ibm = true;
    assert!(can_retarget(&source, &target));
    assert_eq!(
        retarget_diagnostics(&source, &target).rejection_reason,
        None
    );

    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };

    let mut actual = vec![Mat4::IDENTITY; JOINTS];
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut actual
    ));
    // Source animated global = bind * local (IBM formula); its world
    // delta is `RotZ90 * RotX90 * RotZ90^-1`; target bind is identity.
    let expected_rot = Quat::from_axis_angle(Vec3::Z, FRAC_PI_2)
        * Quat::from_axis_angle(Vec3::X, FRAC_PI_2)
        * Quat::from_axis_angle(Vec3::Z, -FRAC_PI_2);
    let globals = retarget_asset_globals(&target, &actual);
    let (_, got_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
    assert_vec_close(got_rot * Vec3::X, expected_rot * Vec3::X);
    assert_vec_close(got_rot * Vec3::Z, expected_rot * Vec3::Z);
    assert_ne!(actual[UPPER_ARM_L], Mat4::IDENTITY);
}

#[test]
fn retarget_world_delta_compensates_parent_bind_in_hierarchy() {
    // Chain Hips -> Spine -> UpperArmL (real joint_parents, not flat).
    // The rigs differ ONLY in the parent (Spine) bind rotation: source
    // Spine binds RotX90, target Spine binds identity; UpperArm binds
    // identity on both. The clip keeps Spine at its source bind and
    // rotates UpperArm locally by RotY90.
    //
    // Source UpperArm world goes from RotX90 (bind) to RotX90*RotY90
    // (anim): the world-frame delta it underwent is
    // RotX90*RotY90*RotX-90 = RotZ90 (conjugation moves the Y axis to
    // Z). Premultiplying that delta onto the target bind world
    // (identity) must give RotZ90 in world: X -> Y.
    //
    // The old per-bone local delta gave UpperArm local
    // identity*identity*RotY90 and, with the target Spine at identity,
    // world RotY90 (X -> X): the parent bind mismatch leaked into the
    // child. This test is red under the local method and green under
    // the world-space delta.
    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[SPINE] = Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        Vec3::new(0.0, 0.2, 0.0),
    );
    source_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    let mut source = test_asset(&source_names(), source_bind);
    source.joint_parents[SPINE] = Some(HIPS);
    source.joint_parents[UPPER_ARM_L] = Some(SPINE);

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[SPINE] = Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    target_bind[UPPER_ARM_L] = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
    let mut target = test_asset(&target_names(), target_bind.clone());
    target.joint_parents[SPINE] = Some(HIPS);
    target.joint_parents[UPPER_ARM_L] = Some(SPINE);

    let clip = AnimationClip {
        id: "wave".to_string(),
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::Y, FRAC_PI_2)),
        ],
    };

    let mut locals = target_bind.clone();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals
    ));
    let globals = asset_joint_globals_with_clip_retargeted(&source, Some(&clip), 0.0, &target);
    let (_, global_upper_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
    assert_vec_close(global_upper_rot * Vec3::X, Vec3::Y);
    assert_vec_close(global_upper_rot * Vec3::Y, -Vec3::X);
    assert_vec_close(global_upper_rot * Vec3::Z, Vec3::Z);
    assert!(
        (global_upper_rot * Vec3::X - Vec3::X).length() > 0.5,
        "local delta would keep world X->X (RotY90); world delta must compensate the parent bind"
    );

    // Bind preservation in hierarchy: animation equal to the source
    // bind locals on the same chain yields exactly the target bind
    // world rotations (UpperArm identity).
    let bind_clip = AnimationClip {
        id: "bind".to_string(),
        name: "bind".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            rotation_channel(SPINE, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
            rotation_channel(UPPER_ARM_L, Quat::IDENTITY),
        ],
    };
    let globals = asset_joint_globals_with_clip_retargeted(&source, Some(&bind_clip), 0.0, &target);
    let (_, global_bind_rot, _) = globals[UPPER_ARM_L].to_scale_rotation_translation();
    assert_vec_close(global_bind_rot * Vec3::X, Vec3::X);
    assert_vec_close(global_bind_rot * Vec3::Y, Vec3::Y);
}

#[test]
fn retarget_selected_without_source_asset_matches_legacy_exactly() {
    let (_source, target) = selected_test_rigs();
    let clip = selected_test_clip();
    let binding = test_binding(None);

    let mut expected_locals = target.bind_local.clone();
    apply_clip_to_locals(&clip, 0.0, &mut expected_locals);
    let mut selected_locals = target.bind_local.clone();
    assert!(!apply_clip_to_locals_selected(
        binding.primary_source_asset(),
        &clip,
        &target,
        0.0,
        &mut selected_locals,
    ));
    assert_eq!(selected_locals, expected_locals);

    assert_eq!(
        asset_joint_globals_with_clip_selected(
            binding.primary_source_asset(),
            Some(&clip),
            0.0,
            &target,
        ),
        asset_joint_globals_with_clip(&target, Some(&clip), 0.0)
    );
}

#[test]
fn fill_joint_palette_matches_direct_matrix_math() {
    use glam::Vec3;

    let identity = Mat4::IDENTITY.to_cols_array_2d();
    let mut palette = vec![identity; 4];
    let global = [
        Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
        Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0)),
    ];
    let inverse_bind = [
        Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)).to_cols_array_2d(),
        identity,
    ];
    let norm = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0));
    let inv_norm = norm.inverse();

    // glTF branch (identity inv_mesh): tail past the joints stays untouched.
    fill_joint_palette(
        &mut palette,
        &global,
        &inverse_bind,
        norm,
        inv_norm,
        Mat4::IDENTITY,
        true,
    );
    for (ji, g) in global.iter().enumerate() {
        let expected =
            (norm * *g * Mat4::from_cols_array_2d(&inverse_bind[ji]) * inv_norm).to_cols_array_2d();
        assert_eq!(palette[ji], expected);
    }
    assert_eq!(palette[2], identity);
    assert_eq!(palette[3], identity);
    // El retorno es el `n` escrito: cota del prefijo que sube el batch.
    assert_eq!(
        fill_joint_palette(
            &mut palette,
            &global,
            &inverse_bind,
            norm,
            inv_norm,
            Mat4::IDENTITY,
            true,
        ),
        2
    );

    // Non-glTF branch inserts inv_mesh before inv_norm.
    let inv_mesh = Mat4::from_translation(Vec3::new(-1.0, 0.0, 0.0));
    fill_joint_palette(
        &mut palette,
        &global,
        &inverse_bind,
        norm,
        inv_norm,
        inv_mesh,
        false,
    );
    for (ji, g) in global.iter().enumerate() {
        let expected =
            (norm * *g * Mat4::from_cols_array_2d(&inverse_bind[ji]) * inv_mesh * inv_norm)
                .to_cols_array_2d();
        assert_eq!(palette[ji], expected);
    }
}

#[test]
fn authored_joint_count_covers_every_referenced_joint() {
    let vertex = |joint: u32| SkinnedVertex {
        position: [0.0; 3],
        normal: [0.0; 3],
        uv: [0.0; 2],
        tangent: [0.0; 4],
        joints: [joint, 0, 0, 0],
        weights: [1.0, 0.0, 0.0, 0.0],
    };
    assert_eq!(authored_joint_count(&[]), 0);
    assert_eq!(authored_joint_count(&[vertex(0)]), 1);
    assert_eq!(authored_joint_count(&[vertex(3), vertex(41)]), 42);
    assert_eq!(
        authored_joint_count(&[vertex(u32::MAX)]),
        MAX_JOINTS,
        "cap at the palette capacity"
    );
}

#[test]
fn clamp_palette_slice_never_exceeds_the_backing() {
    let palette = [[[0.0f32; 4]; 4]; 4];
    assert_eq!(clamp_palette_slice(&palette, 0).len(), 0);
    assert_eq!(clamp_palette_slice(&palette, 2).len(), 2);
    assert_eq!(clamp_palette_slice(&palette, usize::MAX).len(), 4);
    assert!(std::ptr::eq(
        clamp_palette_slice(&palette, 2).as_ptr(),
        palette.as_ptr()
    ));
}

#[test]
fn retarget_binding_with_source_asset_matches_retargeted_directly() {
    let (source, target) = selected_test_rigs();
    let clip = selected_test_clip();
    let binding = test_binding(Some(Arc::new(source)));
    let source = binding.primary_source_asset().expect("source asset");

    let mut expected_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        source,
        &clip,
        &target,
        0.0,
        &mut expected_locals,
    ));
    let mut selected_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        binding.primary_source_asset(),
        &clip,
        &target,
        0.0,
        &mut selected_locals,
    ));
    assert_matrices_close(&selected_locals, &expected_locals);

    let selected = asset_joint_globals_with_clip_selected(Some(source), Some(&clip), 0.0, &target);
    let retargeted = asset_joint_globals_with_clip_retargeted(source, Some(&clip), 0.0, &target);
    assert_matrices_close(&selected, &retargeted);

    let legacy = asset_joint_globals_with_clip(&target, Some(&clip), 0.0);
    assert!(
        selected.iter().zip(&legacy).any(|(a, b)| a != b),
        "retargeted pose must differ from the legacy naive copy for these rigs"
    );
}

#[test]
fn retarget_selected_with_incomplete_source_map_falls_back_to_legacy() {
    // Partial maps are intentional per `REQUIRED_FOR_RETARGET` (humanoid.rs):
    // optional bones absent on a side stay in bind pose; here a required bone is missing.
    let (_source, target) = selected_test_rigs();
    let clip = selected_test_clip();
    let generic_names: Vec<String> = (0..JOINTS).map(|i| format!("bone{i:02}")).collect();
    let generic_name_refs: Vec<&str> = generic_names.iter().map(String::as_str).collect();
    let incomplete = test_asset(&generic_name_refs, vec![Mat4::IDENTITY; JOINTS]);
    let binding = test_binding(Some(Arc::new(incomplete)));

    let mut expected_locals = target.bind_local.clone();
    apply_clip_to_locals(&clip, 0.0, &mut expected_locals);
    let mut selected_locals = target.bind_local.clone();
    assert!(!apply_clip_to_locals_selected(
        binding.primary_source_asset(),
        &clip,
        &target,
        0.0,
        &mut selected_locals,
    ));
    assert_eq!(selected_locals, expected_locals);
    assert_eq!(
        asset_joint_globals_with_clip_selected(
            binding.primary_source_asset(),
            Some(&clip),
            0.0,
            &target,
        ),
        asset_joint_globals_with_clip(&target, Some(&clip), 0.0)
    );

    // An IBM-bind source now retargets using the IBM bind pose.
    let mut ibm_source = test_asset(&source_names(), vec![Mat4::IDENTITY; JOINTS]);
    ibm_source.bind_pose_from_ibm = true;
    let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
    let mut ibm_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        ibm_binding.primary_source_asset(),
        &clip,
        &target,
        0.0,
        &mut ibm_locals,
    ));
    assert_ne!(ibm_locals, expected_locals);
}

#[test]
fn phase3b_without_source_selection_and_root_match_legacy_exactly() {
    let (_source, mut target) = selected_test_rigs();
    target.clips = vec![selected_test_clip()];
    let target_clip = &target.clips[0];
    let binding = test_binding(None);

    let effective = effective_clip(binding.primary_source_asset(), None, &target, target_clip);
    assert!(effective.source.is_none());
    assert!(std::ptr::eq(effective.clip, target_clip));

    let mut expected_locals = target.bind_local.clone();
    apply_clip_to_locals(target_clip, 0.0, &mut expected_locals);
    let mut selected_locals = target.bind_local.clone();
    assert!(!apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        0.0,
        &mut selected_locals,
    ));
    assert_eq!(selected_locals, expected_locals);
    assert_eq!(
        asset_joint_globals_with_clip_selected(
            effective.source,
            Some(effective.clip),
            0.0,
            &target,
        ),
        asset_joint_globals_with_clip(&target, Some(target_clip), 0.0)
    );

    let mut legacy_locked = expected_locals.clone();
    if let Some(root) = root_joint_index(&target, target_clip) {
        lock_root_planar_translation(&mut legacy_locked, &target, root);
    }
    let mut selected_locked = selected_locals.clone();
    lock_root_planar_translation_selected(&mut selected_locked, &target, &effective);
    assert_eq!(selected_locked, legacy_locked);

    assert_eq!(
        root_motion_delta_selected(None, None, &target, target_clip, 0.0, 0.5),
        root_motion_delta(&target, target_clip, 0.0, 0.5)
    );
}
