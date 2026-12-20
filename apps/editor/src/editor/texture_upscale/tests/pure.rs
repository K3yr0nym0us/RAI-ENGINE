use super::*;

#[test]
fn target_dimensions_preserve_aspect_and_cap_at_4k() {
    assert_eq!(target_dimensions(512, 256, 1024), (1024, 512));
    assert_eq!(target_dimensions(300, 300, 512), (512, 512));
    assert_eq!(target_dimensions(4000, 100, 4096), (4096, 102));
    assert_eq!(target_dimensions(64, 64, 8192), (4096, 4096));
}

#[test]
fn pack_summary_reports_general_tier_and_upgradable_parts() {
    // Pack whose best texture is 2048: general tier 2K, next 4096.
    let textures = vec![
        tex(0, 2048, 1024, true),
        tex(1, 512, 512, true),
        tex(2, 300, 300, false), // external: not a pack member
    ];
    let summary = pack_summary(&textures);
    assert_eq!(summary.embedded_count, 2);
    assert_eq!(summary.upgradable_count, 2);
    assert_eq!(summary.already_max_count, 0);
    assert_eq!(summary.general_tier, 2048);
    assert_eq!(tier_label(summary.general_tier), "2K");
    assert_eq!(summary.next_tier, Some(4096));
    assert_eq!(next_tier_for(&textures[0]), Some(4096));
    assert_eq!(next_tier_for(&textures[1]), Some(1024));
}

#[test]
fn pack_at_ceiling_or_without_embedded_cannot_generate() {
    let at_max = vec![tex(0, 4096, 4096, true), tex(1, 2048, 2048, true)];
    let summary = pack_summary(&at_max);
    // The 2048 part is still upgradable; general tier already 4K.
    assert_eq!(summary.general_tier, 4096);
    assert_eq!(summary.next_tier, None);
    assert_eq!(summary.upgradable_count, 1);
    assert_eq!(summary.already_max_count, 1);

    let full = vec![tex(0, 4096, 4096, true)];
    let summary = pack_summary(&full);
    assert!(!pack_button_enabled(&summary, true, false));

    let external_only = vec![tex(0, 1024, 1024, false)];
    let summary = pack_summary(&external_only);
    assert_eq!(summary.embedded_count, 0);
    assert!(!pack_button_enabled(&summary, true, false));

    let upgradable = vec![tex(0, 1024, 512, true)];
    let summary = pack_summary(&upgradable);
    assert!(pack_button_enabled(&summary, true, false));
    assert!(!pack_button_enabled(&summary, true, true)); // busy
    assert!(!pack_button_enabled(&summary, false, false)); // plugin missing
}

#[test]
fn pack_caption_shows_name_and_before_after_dimensions() {
    assert_eq!(
        pack_part_caption("Hero (base color)", 512, 256, 1024, 512),
        "Hero (base color) (512×256 → 1024×512)"
    );
}

#[test]
fn enqueue_pack_composes_one_subjob_per_upgradable_texture() {
    let mut state = TextureUpscaleState {
        textures: vec![
            tex(0, 512, 512, true),
            tex(1, 4096, 4096, true), // skipped, counted done from the start
            tex(2, 256, 128, true),
            tex(3, 1024, 1024, false), // external: never enqueued
        ],
        ..Default::default()
    };
    let pack_id = state
        .enqueue_pack(
            PathBuf::from("model.glb"),
            "Hero".to_string(),
            "model.glb".to_string(),
            "Hero".to_string(),
            None,
            PathBuf::from("missing-plugin.dll"),
            Some("model_hero_abc123".to_string()),
        )
        .expect("pack enqueued");
    let pack = state.packs.iter().find(|p| p.id == pack_id).expect("pack");
    assert_eq!(pack.total, 3); // embedded only
    assert_eq!(pack.done, 1); // the 4096 part is already counted done
    assert_eq!(pack.sub_job_ids.len(), 2);
    assert!(pack.sub_job_ids[0] < pack.sub_job_ids[1]); // sequential order
    assert_eq!(state.jobs.len(), 2);
    // Texture order preserved, external texture never enqueued.
    assert_eq!(state.jobs[0].texture_label, "t0");
    assert_eq!(state.jobs[1].texture_label, "t2");
    assert!(state.jobs.iter().all(|job| job.pack_id == Some(pack_id)));
    // A second pack for the same model is refused while one is in flight.
    assert!(
        state
            .enqueue_pack(
                PathBuf::from("model.glb"),
                "Hero".to_string(),
                "model.glb".to_string(),
                "Hero".to_string(),
                None,
                PathBuf::from("missing-plugin.dll"),
                Some("model_hero_abc123".to_string()),
            )
            .is_none()
    );
}
