use super::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

#[test]
fn phase3b_with_source_homonym_clip_plays_source_clip_retargeted() {
    let (mut source, mut target) = selected_test_rigs();
    let source_clip = AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.4, 1.2, 0.2]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_2)),
        ],
    };
    let target_clip_obj = AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![
            translation_channel(HIPS, [0.2, 1.1, -0.4]),
            rotation_channel(UPPER_ARM_L, Quat::from_axis_angle(Vec3::X, FRAC_PI_4)),
        ],
    };
    source.clips = vec![source_clip];
    target.clips = vec![target_clip_obj];
    let binding = test_binding(Some(Arc::new(source)));
    let source_ref = binding.primary_source_asset().expect("source asset");
    let target_clip = &target.clips[0];

    let effective = effective_clip(binding.primary_source_asset(), None, &target, target_clip);
    assert!(effective.source.is_some());
    assert!(std::ptr::eq(effective.clip, &source_ref.clips[0]));

    let mut expected_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        source_ref,
        &source_ref.clips[0],
        &target,
        0.0,
        &mut expected_locals,
    ));
    let mut actual_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        0.0,
        &mut actual_locals,
    ));
    assert_matrices_close(&actual_locals, &expected_locals);

    // Hips from the source clip: target bind + (anim - source bind) * 0.5.
    let (_, _, hips_translation) = actual_locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_translation, Vec3::new(0.2, 0.6, 0.1));

    let mut legacy_locals = target.bind_local.clone();
    apply_clip_to_locals(target_clip, 0.0, &mut legacy_locals);
    assert!(
        actual_locals
            .iter()
            .zip(&legacy_locals)
            .any(|(a, b)| a != b),
        "the source clip must drive the pose, not the target homonym"
    );

    let selected_globals = asset_joint_globals_with_clip_selected(
        effective.source,
        Some(effective.clip),
        0.0,
        &target,
    );
    let retargeted_globals = asset_joint_globals_with_clip_retargeted(
        source_ref,
        Some(&source_ref.clips[0]),
        0.0,
        &target,
    );
    assert_matrices_close(&selected_globals, &retargeted_globals);
    let legacy_globals = asset_joint_globals_with_clip(&target, Some(target_clip), 0.0);
    assert!(
        selected_globals
            .iter()
            .zip(&legacy_globals)
            .any(|(a, b)| a != b)
    );
}

#[test]
fn phase3b_source_without_homonym_clip_falls_back_to_legacy_completely() {
    let (mut source, mut target) = selected_test_rigs();
    let mut other_clip = selected_test_clip();
    other_clip.name = "other".to_string();
    source.clips = vec![other_clip];
    target.clips = vec![selected_test_clip()];
    let binding = test_binding(Some(Arc::new(source)));
    let target_clip = &target.clips[0];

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
    assert_eq!(
        root_motion_delta_selected(
            binding.primary_source_asset(),
            None,
            &target,
            target_clip,
            0.0,
            0.5
        ),
        root_motion_delta(&target, target_clip, 0.0, 0.5)
    );

    // An IBM-bind source is now retargeted (bind read from inverse bind
    // matrices), so a homonym still resolves to the source clip.
    let (mut ibm_source, _unused) = selected_test_rigs();
    ibm_source.clips = vec![selected_test_clip()];
    ibm_source.bind_pose_from_ibm = true;
    let ibm_binding = test_binding(Some(Arc::new(ibm_source)));
    let ibm_effective = effective_clip(
        ibm_binding.primary_source_asset(),
        None,
        &target,
        target_clip,
    );
    assert!(ibm_effective.source.is_some());
}

#[test]
fn source_only_clip_resolves_retargeted_by_name() {
    let (mut source, mut target) = selected_test_rigs();
    source.clips = vec![selected_test_clip()];
    target.clips = Vec::new();
    let binding = test_binding(Some(Arc::new(source)));
    let source_ref = binding.primary_source_asset().expect("source asset");

    assert!(can_retarget(source_ref, &target));
    let effective = effective_clip_by_name(binding.primary_source_asset(), None, &target, "wave")
        .expect("source-only clip resolves under the gate");
    assert!(effective.source.is_some());
    assert!(effective.target_clip.is_none());
    assert!(std::ptr::eq(effective.clip, &source_ref.clips[0]));

    let mut expected_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_retargeted(
        source_ref,
        &source_ref.clips[0],
        &target,
        0.0,
        &mut expected_locals,
    ));
    let mut actual_locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        0.0,
        &mut actual_locals,
    ));
    assert_matrices_close(&actual_locals, &expected_locals);
}

#[test]
fn source_only_clip_without_source_or_gate_is_not_playable() {
    let (mut source, mut target) = selected_test_rigs();
    source.clips = vec![selected_test_clip()];
    target.clips = Vec::new();

    // Sin fuente: el nombre no existe en el target y no hay legado.
    assert!(effective_clip_by_name(None, None, &target, "wave").is_none());

    // Gate fallido (origen sin huesos humanoides requeridos): tampoco
    // resuelve, ni como legado.
    source.joint_names = (0..source.joint_names.len())
        .map(|i| format!("bone_{i}"))
        .collect();
    assert!(!can_retarget(&source, &target));
    assert!(effective_clip_by_name(Some(&source), None, &target, "wave").is_none());
    assert!(
        root_motion_delta_selected_by_name(Some(&source), None, &target, "wave", 0.0, 0.5)
            .is_none()
    );
}

#[test]
fn merged_clip_infos_include_source_only_clips_with_root_motion() {
    let (mut source, mut target) = selected_test_rigs();
    let mut homonym = selected_test_clip();
    homonym.name = "idle".to_string();
    source.clips = vec![homonym, selected_test_clip()];
    let mut idle = selected_test_clip();
    idle.name = "idle".to_string();
    idle.duration_s = 2.0;
    target.clips = vec![idle];
    let target_infos = vec![ModelClipInfoEvent {
        name: "idle".to_string(),
        duration_s: 2.0,
        fps: 30.0,
        root_motion: false,
    }];

    let merged = merge_source_clip_infos(&target_infos, Some(&source), &target, None, |name| {
        name == "wave"
    });
    let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
    assert_eq!(names, vec!["idle", "wave"]);
    // El homónimo retargeteado publica la duración/fps efectivas del clip
    // origen que realmente se reproduce (el del target quedaba obsoleto).
    assert_eq!(merged[0].duration_s, 1.0);
    assert!(merged[1].root_motion);

    // Sin fuente resoluble, la lista queda intacta (legacy exacto).
    let legacy = merge_source_clip_infos(&target_infos, None, &target, None, |_| true);
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].name, "idle");
    assert_eq!(legacy[0].duration_s, 2.0);
}

#[test]
fn per_clip_transfer_restricts_retarget_to_sent_clip() {
    // Source offers wave (source-only), run (homonym) and jump
    // (source-only); target offers run (homonym) and idle. Sending
    // only "wave" must retarget wave alone: run/idle keep playing the
    // target's own clips, and jump is neither merged nor playable.
    let (mut source, mut target) = selected_test_rigs();
    let named = |name: &str, duration_s: f32| AnimationClip {
        name: name.to_string(),
        duration_s,
        fps: 30.0,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };
    source.clips = vec![named("wave", 1.0), named("run", 2.0), named("jump", 3.0)];
    target.clips = vec![named("run", 4.0), named("idle", 5.0)];
    let source_asset = Arc::new(source);
    let mut binding = test_binding(None);
    binding.retarget_clips = vec![RetargetClipBinding {
        clip: "wave".to_string(),
        source_model_id: "test_source".to_string(),
        source_asset: Some(Arc::clone(&source_asset)),
    }];
    assert!(binding.retarget_applies_to("wave"));
    assert!(!binding.retarget_applies_to("run"));
    let source_ref = binding.primary_source_asset().expect("source asset");
    let (_, sent) = binding.retarget_for_clip("wave");

    // Sent clip: retargeted from the source (source-only here).
    let wave = effective_clip_by_name(Some(source_ref), sent, &target, "wave")
        .expect("sent source-only clip resolves");
    assert!(wave.source.is_some());
    assert!(std::ptr::eq(wave.clip, &source_ref.clips[0]));
    assert!(wave.target_clip.is_none());

    // Non-sent homonym: exact legacy target clip, no source.
    let run = effective_clip_by_name(Some(source_ref), sent, &target, "run")
        .expect("target homonym resolves legacy");
    assert!(run.source.is_none());
    assert!(std::ptr::eq(run.clip, &target.clips[0]));

    // Target-only clip: legacy as if no source were bound.
    let idle = effective_clip_by_name(Some(source_ref), sent, &target, "idle")
        .expect("target-only clip resolves legacy");
    assert!(idle.source.is_none());
    assert!(std::ptr::eq(idle.clip, &target.clips[1]));

    // Non-sent source-only clip: not playable through this binding.
    assert!(effective_clip_by_name(Some(source_ref), sent, &target, "jump").is_none());

    // Model-wide legacy (`None` restriction) keeps the old behavior:
    // the homonym retargets from the source.
    let run_wide = effective_clip_by_name(Some(source_ref), None, &target, "run")
        .expect("model-wide homonym resolves");
    assert!(run_wide.source.is_some());
    assert!(std::ptr::eq(run_wide.clip, &source_ref.clips[1]));

    // Clip list merge is equally restricted: only the sent clip is
    // appended; jump never enters the receiver's panel.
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
    let merged = merge_source_clip_infos(&target_infos, Some(source_ref), &target, sent, |name| {
        name == "wave"
    });
    let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
    assert_eq!(names, vec!["run", "idle", "wave"]);
    assert!(merged[2].root_motion);
    let merged_wide =
        merge_source_clip_infos(&target_infos, Some(source_ref), &target, None, |_| false);
    let names_wide: Vec<&str> = merged_wide.iter().map(|clip| clip.name.as_str()).collect();
    assert_eq!(names_wide, vec!["run", "idle", "wave", "jump"]);
}

#[test]
fn entity_retarget_from_saved_prefers_clip_list_and_falls_back_to_legacy_pair() {
    let list = vec![
        RetargetClipSource {
            clip: "wave".to_string(),
            source_model_id: "model_hero".to_string(),
        },
        RetargetClipSource {
            clip: "jump".to_string(),
            source_model_id: "model_other".to_string(),
        },
    ];
    let state = EntityRetarget::from_saved(Some("model_legacy"), Some("run"), &list, None);
    assert_eq!(state.model_wide, None);
    assert_eq!(state.clips, list);

    // Saves de clip único (sin lista): la pareja singular se convierte
    // en una entrada por clip.
    let single = EntityRetarget::from_saved(Some("model_hero"), Some("wave"), &[], None);
    assert_eq!(single.model_wide, None);
    assert_eq!(
        single.clips,
        vec![RetargetClipSource {
            clip: "wave".to_string(),
            source_model_id: "model_hero".to_string(),
        }]
    );

    // `retarget_clip = null` es la fuente model-wide legacy.
    let wide = EntityRetarget::from_saved(Some("model_hero"), None, &[], None);
    assert_eq!(wide.model_wide.as_deref(), Some("model_hero"));
    assert!(wide.clips.is_empty());

    // Model-wide legacy + lista acumulada conviven (save antiguo que
    // después recibió un envío por clip); la clave explícita conserva
    // la fuente model-wide aunque la pareja singular apunte al último
    // envío.
    let wide_plus_list =
        EntityRetarget::from_saved(Some("model_other"), Some("run"), &list, Some("model_hero"));
    assert_eq!(wide_plus_list.model_wide.as_deref(), Some("model_hero"));
    assert_eq!(wide_plus_list.clips, list);

    let none = EntityRetarget::from_saved(None, None, &[], None);
    assert!(none.is_empty());
}

#[test]
fn accumulated_per_clip_transfers_keep_previous_sends() {
    // Sending "wave" then "jump" to the same target accumulates both
    // entries: the second send must not replace the first one, the
    // target's own clips stay untouched, and unsent source clips never
    // enter the list.
    let (mut source, mut target) = selected_test_rigs();
    let named = |name: &str, duration_s: f32| AnimationClip {
        name: name.to_string(),
        duration_s,
        fps: 30.0,
        channels: vec![rotation_channel(
            UPPER_ARM_L,
            Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        )],
    };
    source.clips = vec![named("wave", 1.0), named("run", 2.0), named("jump", 3.0)];
    target.clips = vec![named("idle", 5.0)];
    let source_asset = Arc::new(source);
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

    let mut state = EntityRetarget::default();
    state.upsert_clip("source_model", "wave");
    state.upsert_clip("source_model", "jump");
    // Re-sending the same clip replaces its source instead of duplicating.
    state.upsert_clip("other_model", "wave");
    assert_eq!(state.clips.len(), 2);
    assert_eq!(state.clips[0].source_model_id, "other_model");
    state.upsert_clip("source_model", "wave");

    let mut binding = test_binding(None);
    binding.retarget_clips = state
        .clips
        .iter()
        .map(|entry| RetargetClipBinding {
            clip: entry.clip.clone(),
            source_model_id: entry.source_model_id.clone(),
            source_asset: Some(Arc::clone(&source_asset)),
        })
        .collect();
    let source_ref = binding.primary_source_asset().expect("source asset");
    for name in ["wave", "jump"] {
        let (selected_source, restriction) = binding.retarget_for_clip(name);
        assert!(std::ptr::eq(selected_source.expect("source"), source_ref));
        assert_eq!(restriction, Some(name));
        let effective = effective_clip_by_name(selected_source, restriction, &target, name)
            .expect("sent source-only clip resolves");
        assert!(effective.source.is_some());
        assert!(effective.target_clip.is_none());
    }
    let (idle_source, idle_restriction) = binding.retarget_for_clip("idle");
    assert!(idle_source.is_none());
    assert!(idle_restriction.is_none());

    let merged = merge_retarget_clip_infos(&target_infos, &binding, &target, |name| name == "jump");
    let names: Vec<&str> = merged.iter().map(|clip| clip.name.as_str()).collect();
    assert_eq!(names, vec!["idle", "wave", "jump"]);
    assert!(!merged[1].root_motion);
    assert!(merged[2].root_motion);
}

#[test]
fn source_only_root_motion_delta_uses_retargeted_pose_by_name() {
    let (mut source, mut target) = selected_test_rigs();
    source.clips = vec![AnimationClip {
        name: "run".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            HIPS,
            [0.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
        )],
    }];
    target.clips = Vec::new();

    let (delta, _) =
        root_motion_delta_selected_by_name(Some(&source), None, &target, "run", 0.0, 1.0)
            .expect("source-only root motion resolves retargeted");
    // Stride del origen (2 en X) escalado por el ratio de alturas 0.5.
    assert_vec_close(delta, Vec3::new(1.0, 0.0, 0.0));
}

#[test]
fn phase3b_root_motion_uses_mapped_source_root_not_raw_index() {
    // Source rig with Hips at joint 2 (Chest/Spine first); target rig
    // keeps the usual order with Hips at joint 0.
    let mut permuted_source_names: Vec<&str> =
        vec!["mixamorig:Spine2", "mixamorig:Spine", "mixamorig:Hips"];
    permuted_source_names.extend_from_slice(&source_names()[3..]);
    let source_hips = 2;

    let mut source_bind = vec![Mat4::IDENTITY; JOINTS];
    source_bind[source_hips] = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
    source_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 1.8, 0.0));
    let mut source = test_asset(&permuted_source_names, source_bind);
    source.clips = vec![AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            source_hips,
            [0.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
        )],
    }];

    let mut target_bind = vec![Mat4::IDENTITY; JOINTS];
    target_bind[HIPS] = Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0));
    target_bind[HEAD] = Mat4::from_translation(Vec3::new(0.0, 0.9, 0.0));
    let mut target = test_asset(&target_names(), target_bind);
    target.clips = vec![AnimationClip {
        name: "wave".to_string(),
        duration_s: 1.0,
        fps: 30.0,
        channels: vec![moving_translation_channel(
            HIPS,
            [0.0, 0.5, 0.0],
            [10.0, 0.5, 0.0],
        )],
    }];

    let source_clip = &source.clips[0];
    let target_clip = &target.clips[0];
    assert_eq!(
        HumanoidMap::resolve_asset(&source).get(HumanoidBone::Hips),
        Some(2)
    );
    assert_eq!(
        HumanoidMap::resolve_asset(&target).get(HumanoidBone::Hips),
        Some(0)
    );
    assert_eq!(root_joint_index(&source, source_clip), Some(2));
    // The raw source index read in target space is joint 2 (Chest): wrong.
    assert_eq!(root_joint_index(&target, source_clip), Some(2));
    assert_eq!(
        mapped_target_root_joint(&source, source_clip, &target),
        Some(0)
    );

    let effective = effective_clip(Some(&source), None, &target, target_clip);
    assert!(effective.source.is_some());
    assert!(std::ptr::eq(effective.clip, source_clip));

    // Lock: at t=1 the retargeted target Hips sits at bind +
    // (source anim - source bind) * (0.9 / 1.8) = (1, 0.5, 0); the
    // selected lock pins XZ of the mapped joint 0 back to bind.
    let mut locals = target.bind_local.clone();
    assert!(apply_clip_to_locals_selected(
        effective.source,
        effective.clip,
        &target,
        1.0,
        &mut locals,
    ));
    let (_, _, hips_before_lock) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_before_lock, Vec3::new(1.0, 0.5, 0.0));
    lock_root_planar_translation_selected(&mut locals, &target, &effective);
    let (_, _, hips_after_lock) = locals[HIPS].to_scale_rotation_translation();
    assert_vec_close(hips_after_lock, Vec3::new(0.0, 0.5, 0.0));
    assert_matrices_close(&locals[2..3], &target.bind_local[2..3]);

    // Delta 0 -> 1: source stride 2 scaled once by the height ratio
    // 0.5 = 1.0 (not the target clip's legacy 10, not the raw index).
    let (delta, rotation) =
        root_motion_delta_selected(Some(&source), None, &target, target_clip, 0.0, 1.0).unwrap();
    assert_vec_close(delta, Vec3::new(1.0, 0.0, 0.0));
    assert_vec_close(rotation * Vec3::X, Vec3::X);
    let (legacy_delta, _) = root_motion_delta(&target, target_clip, 0.0, 1.0).unwrap();
    assert_vec_close(legacy_delta, Vec3::new(10.0, 0.0, 0.0));
}
