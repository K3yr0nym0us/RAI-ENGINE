use super::*;
use crate::engine3d::config_3d::model_asset::AnimChannel;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

#[test]
fn root_rotation_is_stripped_from_pose_and_applied_once_to_entity() {
    let (mut source, mut target) = selected_test_rigs();
    let yaw = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
    let key = |time: f32, rotation: Quat| AnimKeyframe {
        time,
        translation: None,
        rotation: Some([rotation.x, rotation.y, rotation.z, rotation.w]),
        scale: None,
    };
    let clip = AnimationClip {
        name: "turn".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![AnimChannel {
            joint_index: HIPS,
            property: AnimProperty::Rotation,
            keyframes: vec![key(0.0, Quat::IDENTITY), key(1.0, yaw)],
        }],
    };
    source.clips = vec![clip.clone()];
    target.clips = vec![clip.clone()];
    let effective = effective_clip(Some(&source), None, &target, &clip);
    let mut locals_plain = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        1.0,
        &mut locals_plain
    ));
    // Without stripping, the Hips world rotation includes the yaw.
    let plain_globals = retarget_asset_globals(&target, &locals_plain);
    let (_, plain_rot, _) = plain_globals[HIPS].to_scale_rotation_translation();
    assert!(plain_rot.angle_between(yaw) < 1e-3);

    let mut locals_stripped = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected_with_options(
        effective.source,
        effective.clip,
        &target,
        1.0,
        &mut locals_stripped,
        true
    ));
    let stripped_globals = retarget_asset_globals(&target, &locals_stripped);
    let (_, stripped_rot, _) = stripped_globals[HIPS].to_scale_rotation_translation();
    assert!(
        stripped_rot.angle_between(Quat::IDENTITY) < 1e-3,
        "root yaw must be removed from the pose: {stripped_rot:?}"
    );
    // Legacy (target-owned) clip path strips the yaw the same way.
    let mut locals_legacy = target.bind_local.clone();
    assert!(!apply_clip_to_locals_selected_with_options(
        None,
        &clip,
        &target,
        1.0,
        &mut locals_legacy,
        true,
    ));
    let legacy_globals = retarget_asset_globals(&target, &locals_legacy);
    let (_, legacy_rot, _) = legacy_globals[HIPS].to_scale_rotation_translation();
    assert!(legacy_rot.angle_between(Quat::IDENTITY) < 1e-3);

    let (delta, rotation) =
        root_motion_delta_selected_by_name(Some(&source), None, &target, "turn", 0.0, 1.0)
            .expect("root delta");
    assert!(delta.length() < 1e-4);
    let extracted = extract_yaw_quat(rotation);
    assert!(extracted.angle_between(yaw) < 1e-3);

    let mut transform = Transform {
        position: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_axis_angle(Vec3::Y, PI / 6.0),
        scale: Vec3::ONE,
    };
    let start_rot = transform.rotation;
    apply_root_motion_to_transform(&mut transform, Vec3::new(1.0, 0.0, 0.0), rotation);
    let expected_rot = (start_rot * extracted).normalize();
    assert!(transform.rotation.angle_between(expected_rot) < 1e-4);
    let expected_pos = Vec3::new(1.0, 2.0, 3.0) + start_rot * Vec3::X;
    assert_vec_close(transform.position, expected_pos);
}

#[test]
fn blending_interpolates_rotation_with_slerp_and_translation_with_lerp() {
    let from = vec![Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0))];
    let to = vec![Mat4::from_rotation_translation(
        Quat::from_axis_angle(Vec3::Y, FRAC_PI_2),
        Vec3::new(2.0, 0.0, 0.0),
    )];
    let mid = blend_local_poses(&from, &to, 0.5);
    let (_, rot, trans) = mid[0].to_scale_rotation_translation();
    let expected_rot = Quat::from_axis_angle(Vec3::Y, FRAC_PI_4);
    assert!(rot.angle_between(expected_rot) < 1e-4, "{rot:?}");
    assert_vec_close(trans, Vec3::new(1.0, 0.0, 0.0));

    let mut active = ActiveModelClip {
        clip_name: "run".to_string(),
        time_s: 0.0,
        loop_: true,
        playing: true,
        finished: false,
        blend_from: Some(ClipBlendState {
            clip_name: "walk".to_string(),
            time_s: 0.2,
            loop_: true,
            elapsed_s: 0.1,
            duration_s: 0.2,
        }),
    };
    assert!(active.blending());
    assert!((active.blend_weight() - 0.5).abs() < 1e-5);
    assert!(model_clip_play_is_noop(Some(&active), "run"));
    active.blend_from = None;
    assert!(!active.blending());
    assert!((active.blend_weight() - 1.0).abs() < 1e-5);
}

#[test]
fn spine1_and_fingers_retarget_onto_demo_player() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Models/player_demo_model.raiasset");
    let loaded =
        crate::engine3d::assets::load::load_raiasset_cpu(&path).expect("demo raiasset loads");
    let target = loaded.anim_asset.expect("demo anim asset");
    let target_map = HumanoidMap::resolve_asset(&target);
    assert!(target_map.get(HumanoidBone::Spine1).is_some());
    assert!(target_map.get(HumanoidBone::Index1L).is_some());
    assert!(target_map.get(HumanoidBone::Pinky3R).is_some());

    let canonical_names: Vec<String> = HumanoidBone::ALL
        .iter()
        .map(|bone| bone.as_str().to_string())
        .collect();
    let refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
    let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
    let bone_index = |bone: HumanoidBone| -> usize {
        canonical_names
            .iter()
            .position(|name| name == bone.as_str())
            .expect("canonical bone")
    };
    source_bind[bone_index(HumanoidBone::Hips)] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[bone_index(HumanoidBone::Head)] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[bone_index(HumanoidBone::Spine1)] =
        Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
    let source = simple_rig(&refs, source_bind);
    // Mirror-aware: target maps an animated source Left bone to its own
    // right side when the demo skeleton is mirrored.
    let mirrored = retarget_diagnostics(&source, &target).mirrored;
    let target_bone_for = |source_bone: HumanoidBone| {
        if mirrored {
            mirror_humanoid_bone(source_bone)
        } else {
            source_bone
        }
    };
    let spine1_src = bone_index(HumanoidBone::Spine1);
    let thumb_src = bone_index(HumanoidBone::Thumb1L);
    let index_src = bone_index(HumanoidBone::Index2L);
    let pinky_src = bone_index(HumanoidBone::Pinky3R);
    let clip = AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            rotation_channel(spine1_src, Quat::from_axis_angle(Vec3::Z, FRAC_PI_4)),
            rotation_channel(thumb_src, Quat::from_axis_angle(Vec3::X, FRAC_PI_4)),
            rotation_channel(index_src, Quat::from_axis_angle(Vec3::Y, FRAC_PI_4)),
            rotation_channel(pinky_src, Quat::from_axis_angle(Vec3::Z, FRAC_PI_4)),
        ],
    };
    let joint_count = target.joint_parents.len().min(MAX_JOINTS);
    let mut locals = target.bind_local[..joint_count].to_vec();
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        0.0,
        &mut locals
    ));
    let checks = [
        target_bone_for(HumanoidBone::Spine1),
        target_bone_for(HumanoidBone::Thumb1L),
        target_bone_for(HumanoidBone::Index2L),
        target_bone_for(HumanoidBone::Pinky3R),
    ];
    for bone in checks {
        let joint = target_map.get(bone).expect("target bone mapped");
        assert_ne!(
            locals[joint],
            target.bind_local[joint],
            "{} must change relative to bind",
            bone.as_str()
        );
    }
}

#[test]
fn empty_restore_resets_binding_retarget_and_async_loader_reads_animation_asset() {
    let (source, _target) = selected_test_rigs();
    let binary = test_binding(Some(Arc::new(source)));
    let mut binding = binary.clone();
    binding.retarget_clips = vec![RetargetClipBinding {
        clip: "wave".to_string(),
        source_model_id: "test_source".to_string(),
        source_asset: None,
    }];
    assert!(reset_binding_retarget(&mut binding));
    assert!(!binding.has_retarget());
    assert!(!reset_binding_retarget(&mut binding));

    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/Models/player_demo_model.raiasset");
    let loaded = load_retarget_source_asset(&path).expect("demo raiasset anim asset");
    assert!(loaded.joint_names.len() > 10);
    assert!(!loaded.bind_local.is_empty());

    let mut state = EntityRetarget {
        model_wide: Some("wide".to_string()),
        clips: Vec::new(),
    };
    state.upsert_clip("hero", "wave");
    state.upsert_clip("wide", "idle");
    assert_eq!(
        retarget_sources_to_warmup(&state),
        vec!["hero".to_string(), "wide".to_string()]
    );

    // The worker path used by restore reports the asset asynchronously
    // through the channel without touching the engine thread.
    let (tx, rx) = std::sync::mpsc::channel();
    spawn_retarget_source_load(tx, "model_test".to_string(), path)
        .expect("spawn retarget source load")
        .join()
        .expect("worker thread");
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("async source result");
    assert_eq!(result.key, "model_test");
    assert!(result.asset.is_some());
}

#[test]
#[ignore = "data-driven: busca un GLB con bind_pose_from_ibm en dev/3D Models/GLB/Characters"]
fn ibm_bind_glb_retargets_onto_player_if_present() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/3D Models/GLB/Characters");
    let target_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let target = model_asset::load_model_asset(&target_path, None).expect("target glb loads");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("glb") {
            continue;
        }
        let Some(source) = model_asset::load_model_asset(&path, None) else {
            continue;
        };
        if !source.bind_pose_from_ibm {
            continue;
        }
        let diag = retarget_diagnostics(&source, &target);
        if !diag.gate_passed || source.clips.is_empty() {
            continue;
        }
        let clip = &source.clips[0];
        let joint_count = target.joint_parents.len().min(MAX_JOINTS);
        let mut locals = target.bind_local[..joint_count].to_vec();
        assert!(
            apply_clip_to_locals_retargeted(&source, clip, &target, 0.3, &mut locals),
            "IBM GLB {} should retarget",
            path.display()
        );
        assert!(
            locals
                .iter()
                .zip(target.bind_local.iter())
                .any(|(a, b)| a != b),
            "IBM GLB {} should change target pose",
            path.display()
        );
        return;
    }
}

#[test]
#[ignore = "data-driven: recorre dev/3D Models/GLB/Characters/*.glb (no disponible en CI)"]
fn retarget_diagnostics_data_driven_characters() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/3D Models/GLB/Characters");
    let target_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/Models/player_demo_model.glb");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let target = model_asset::load_model_asset(&target_path, None).expect("target glb loads");
    let mut checked = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("glb") {
            continue;
        }
        let Some(asset) = model_asset::load_model_asset(&path, None) else {
            log::warn!("[retarget-diag] no se pudo cargar {}", path.display());
            continue;
        };
        let diag = retarget_diagnostics(&asset, &target);
        checked += 1;
        log::info!(
            "[retarget-diag] {}: gate={} reason={:?} source_resolved={} missing_req={:?} ibm={} mirrored={} ratio={:.3} alignment={:?}",
            path.display(),
            diag.gate_passed,
            diag.rejection_reason,
            diag.source_resolved.len(),
            diag.source_missing_required
                .iter()
                .map(|b| b.as_str())
                .collect::<Vec<_>>(),
            diag.source_bind_pose_from_ibm,
            diag.mirrored,
            diag.height_ratio,
            diag.alignment,
        );
        assert_eq!(diag.gate_passed, diag.rejection_reason.is_none());
        assert_eq!(diag.gate_passed, can_retarget(&asset, &target));
        if diag.gate_passed {
            assert!(diag.source_missing_required.is_empty());
            assert!(diag.target_missing_required.is_empty());
            assert!(diag.mapped_bones > 0);
        }
    }
    assert!(checked > 0, "no GLB characters under {}", dir.display());
}

#[test]
fn root_selection_ignores_limbs_and_props_when_gltf_hierarchy_is_used() {
    let names = ["LeftArm", "Hips", "Gun", "Root"];
    let mut bind = vec![Mat4::IDENTITY; names.len()];
    bind[1] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    let mut asset = test_asset(&names, bind);
    asset.joint_gltf_nodes = (0..names.len()).collect();
    asset.gltf_scene_parents = [
        (0usize, 1usize), // LeftArm -> Hips
        (1, 3),           // Hips -> Root
        (2, 3),           // Gun -> Root
        (3, 100),         // Root -> Armature (non-joint)
    ]
    .into_iter()
    .collect();
    for node in 0..names.len() {
        asset
            .gltf_bind_node_local
            .insert(node, asset.bind_local[node]);
    }
    asset.gltf_bind_node_local.insert(100, Mat4::IDENTITY);

    let all_translation = AnimationClip {
        name: "all".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: (0..names.len())
            .map(|ji| moving_translation_channel(ji, [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]))
            .collect(),
    };
    // Hips always beats arms/hands/props even though every node has TRS.
    assert_eq!(root_joint_index(&asset, &all_translation), Some(1));

    // Without Hips/root channels only limbs + props remain: no root.
    let limbs_and_props = AnimationClip {
        name: "limbs".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            moving_translation_channel(0, [0.0; 3], [1.0, 0.0, 0.0]),
            moving_translation_channel(2, [0.0; 3], [1.0, 0.0, 0.0]),
        ],
    };
    assert_eq!(root_joint_index(&asset, &limbs_and_props), None);

    // A non-canonical Root ancestor of Hips is a valid locomotion root
    // when Hips has no translation channel.
    let root_and_props = AnimationClip {
        name: "root".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            moving_translation_channel(2, [0.0; 3], [1.0, 0.0, 0.0]),
            moving_translation_channel(3, [0.0; 3], [0.5, 0.0, 0.0]),
        ],
    };
    assert_eq!(root_joint_index(&asset, &root_and_props), Some(3));
}

#[test]
fn mirrored_hips_translation_reflects_lateral_axis() {
    let canonical_names: Vec<String> = HumanoidBone::ALL
        .iter()
        .map(|bone| bone.as_str().to_string())
        .collect();
    let name_refs: Vec<&str> = canonical_names.iter().map(String::as_str).collect();
    let bone_index = |bone: HumanoidBone| -> usize {
        canonical_names
            .iter()
            .position(|name| name == bone.as_str())
            .expect("canonical bone name")
    };
    let mut source_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
    source_bind[bone_index(HumanoidBone::Hips)] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[bone_index(HumanoidBone::Head)] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    source_bind[bone_index(HumanoidBone::UpperArmL)] =
        Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
    source_bind[bone_index(HumanoidBone::UpperArmR)] =
        Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
    source_bind[bone_index(HumanoidBone::FootL)] = Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
    source_bind[bone_index(HumanoidBone::FootR)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
    source_bind[bone_index(HumanoidBone::ToesL)] =
        Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
    source_bind[bone_index(HumanoidBone::ToesR)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
    let source = test_asset(&name_refs, source_bind);

    let mut target_bind = vec![Mat4::IDENTITY; HumanoidBone::COUNT];
    target_bind[bone_index(HumanoidBone::Hips)] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    target_bind[bone_index(HumanoidBone::Head)] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    target_bind[bone_index(HumanoidBone::UpperArmL)] =
        Mat4::from_translation(Vec3::new(-0.25, 1.4, 0.0));
    target_bind[bone_index(HumanoidBone::UpperArmR)] =
        Mat4::from_translation(Vec3::new(0.25, 1.4, 0.0));
    target_bind[bone_index(HumanoidBone::FootL)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.0));
    target_bind[bone_index(HumanoidBone::FootR)] = Mat4::from_translation(Vec3::new(0.1, 0.1, 0.0));
    target_bind[bone_index(HumanoidBone::ToesL)] =
        Mat4::from_translation(Vec3::new(-0.1, 0.1, 0.15));
    target_bind[bone_index(HumanoidBone::ToesR)] =
        Mat4::from_translation(Vec3::new(0.1, 0.1, 0.15));
    let target = test_asset(&name_refs, target_bind.clone());

    let source_hips = bone_index(HumanoidBone::Hips);
    let target_hips = source_hips;
    let clip = AnimationClip {
        name: "strafe".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            source_hips,
            [0.0, 1.0, 0.0],
            [0.2, 1.0, 0.0],
        )],
    };
    let diagnostics = retarget_diagnostics(&source, &target);
    assert!(diagnostics.mirrored);
    let mut locals = target_bind;
    assert!(apply_clip_to_locals_retargeted(
        &source,
        &clip,
        &target,
        1.0,
        &mut locals,
    ));
    let globals = asset_joint_globals_with_locals(&target, &locals);
    let (_, _, hips_pos) = globals[target_hips].to_scale_rotation_translation();
    assert_vec_close(hips_pos, Vec3::new(-0.2, 1.0, 0.0));
}

/// Real GLB matrix: su_vgdc, fsb_operator and player_demo_model in every
/// direction. Rest clips must be exact bind (zero static delta) and first
/// clip frames / non-player transitions must stay finite and bounded.
#[test]
fn real_glb_retarget_pairs_are_stable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let paths = [
        ("player", root.join("assets/Models/player_demo_model.glb")),
        ("su", root.join("dev/3D Models/GLB/Characters/su_vgdc.glb")),
        (
            "fsb",
            root.join("dev/3D Models/GLB/Characters/fsb_operator.glb"),
        ),
    ];
    if !paths.iter().all(|(_, p)| p.is_file()) {
        return;
    }
    let assets: Vec<(&str, Arc<ModelAsset>)> = paths
        .iter()
        .map(|(name, path)| {
            let asset = model_asset::load_model_asset(path, None)
                .unwrap_or_else(|| panic!("no carga {}", path.display()));
            (*name, asset)
        })
        .collect();
    for (source_name, source) in &assets {
        for (target_name, target) in &assets {
            let diag = retarget_diagnostics(source, target);
            assert!(
                diag.gate_passed && can_retarget(source, target),
                "{source_name}->{target_name}: {:?}",
                diag.rejection_reason
            );
            assert!(diag.height_ratio.is_finite() && diag.height_ratio > 0.0);
            assert!(diag.alignment.is_finite());

            let rest_clip = synthetic_rest_clip(source);
            let mut locals = target.bind_local.clone();
            assert!(apply_clip_to_locals_retargeted(
                source,
                &rest_clip,
                target,
                0.0,
                &mut locals,
            ));
            let max_delta = max_local_matrix_delta(&locals, &target.bind_local);
            assert!(
                max_delta < 1e-3,
                "{source_name}->{target_name}: rest clip local delta {max_delta}"
            );

            let source_map = HumanoidMap::resolve_asset(source);
            let target_map = HumanoidMap::resolve_asset(target);
            let hips_joint = target_map.get(HumanoidBone::Hips).expect("Hips");
            let target_bind = asset_joint_globals_with_clip(target, None, 0.0);
            let hips_bind = target_bind[hips_joint].transform_point3(Vec3::ZERO);
            let height = diag.target_height.max(1e-3);
            for clip in &source.clips {
                let globals =
                    asset_joint_globals_with_clip_retargeted(source, Some(clip), 0.0, target);
                assert!(
                    globals.iter().all(Mat4::is_finite),
                    "{source_name}->{target_name} clip {} non-finite at t=0",
                    clip.name
                );
                let hips_pos = globals[hips_joint].transform_point3(Vec3::ZERO);
                assert!(
                    (hips_pos - hips_bind).length() < height,
                    "{source_name}->{target_name} clip {} hips {:?} far from bind {:?}",
                    clip.name,
                    hips_pos,
                    hips_bind
                );
                if clip.name == "Idle" || clip.name == "Animation" {
                    let mid = clip.duration_s * 0.5;
                    let mid_globals =
                        asset_joint_globals_with_clip_retargeted(source, Some(clip), mid, target);
                    assert!(mid_globals.iter().all(Mat4::is_finite));
                    let mid_hips = mid_globals[hips_joint].transform_point3(Vec3::ZERO);
                    assert!(
                        (mid_hips - hips_bind).length() < 0.2 * height,
                        "{source_name}->{target_name} clip {} mid hips {:?} vs bind {:?}",
                        clip.name,
                        mid_hips,
                        hips_bind
                    );
                    for bone in HumanoidBone::ALL {
                        let source_bone = if diag.mirrored {
                            mirror_humanoid_bone(bone)
                        } else {
                            bone
                        };
                        let (Some(_), Some(tj)) =
                            (source_map.get(source_bone), target_map.get(bone))
                        else {
                            continue;
                        };
                        let (_, rot, _) = mid_globals[tj].to_scale_rotation_translation();
                        let (_, bind_rot, _) = target_bind[tj].to_scale_rotation_translation();
                        let angle = rot
                            .normalize()
                            .angle_between(bind_rot.normalize())
                            .to_degrees();
                        assert!(
                            angle < 45.0,
                            "{source_name}->{target_name} clip {} {} delta {angle}°",
                            clip.name,
                            bone.as_str()
                        );
                    }
                }
            }
        }
    }
}
