use super::support::*;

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
