use super::*;

#[test]
fn accept_pack_writes_anchored_enhanced_copy_and_never_touches_source() {
    let dir = std::env::temp_dir().join(format!("rai_tu_pack_{}", std::process::id()));
    let extract = dir.join("extract");
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    let original = fixture_glb_two(
        &png_of(2, 2, [255, 0, 0, 255]),
        &png_of(2, 2, [0, 255, 0, 255]),
    );
    std::fs::write(&path, &original).expect("write");
    let source_mtime = std::fs::metadata(&path)
        .expect("metadata")
        .modified()
        .expect("mtime");

    let temp0 = dir.join("job-10.png");
    let temp1 = dir.join("job-11.png");
    std::fs::write(&temp0, png_of(4, 4, [255, 30, 30, 255])).expect("temp0");
    std::fs::write(&temp1, png_of(8, 4, [30, 255, 30, 255])).expect("temp1");

    let mut state = TextureUpscaleState::default();
    // Stale listing cache entry: Accept must invalidate it.
    state.textures_cache.insert(
        path.to_string_lossy().into_owned(),
        (vec![tex(0, 2, 2, true)], None),
    );
    state.packs.push(PackRecord {
        id: 9,
        model_name: "Hero".to_string(),
        entry_path: path.to_string_lossy().into_owned(),
        total: 2,
        done: 2,
        sub_job_ids: vec![10, 11],
        current_label: None,
        current_percent: 0,
        state: PackState::AwaitingReview,
        finished: Vec::new(),
    });
    state.reviews.push(PackReview {
        pack_id: 9,
        model_name: "Hero".to_string(),
        glb_path: path.clone(),
        model_id: Some("model_hero_abc123".to_string()),
        entry_path: path.to_string_lossy().into_owned(),
        entry_name: "Hero".to_string(),
        entry_category: None,
        items: vec![review_item(0, temp0.clone()), review_item(1, temp1.clone())],
    });

    // The anchored copy resolves through the engine imported-models dir.
    let _extract_lock = lock_startup_config_test();
    let _restore_config = rai_engine_core::startup_config::configure_scoped(
        rai_engine_core::startup_config::StartupConfig {
            extract_dir: Some(extract.to_string_lossy().into_owned()),
            ..Default::default()
        },
    );
    state
        .start_accept_pack(9)
        .expect("accept starts in the background");
    // Starting returns immediately: the accept is in flight (only
    // `poll` drains outcomes, and it has not run), the source is
    // untouched at this instant, and neither a double-start nor a
    // Reject may interfere while it runs.
    assert_eq!(state.accepting_pack, Some(9));
    assert_eq!(std::fs::read(&path).expect("source"), original);
    assert!(
        state.start_accept_pack(9).is_err(),
        "no double-start while accepting"
    );
    state.reject_pack(9);
    assert_eq!(state.reviews.len(), 1, "reject is a no-op while accepting");
    assert_eq!(
        state.packs.iter().find(|p| p.id == 9).expect("pack").state,
        PackState::AwaitingReview
    );
    // Closing the review mid-accept (native X: handles dropped,
    // decision still pending) must not break completion.
    state.review_open = true;
    state.review_open = false;
    state.clear_review_textures();
    wait_for_accept(&mut state, 9);
    // Exactly one reimport queued for `EditorApp` to send, no error.
    let reimports = state.take_pending_reimports();
    assert_eq!(reimports.len(), 1);
    assert!(state.take_pending_reimports().is_empty());
    assert!(state.take_pending_accept_errors().is_empty());
    let (entry_path, entry_name, entry_category) =
        reimports.into_iter().next().expect("queued reimport");
    assert_eq!(entry_name, "Hero");
    assert_eq!(entry_category, None);

    // Source untouched (bytes + mtime), no `.bak` next to it.
    assert_eq!(std::fs::read(&path).expect("source"), original);
    assert_eq!(
        std::fs::metadata(&path)
            .expect("metadata")
            .modified()
            .expect("mtime"),
        source_mtime
    );
    assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());

    // The returned entry is the anchored copy; it lists/extracts the
    // enhanced images that the re-import will bake into the tiers.
    let copy = PathBuf::from(&entry_path);
    assert_eq!(
        copy,
        extract.join("imported/models/model_hero_abc123.enhanced.glb"),
        "reimport must feed from the anchored enhanced copy"
    );
    assert!(copy.is_file());
    // No tmp sibling beside the copy, no `.bak`/tmp beside the source.
    assert_no_pack_artifacts(&dir);
    assert_no_pack_artifacts(copy.parent().expect("copy parent"));
    let infos = list_model_textures(&copy).expect("list copy");
    assert_eq!(infos.len(), 2);
    assert_eq!((infos[0].width, infos[0].height), (4, 4));
    assert_eq!((infos[1].width, infos[1].height), (8, 4));
    let (rgba0, _, _) = extract_rgba(&copy, 0).expect("extract 0");
    let (rgba1, _, _) = extract_rgba(&copy, 1).expect("extract 1");
    assert_eq!(&rgba0[0..4], &[255, 30, 30, 255]);
    assert_eq!(&rgba1[0..4], &[30, 255, 30, 255]);

    // Temps consumed, listing cache invalidated, pack closed.
    assert!(!temp0.exists() && !temp1.exists());
    assert!(
        !state
            .textures_cache
            .contains_key(&path.to_string_lossy().into_owned())
    );
    assert!(state.reviews.is_empty());
    assert_eq!(
        state.packs.iter().find(|p| p.id == 9).expect("pack").state,
        PackState::Accepted
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn accept_pack_with_zero_png_fails_and_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("rai_tu_zero_{}", std::process::id()));
    let extract = dir.join("extract");
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("model.glb");
    let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
    std::fs::write(&path, &original).expect("write");
    let temp_png = dir.join("job-20.png");
    std::fs::write(&temp_png, png_of(4, 4, [0, 0, 0, 0])).expect("temp");

    let mut state = TextureUpscaleState::default();
    state.packs.push(PackRecord {
        id: 20,
        model_name: "Hero".to_string(),
        entry_path: path.to_string_lossy().into_owned(),
        total: 1,
        done: 1,
        sub_job_ids: vec![20],
        current_label: None,
        current_percent: 0,
        state: PackState::AwaitingReview,
        finished: Vec::new(),
    });
    state.reviews.push(PackReview {
        pack_id: 20,
        model_name: "Hero".to_string(),
        glb_path: path.clone(),
        model_id: Some("model_hero_zero99".to_string()),
        entry_path: path.to_string_lossy().into_owned(),
        entry_name: "Hero".to_string(),
        entry_category: None,
        items: vec![review_item(0, temp_png.clone())],
    });

    let _extract_lock = lock_startup_config_test();
    let _restore_config = rai_engine_core::startup_config::configure_scoped(
        rai_engine_core::startup_config::StartupConfig {
            extract_dir: Some(extract.to_string_lossy().into_owned()),
            ..Default::default()
        },
    );
    state
        .start_accept_pack(20)
        .expect("accept starts in the background");
    // In flight until the worker outcome lands in `poll`.
    assert_eq!(state.accepting_pack, Some(20));
    wait_for_accept(&mut state, 20);
    // Exactly one queued accept error, no reimport.
    let errors = state.take_pending_accept_errors();
    assert_eq!(errors.len(), 1, "exactly one accept error queued");
    assert!(state.take_pending_accept_errors().is_empty());
    assert!(state.take_pending_reimports().is_empty());
    let error = &errors[0];
    assert!(error.contains("transparente negra"), "{error}");
    assert_eq!(std::fs::read(&path).expect("source"), original);
    assert!(
        !extract
            .join("imported/models/model_hero_zero99.enhanced.glb")
            .exists(),
        "no enhanced copy may be written for a zero pack"
    );
    assert_no_pack_artifacts(&dir);
    assert_no_pack_artifacts(&extract.join("imported/models"));
    assert!(
        temp_png.exists(),
        "temp stays for Reject after a failed Accept"
    );
    assert_eq!(state.reviews.len(), 1, "review remains pending");
    assert_eq!(
        state.packs.iter().find(|p| p.id == 20).expect("pack").state,
        PackState::AwaitingReview
    );
    // The preserved review still rejects normally: temp deleted,
    // pack closed as Rejected, GLB untouched.
    state.reject_pack(20);
    assert!(!temp_png.exists(), "reject deletes the preserved temp");
    assert!(state.reviews.is_empty());
    assert_eq!(
        state.packs.iter().find(|p| p.id == 20).expect("pack").state,
        PackState::Rejected
    );
    assert_eq!(std::fs::read(&path).expect("source"), original);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reject_pack_deletes_temporaries_and_leaves_the_glb_untouched() {
    let dir = std::env::temp_dir().join(format!("rai_tu_reject_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let glb_path = dir.join("model.glb");
    let original = fixture_glb(&png_of(2, 2, [255, 0, 0, 255]));
    std::fs::write(&glb_path, &original).expect("write glb");
    let temp_png = dir.join("job-1.png");
    std::fs::write(&temp_png, png_of(4, 4, [0, 0, 255, 255])).expect("write temp");

    let mut state = TextureUpscaleState::default();
    state.packs.push(PackRecord {
        id: 7,
        model_name: "Hero".to_string(),
        entry_path: "model.glb".to_string(),
        total: 1,
        done: 1,
        sub_job_ids: vec![3],
        current_label: None,
        current_percent: 0,
        state: PackState::AwaitingReview,
        finished: Vec::new(),
    });
    state.reviews.push(PackReview {
        pack_id: 7,
        model_name: "Hero".to_string(),
        glb_path: glb_path.clone(),
        model_id: Some("model_hero_abc123".to_string()),
        entry_path: "model.glb".to_string(),
        entry_name: "Hero".to_string(),
        entry_category: None,
        items: vec![PackReviewItem {
            label: "albedo".to_string(),
            image_index: 0,
            src_width: 2,
            src_height: 2,
            dst_width: 4,
            dst_height: 4,
            temp_png: temp_png.clone(),
            before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
            crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
        }],
    });

    state.reject_pack(7);
    assert!(!temp_png.exists(), "temporary PNG must be deleted");
    assert_eq!(std::fs::read(&glb_path).expect("glb"), original);
    assert!(state.reviews.is_empty());
    assert_eq!(
        state.packs.iter().find(|p| p.id == 7).expect("pack").state,
        PackState::Rejected
    );
    assert!(!dir.join("model.glb.pre-texture-upscale.bak").exists());
    assert_no_pack_artifacts(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn temp_file_guard_deletes_on_drop_and_keeps_when_disarmed() {
    let dir = std::env::temp_dir().join(format!("rai_tu_guardfile_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let guarded = dir.join("job-guarded.png");
    std::fs::write(&guarded, b"png").expect("write guarded");
    {
        let _guard = TempFileGuard::new(guarded.clone());
    }
    assert!(!guarded.exists(), "armed guard must delete on drop");

    let disarmed = dir.join("job-disarmed.png");
    std::fs::write(&disarmed, b"png").expect("write disarmed");
    {
        let mut guard = TempFileGuard::new(disarmed.clone());
        guard.disarm();
    }
    assert!(disarmed.exists(), "disarmed guard must keep the file");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_and_fail_delete_finished_temporary_pngs() {
    let dir = std::env::temp_dir().join(format!("rai_tu_cancelfail_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let finished_part = |id: u64| {
        let temp_png = dir.join(format!("job-{id}.png"));
        std::fs::write(&temp_png, png_of(4, 4, [0, 255, 0, 255])).expect("temp png");
        let part = FinishedPart {
            label: format!("t{id}"),
            image_index: 0,
            src_width: 2,
            src_height: 2,
            dst_width: 4,
            dst_height: 4,
            temp_png: temp_png.clone(),
            before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
            crop_before: egui::ColorImage::filled([1, 1], egui::Color32::RED),
            crop_after: egui::ColorImage::filled([1, 1], egui::Color32::BLUE),
        };
        (part, temp_png)
    };
    let running_pack = |id: u64, part: FinishedPart| PackRecord {
        id,
        model_name: "Hero".to_string(),
        entry_path: "model.glb".to_string(),
        total: 2,
        done: 1,
        sub_job_ids: Vec::new(),
        current_label: None,
        current_percent: 0,
        state: PackState::Running,
        finished: vec![part],
    };

    let mut state = TextureUpscaleState::default();
    let (cancel_part, cancel_temp) = finished_part(31);
    state.packs.push(running_pack(31, cancel_part));
    state.cancel_pack(31);
    assert!(!cancel_temp.exists(), "cancel must delete finished temps");

    let (fail_part, fail_temp) = finished_part(32);
    state.packs.push(running_pack(32, fail_part));
    state.fail_pack(32, "boom".to_string());
    assert!(!fail_temp.exists(), "fail must delete finished temps");
    let _ = std::fs::remove_dir_all(&dir);
}

fn asset_entry(name: &str, category: Option<&str>) -> crate::editor::assets::AssetEntry {
    crate::editor::assets::AssetEntry {
        id: None,
        name: name.to_string(),
        path: format!("{name}.glb"),
        model_id: Some(format!("model_{name}")),
        asset: None,
        category: category.map(str::to_string),
        state: Some("ready".to_string()),
        scene_id: None,
    }
}

#[test]
fn category_filter_uses_library_normalization_and_reassigns_selection() {
    use crate::editor::ui::model_library_modal::ModelCategory;
    let entries = vec![
        asset_entry("hero", Some("character")),
        asset_entry("tree", Some("environment")),
        asset_entry("rock", None), // library fallback: Object
        asset_entry("sword", Some("weapon")),
    ];
    assert_eq!(
        available_model_categories(&entries),
        vec![
            ModelCategory::Character,
            ModelCategory::Environment,
            ModelCategory::Object,
            ModelCategory::Weapon,
        ]
    );
    // All shows everything; a category shows only its members.
    assert_eq!(filtered_model_entries(&entries, None).len(), 4);
    let objects = filtered_model_entries(&entries, Some(ModelCategory::Object));
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].name, "rock");
    // Selection outside the filter falls back to the first entry.
    assert_eq!(
        ensure_selection_in_filter(Some("hero.glb"), &objects).as_deref(),
        Some("rock.glb")
    );
    assert_eq!(
        ensure_selection_in_filter(Some("rock.glb"), &objects).as_deref(),
        Some("rock.glb")
    );
    assert_eq!(ensure_selection_in_filter(None, &[]), None);

    // State-level: changing category reassigns without sync IO (the
    // reassignment only queues the async listing).
    let mut state = TextureUpscaleState {
        selected_model: Some("hero.glb".to_string()),
        ..Default::default()
    };
    state.set_category_filter(&entries, Some(ModelCategory::Object), None);
    assert_eq!(state.selected_model.as_deref(), Some("rock.glb"));
    assert!(state.textures.is_empty()); // listing happens on the worker
}

#[test]
fn select_model_queues_async_listing_and_caches_the_error() {
    let mut state = TextureUpscaleState::default();
    state.select_model("definitely-missing-model.glb", None);
    // No synchronous file read on the UI thread: selection is set and
    // the listing is in flight (or already failed fast on the worker).
    assert_eq!(
        state.selected_model.as_deref(),
        Some("definitely-missing-model.glb")
    );
    assert!(state.textures.is_empty());
    assert!(state.cmd_tx.is_some(), "listing request queued on worker");
    // Eventual consistency: the worker reports the error and the
    // cache holds it for instant re-selection.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while state.textures_loading && std::time::Instant::now() < deadline {
        state.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    state.poll();
    assert!(!state.textures_loading);
    assert!(state.textures_error.is_some());
    assert!(
        state
            .textures_cache
            .contains_key("definitely-missing-model.glb")
    );
    // Re-selecting hits the cache synchronously (no new listing).
    state.select_model("other.glb", None);
    state.select_model("definitely-missing-model.glb", None);
    assert!(!state.textures_loading);
    assert!(state.textures_error.is_some());
}

#[test]
fn progress_tracking_follows_the_pack_and_cancel_stops_it() {
    let mut state = TextureUpscaleState {
        textures: vec![tex(0, 512, 512, true), tex(1, 256, 256, true)],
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
    assert_eq!(state.progress_pack_id, Some(pack_id));
    let shown = state.progress_pack().expect("progress pack");
    assert_eq!(shown.id, pack_id);
    assert_eq!((shown.done, shown.total), (0, 2));
    assert!(state.active_pack().is_some());

    // The view handler (not enqueue) sets these flags; pre-set them so
    // the cancel below proves it closes progress and reopens selection.
    state.progress_open = true;
    state.open = false;
    state.progress_auto_pack = Some(pack_id);

    state.cancel_pack(pack_id);
    let shown = state.progress_pack().expect("pack still shown");
    assert_eq!(shown.state, PackState::Cancelled);
    assert!(state.active_pack().is_none());
    assert!(
        state
            .jobs
            .iter()
            .all(|job| job.state == JobState::Cancelled)
    );
    assert!(!state.progress_open);
    assert!(state.open);
    assert_eq!(state.progress_auto_pack, None);
}

#[test]
fn pack_failure_queues_exactly_one_pending_console_error() {
    let mut state = TextureUpscaleState {
        textures: vec![tex(0, 512, 512, true), tex(1, 256, 256, true)],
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

    state.fail_pack(pack_id, "plugin exploded".to_string());
    let drained = state.take_pending_console_errors();
    assert_eq!(drained, vec!["plugin exploded".to_string()]);
    assert!(state.take_pending_console_errors().is_empty());

    // A sibling part failure for the same pack must not queue a
    // duplicate console error (nor overwrite the original message).
    state.fail_pack(pack_id, "sibling failure".to_string());
    assert!(state.take_pending_console_errors().is_empty());
    let pack = state.packs.iter().find(|p| p.id == pack_id).expect("pack");
    assert_eq!(pack.state, PackState::Failed("plugin exploded".to_string()));
}
