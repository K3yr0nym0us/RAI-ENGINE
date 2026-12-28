use super::support::*;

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
        id: "__ibm_motion".to_string(),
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
        id: "NativeAttached".to_string(),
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
        id: "NativeDropped".to_string(),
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
