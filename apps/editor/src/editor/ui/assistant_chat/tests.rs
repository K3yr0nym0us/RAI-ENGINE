use super::state::*;
use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::assistant::{AssistantState, ChatMessage, ChatStatus, Role};
use rai_engine_core::platform::{OpenCodeUpdatePhase, OpenCodeUpdateStatus};
use std::time::{Duration, Instant};

fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

fn update_status(phase: OpenCodeUpdatePhase, updated_unix_ms: u64) -> OpenCodeUpdateStatus {
    OpenCodeUpdateStatus {
        phase,
        updated_unix_ms,
        pid: Some(7),
        progress_percent: None,
    }
}

/// Number of [`PET_FADE_STEP_CAP`] steps that make up `duration`.
fn capped_steps(duration: Duration) -> u32 {
    (duration.as_millis() / PET_FADE_STEP_CAP.as_millis()) as u32
}

/// Advances the spawn/fade accumulation by `steps` capped
/// presented-frame steps of [`PET_FADE_STEP_CAP`] each.
fn advance_spawn_steps(mut elapsed: Option<Duration>, steps: u32) -> (Option<Duration>, f32) {
    let mut alpha = 0.0;
    for _ in 0..steps {
        (elapsed, alpha) = pet_fade_state(elapsed, true, PET_FADE_STEP_CAP);
    }
    (elapsed, alpha)
}

#[test]
fn pet_gate_requires_ready_and_no_fresh_opencode_update() {
    let now = 2_000_000u64;
    // Engine still loading (or errored): hidden even with no update.
    assert!(!assistant_pet_visible(EditorStatus::Starting, None, now));
    assert!(!assistant_pet_visible(EditorStatus::Error, None, now));
    assert!(!assistant_pet_visible(
        EditorStatus::Starting,
        Some(update_status(OpenCodeUpdatePhase::Ready, now)),
        now
    ));
    // Ready and no update signal at all (editor launched directly,
    // without the launcher): shown as soon as it is ready.
    assert!(assistant_pet_visible(EditorStatus::Ready, None, now));
    // Ready but an update heartbeat is fresh: hidden until it ends.
    for phase in [
        OpenCodeUpdatePhase::Checking,
        OpenCodeUpdatePhase::Downloading,
        OpenCodeUpdatePhase::Applying,
    ] {
        assert!(
            !assistant_pet_visible(EditorStatus::Ready, Some(update_status(phase, now)), now),
            "{phase:?} must hide the pet"
        );
    }
    // Terminal phases show the pet again.
    assert!(assistant_pet_visible(
        EditorStatus::Ready,
        Some(update_status(OpenCodeUpdatePhase::Ready, now)),
        now
    ));
    assert!(assistant_pet_visible(
        EditorStatus::Ready,
        Some(update_status(OpenCodeUpdatePhase::Failed, now)),
        now
    ));
    // A stale heartbeat (dead launcher) must not hide it forever.
    assert!(assistant_pet_visible(
        EditorStatus::Ready,
        Some(update_status(
            OpenCodeUpdatePhase::Downloading,
            now - 30_001
        )),
        now
    ));
    assert!(assistant_pet_visible(
        EditorStatus::Ready,
        Some(update_status(OpenCodeUpdatePhase::Downloading, 0)),
        now
    ));
}

#[test]
fn pet_fade_alpha_stays_zero_through_the_spawn_delay() {
    // Alpha is 0 at arming, throughout the spawn delay, and at the
    // exact delay boundary; the mascot only becomes drawable at the
    // boundary itself.
    assert_eq!(pet_fade_alpha(Duration::ZERO), 0.0);
    assert!(!pet_spawn_visible(Duration::ZERO));
    let just_before_delay = PET_SPAWN_DELAY - Duration::from_millis(1);
    assert_eq!(pet_fade_alpha(just_before_delay), 0.0);
    assert!(!pet_spawn_visible(just_before_delay));
    assert_eq!(pet_fade_alpha(PET_SPAWN_DELAY), 0.0);
    assert!(pet_spawn_visible(PET_SPAWN_DELAY));
    // Smoothstep halfway through the fade (delay + 600 ms), then 1
    // at delay + fade and clamped beyond.
    let halfway = pet_fade_alpha(PET_SPAWN_DELAY + PET_FADE_IN / 2);
    assert!(
        (halfway - 0.5).abs() < 1e-6,
        "smoothstep halfway: {halfway}"
    );
    assert_eq!(pet_fade_alpha(PET_SPAWN_DELAY + PET_FADE_IN), 1.0);
    assert_eq!(pet_fade_alpha(Duration::from_secs(10)), 1.0);
    assert!(pet_spawn_visible(Duration::from_secs(10)));
}

#[test]
fn pet_fade_restarts_when_the_gate_recloses() {
    // Gate opens: accumulation arms at zero and alpha is 0; the
    // opening frame's delta belongs to frames presented before the
    // gate opened, so it is not counted.
    let (elapsed, alpha) = pet_fade_state(None, true, Duration::from_secs(5));
    assert_eq!(elapsed, Some(Duration::ZERO));
    assert_eq!(alpha, 0.0);
    assert!(!pet_spawn_visible(Duration::ZERO));
    // Mid-delay: capped presented-frame steps accumulate but stay
    // invisible at alpha 0.
    let (elapsed, alpha) = advance_spawn_steps(elapsed, 10);
    assert_eq!(elapsed, Some(PET_FADE_STEP_CAP * 10));
    assert_eq!(alpha, 0.0);
    assert!(!pet_spawn_visible(elapsed.unwrap()));
    // Gate closes during the delay (e.g. a new download):
    // accumulation cleared.
    let (elapsed, alpha) = pet_fade_state(elapsed, false, PET_FADE_IN);
    assert_eq!(elapsed, None);
    assert_eq!(alpha, 0.0);
    // Gate reopens later: the full spawn delay restarts from zero,
    // and the fade runs its whole course from there.
    let (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(5));
    assert_eq!(elapsed, Some(Duration::ZERO));
    assert_eq!(alpha, 0.0);
    let fade_steps = capped_steps(PET_FADE_IN);
    let (elapsed, alpha) =
        advance_spawn_steps(elapsed, capped_steps(PET_SPAWN_DELAY) + fade_steps / 2);
    assert_eq!(
        elapsed,
        Some(PET_SPAWN_DELAY + PET_FADE_IN / 2),
        "mid-fade accumulation after a reopen"
    );
    assert!((alpha - 0.5).abs() < 1e-6, "mid-fade alpha: {alpha}");
    assert!(pet_spawn_visible(elapsed.unwrap()));
    // Gate closes again, this time mid-fade: cleared once more, and
    // a reopen restarts the delay a second time.
    let (elapsed, alpha) = pet_fade_state(elapsed, false, PET_FADE_IN);
    assert_eq!(elapsed, None);
    assert_eq!(alpha, 0.0);
    let (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(5));
    assert_eq!(elapsed, Some(Duration::ZERO));
    assert_eq!(alpha, 0.0);
    let (elapsed, alpha) = advance_spawn_steps(
        elapsed,
        capped_steps(PET_SPAWN_DELAY) + capped_steps(PET_FADE_IN),
    );
    assert_eq!(elapsed, Some(PET_SPAWN_DELAY + PET_FADE_IN));
    assert_eq!(alpha, 1.0);
}

#[test]
fn pet_fade_stall_cannot_skip_the_delay_or_the_fade() {
    // Gate opens and arms at zero.
    let (elapsed, alpha) = pet_fade_state(None, true, Duration::ZERO);
    assert_eq!(elapsed, Some(Duration::ZERO));
    assert_eq!(alpha, 0.0);
    // One huge stall between presented frames (e.g. a multi-second
    // main-thread freeze during scene load): the spawn advances by
    // at most the per-step cap, staying deep inside the delay —
    // not straight past it to opaque.
    let (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(60));
    assert_eq!(elapsed, Some(PET_FADE_STEP_CAP));
    assert_eq!(alpha, 0.0);
    assert!(!pet_spawn_visible(elapsed.unwrap()));
    // Repeated capped steps (each again fed a huge delta) stay
    // invisible right up to the delay boundary...
    let mut elapsed = elapsed;
    let mut alpha = alpha;
    for _ in 0..(capped_steps(PET_SPAWN_DELAY) - 2) {
        (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(60));
    }
    assert_eq!(elapsed, Some(PET_SPAWN_DELAY - PET_FADE_STEP_CAP));
    assert_eq!(alpha, 0.0);
    assert!(!pet_spawn_visible(elapsed.unwrap()));
    // ...become visible exactly at the boundary (still alpha 0)...
    (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(60));
    assert_eq!(elapsed, Some(PET_SPAWN_DELAY));
    assert_eq!(alpha, 0.0);
    assert!(pet_spawn_visible(elapsed.unwrap()));
    // ...and reach full opacity only after the fade's capped steps.
    let mut steps = 0;
    while alpha < 1.0 && steps < 128 {
        (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(60));
        steps += 1;
    }
    assert_eq!(steps, capped_steps(PET_FADE_IN));
    assert_eq!(elapsed, Some(PET_SPAWN_DELAY + PET_FADE_IN));
    assert_eq!(alpha, 1.0);
    // Further huge deltas stay clamped at fully opaque (no
    // unbounded accumulation growth).
    let (elapsed, alpha) = pet_fade_state(elapsed, true, Duration::from_secs(60));
    assert_eq!(elapsed, Some(PET_SPAWN_DELAY + PET_FADE_IN));
    assert_eq!(alpha, 1.0);
    assert!(pet_spawn_visible(elapsed.unwrap()));
}

#[test]
fn update_status_refresh_throttles_and_tracks_the_file() {
    let dir = std::env::temp_dir().join(format!(
        "rai-assistant-update-status-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("opencode-update-status.json");
    let write = |phase: OpenCodeUpdatePhase| {
        std::fs::write(
            &path,
            OpenCodeUpdateStatus {
                phase,
                updated_unix_ms: 1_700_000_000_000,
                pid: Some(7),
                progress_percent: None,
            }
            .to_json(),
        )
        .expect("write status file");
    };

    let t0 = Instant::now();
    let mut state = AssistantState::default();
    // Missing file: no update running.
    refresh_opencode_update_status_at(&mut state, t0, &path);
    assert_eq!(state.opencode_update_status, None);
    // First read picks the fresh heartbeat up.
    write(OpenCodeUpdatePhase::Downloading);
    refresh_opencode_update_status_at(&mut state, t0 + Duration::from_secs(2), &path);
    assert_eq!(
        state.opencode_update_status.map(|status| status.phase),
        Some(OpenCodeUpdatePhase::Downloading)
    );
    // Inside the 1 s throttle the cache wins even if the file moved on.
    write(OpenCodeUpdatePhase::Ready);
    refresh_opencode_update_status_at(
        &mut state,
        t0 + Duration::from_secs(2) + Duration::from_millis(500),
        &path,
    );
    assert_eq!(
        state.opencode_update_status.map(|status| status.phase),
        Some(OpenCodeUpdatePhase::Downloading)
    );
    // Deleting the file clears the cached status on the next refresh.
    std::fs::remove_file(&path).expect("remove status file");
    refresh_opencode_update_status_at(&mut state, t0 + Duration::from_secs(4), &path);
    assert_eq!(state.opencode_update_status, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unpinned_anchor_follows_the_content_rect_pinned_anchor_does_not() {
    // Pre-maximize restore size (80% of 1920x1080) vs maximized window.
    let restore = rect(0.0, 0.0, 1536.0, 864.0);
    let maximized = rect(0.0, 0.0, 1920.0, 1080.0);

    // Unpinned spawn: 48px above the EDGE_MARGIN corner on Y
    // (bottom == content bottom - PET_BOTTOM_MARGIN), right margin
    // EDGE_MARGIN (right == content right - EDGE_MARGIN).
    assert_eq!(pet_anchor(restore, None), egui::pos2(1392.0, 672.0));
    assert_eq!(pet_anchor(maximized, None), egui::pos2(1776.0, 888.0));
    for content in [restore, maximized] {
        let anchor = pet_anchor(content, None);
        assert_eq!(anchor.x + PET_SIZE, content.right() - EDGE_MARGIN);
        assert_eq!(anchor.y + PET_SIZE, content.bottom() - PET_BOTTOM_MARGIN);
    }

    let pinned = egui::pos2(300.0, 200.0);
    assert_eq!(pet_anchor(restore, Some(pinned)), pinned);
    assert_eq!(pet_anchor(maximized, Some(pinned)), pinned);

    // A pinned position inside the content rect (even in the
    // bottom band below the raised spawn) is returned unchanged:
    // only the unpinned spawn is raised.
    let old_corner = egui::pos2(1392.0, 720.0);
    assert_eq!(pet_anchor(restore, Some(old_corner)), old_corner);

    // A top-left pinned at a 104px-mascot corner (1416, 744 in the
    // restore rect) re-seats inside with the current PET_SIZE
    // instead of hanging partly off-screen. The pinned clamp bound
    // stays at the physical EDGE_MARGIN corner (720/936).
    assert_eq!(
        pet_anchor(restore, Some(egui::pos2(1416.0, 744.0))),
        egui::pos2(1392.0, 720.0)
    );
    assert_eq!(
        pet_anchor(maximized, Some(egui::pos2(1900.0, 1050.0))),
        egui::pos2(1776.0, 936.0)
    );

    // Tiny windows use the edge clamp.
    assert_eq!(
        pet_anchor(rect(0.0, 0.0, 100.0, 100.0), None),
        egui::pos2(EDGE_MARGIN, EDGE_MARGIN)
    );
    // Small heights where PET_SIZE + PET_BOTTOM_MARGIN no longer fit:
    // the top edge margin wins, so the raised spawn never goes above
    // the content rect (200 - PET_SIZE - PET_BOTTOM_MARGIN = 8 < 16).
    assert_eq!(
        pet_anchor(rect(0.0, 0.0, 800.0, 200.0), None),
        egui::pos2(800.0 - PET_SIZE - EDGE_MARGIN, EDGE_MARGIN)
    );
}

#[test]
fn pet_texture_edge_tracks_ppp_with_headroom_and_clamps() {
    // 2x headroom over the physical size at each DPI.
    assert_eq!(pet_texture_edge(1.0), 256);
    assert_eq!(pet_texture_edge(1.5), 384);
    assert_eq!(pet_texture_edge(2.0), 512);
    assert_eq!(pet_texture_edge(3.0), 768);
    // Never above the bundled 1024px source art.
    assert_eq!(pet_texture_edge(8.0), 1024);
    // Degenerate DPI readings fall back to the 1.0 ppp edge.
    assert_eq!(pet_texture_edge(0.0), 256);
    assert_eq!(pet_texture_edge(f32::NAN), 256);
    assert_eq!(pet_texture_edge(f32::INFINITY), 256);
}

#[test]
fn greeting_starts_visible_first_mascot_click_opens_chat_always() {
    let mut state = AssistantState::default();
    assert!(greeting_visible(&state));

    // First click dismisses the greeting AND opens chat in same click.
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Open);
    assert!(state.greeting_dismissed);
    assert!(state.open);
    assert!(!state.settings_open);
    assert!(!state.collapsed);
    assert!(!greeting_visible(&state));

    // Chat open: click closes it.
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Close);
    assert!(!state.open);
    // Chat closed: mascot always reopens chat (no settings redirect,
    // no configured gate; send errors surface inside the chat).
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Open);
    assert!(state.open);
    assert!(!state.settings_open);
}

#[test]
fn mascot_click_closes_settings_and_opens_chat() {
    let mut state = AssistantState::default();
    state.greeting_dismissed = true;
    state.settings_open = true;
    state.settings_bootstrap_attempted = true;

    assert_eq!(
        on_mascot_clicked(&mut state),
        MascotClickAction::CloseSettingsAndOpen
    );
    assert!(!state.settings_open);
    assert!(state.open);
    // Closing the popup re-arms exactly one bootstrap on next open.
    assert!(!state.settings_bootstrap_attempted);

    // A second gear click focuses the open window instead of closing it.
    let mut state = AssistantState::default();
    state.settings_open = true;
    on_gear_clicked(&mut state);
    assert!(state.settings_open && state.settings_focus_requested);

    // Closing the window resets the gate too (and never opens chat).
    state.settings_bootstrap_attempted = true;
    close_settings_state(&mut state);
    assert!(!state.settings_open);
    assert!(!state.open);
    assert!(!state.settings_bootstrap_attempted);
}

#[test]
fn models_command_interception_is_exact() {
    assert!(is_models_command("/models"));
    assert!(is_models_command("  /models  "));
    assert!(is_models_command("/MODELS"));
    assert!(is_models_command("/Models"));
    assert!(!is_models_command("/models x"));
    assert!(!is_models_command("/modelsx"));
    assert!(!is_models_command("hello /models"));
    assert!(!is_models_command(""));
}

#[test]
fn bootstrap_rearms_once_on_server_start_transition() {
    // Attempted while stopped: stays attempted.
    assert!(bootstrap_attempt_after_frame(true, false, false));
    // false->true transition: re-arm once.
    assert!(!bootstrap_attempt_after_frame(true, false, true));
    // Already running: no repeated re-arm.
    assert!(bootstrap_attempt_after_frame(true, true, true));
    assert!(!bootstrap_attempt_after_frame(false, true, true));
    // true->false: attempted untouched.
    assert!(bootstrap_attempt_after_frame(true, true, false));
}

#[test]
fn opening_chat_or_settings_dismisses_the_greeting() {
    let mut state = AssistantState::default();
    state.greeting_dismissed = true;
    state.collapsed = true;
    on_mascot_clicked(&mut state);
    assert!(state.open && !state.collapsed && state.greeting_dismissed);

    let mut state = AssistantState::default();
    on_gear_clicked(&mut state);
    assert!(state.settings_open && state.greeting_dismissed);
    assert!(!greeting_visible(&state));

    // Defensive: the guard never overlaps chat/settings even unset.
    let mut state = AssistantState::default();
    state.open = true;
    assert!(!greeting_visible(&state));
    state.open = false;
    state.settings_open = true;
    assert!(!greeting_visible(&state));
}

#[test]
fn models_picker_closes_when_chat_closes_or_settings_opens() {
    // Picker open inside an open chat; mascot click closes the chat.
    let mut state = AssistantState::default();
    state.open = true;
    state.models_picker_open = true;
    state.settings_bootstrap_attempted = true;
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Close);
    assert!(!state.models_picker_open);
    assert!(!state.settings_bootstrap_attempted);
    // Closing the chat itself never refocuses the composer.
    assert!(!state.composer_refocus);

    // Reopening the chat must not resurrect the stale picker.
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Open);
    assert!(state.open);
    assert!(!state.models_picker_open);

    // Gear-opening settings clears the picker too.
    let mut state = AssistantState::default();
    state.open = true;
    state.models_picker_open = true;
    state.settings_bootstrap_attempted = true;
    on_gear_clicked(&mut state);
    assert!(state.settings_open);
    assert!(!state.models_picker_open);
    assert!(!state.settings_bootstrap_attempted);

    // Picker close with the chat open requests composer refocus
    // unconditionally (egui already surrendered field focus on
    // Enter/outside clicks, so prior-focus gating never fired).
    let mut state = AssistantState::default();
    state.open = true;
    state.models_picker_open = true;
    close_models_picker(&mut state);
    assert!(!state.models_picker_open);
    assert!(state.composer_refocus);
}

#[test]
fn models_suggestion_prefixes_and_dismissal() {
    for prefix in ["/", "/m", "/mo", "/mod", "/mode", "/model", "/models"] {
        assert!(models_suggestion_visible(prefix), "prefix {prefix}");
    }
    // Case-insensitive suggestion matching.
    for prefix in ["/M", "/Models", "/MODELS"] {
        assert!(
            models_suggestion_visible(prefix),
            "uppercase prefix {prefix}"
        );
    }
    for non_prefix in ["", "/modelsx", "/open", "hello /m", "models"] {
        assert!(
            !models_suggestion_visible(non_prefix),
            "non-prefix {non_prefix}"
        );
    }

    let mut state = AssistantState::default();
    state.input = "/m".to_string();
    assert!(models_suggestion_shown(&state));
    // Esc-dismissed for this exact text.
    state.models_suggestion_dismissed_for = Some("/m".to_string());
    assert!(!models_suggestion_shown(&state));
    // Typing more re-shows it.
    state.input = "/mo".to_string();
    assert!(models_suggestion_shown(&state));
    // Hidden while the picker itself is open.
    state.models_picker_open = true;
    assert!(!models_suggestion_shown(&state));

    // Dismiss -> clear input resets the marker -> retyping the same
    // text suggests again.
    let dismissed = Some("/m".to_string());
    assert_eq!(
        models_suggestion_dismissal_after_input(&dismissed, ""),
        None
    );
    assert_eq!(
        models_suggestion_dismissal_after_input(&dismissed, "  "),
        None
    );
    assert_eq!(
        models_suggestion_dismissal_after_input(&dismissed, "/mo"),
        dismissed
    );
    let mut state = AssistantState::default();
    state.input = "/m".to_string();
    state.models_suggestion_dismissed_for = models_suggestion_dismissal_after_input(&dismissed, "");
    assert!(models_suggestion_shown(&state));
}

#[test]
fn chat_bubble_height_compact_growing_and_capped() {
    let empty_h = chat_bubble_height(
        &[],
        false,
        false,
        false,
        false,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!((empty_h - 150.0).abs() < 0.01, "empty height {empty_h}");

    let one = [ChatMessage {
        role: Role::User,
        text: "hi".to_string(),
        streaming: false,
    }];
    let one_h = chat_bubble_height(
        &one,
        false,
        false,
        false,
        false,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!(one_h > empty_h, "grows with messages: {one_h} vs {empty_h}");

    // Picker / suggestion add their blocks.
    let picker_h = chat_bubble_height(
        &[],
        true,
        false,
        false,
        false,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!((picker_h - empty_h - MODELS_PICKER_RESERVE).abs() < 0.01);
    let suggestion_h = chat_bubble_height(
        &[],
        false,
        true,
        false,
        false,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!((suggestion_h - empty_h - MODELS_SUGGESTION_HEIGHT).abs() < 0.01);
    let permission_h = chat_bubble_height(
        &[],
        false,
        false,
        false,
        true,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!((permission_h - empty_h - PERMISSION_RESERVE).abs() < 0.01);

    // Hard cap even with everything present and a long history.
    let many: Vec<ChatMessage> = (0..30)
        .map(|_| ChatMessage {
            role: Role::Assistant,
            text: "word ".repeat(30),
            streaming: false,
        })
        .collect();
    let capped = chat_bubble_height(
        &many,
        true,
        true,
        true,
        true,
        true,
        true,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!((capped - BUBBLE_MAX_HEIGHT).abs() < 0.01, "cap {capped}");
    assert!(estimated_history_height(&many) > HISTORY_MAX_HEIGHT);

    // Picker-open cap: history allowance shrinks so the TOTAL still
    // respects the cap (fixed 90 + picker 196 + history 274 = 560).
    assert!(
        (history_allowance(
            &many,
            true,
            false,
            false,
            false,
            false,
            false,
            COMPOSER_MIN_HEIGHT,
            BUBBLE_MAX_HEIGHT,
            false
        ) - 274.0)
            .abs()
            < 0.01
    );
    let picker_capped = chat_bubble_height(
        &many,
        true,
        false,
        false,
        false,
        false,
        false,
        COMPOSER_MIN_HEIGHT,
        None,
    );
    assert!(
        (picker_capped - BUBBLE_MAX_HEIGHT).abs() < 0.01,
        "picker cap {picker_capped}"
    );
}

#[test]
fn resized_bubble_size_edges_anchors_and_clamps() {
    let cur = egui::vec2(400.0, 300.0);
    let big = egui::vec2(2000.0, 2000.0);

    // Top edge: up taller, down shorter (bottom anchored by placement).
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Top,
            egui::vec2(0.0, -50.0),
            TailSide::Right,
            big
        ),
        egui::vec2(400.0, 350.0)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Top,
            egui::vec2(0.0, 30.0),
            TailSide::Right,
            big
        ),
        egui::vec2(400.0, 270.0)
    );

    // Left-placed bubble (tail Right, right edge anchored): dragging
    // the left edge out grows, dragging the anchored right edge in
    // shrinks from the far side.
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Left,
            egui::vec2(-40.0, 0.0),
            TailSide::Right,
            big
        ),
        egui::vec2(440.0, 300.0)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Right,
            egui::vec2(40.0, 0.0),
            TailSide::Right,
            big
        ),
        egui::vec2(360.0, 300.0)
    );

    // Flipped bubble (tail Left, left edge anchored): right edge out grows.
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Right,
            egui::vec2(40.0, 0.0),
            TailSide::Left,
            big
        ),
        egui::vec2(440.0, 300.0)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::TopLeft,
            egui::vec2(-40.0, -50.0),
            TailSide::Left,
            big
        ),
        egui::vec2(360.0, 350.0)
    );

    // User bounds + window clamp.
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Top,
            egui::vec2(0.0, -5000.0),
            TailSide::Right,
            big
        ),
        egui::vec2(400.0, BUBBLE_USER_MAX_HEIGHT)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Left,
            egui::vec2(-5000.0, 0.0),
            TailSide::Right,
            big
        ),
        egui::vec2(BUBBLE_USER_MAX_WIDTH, 300.0)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::TopLeft,
            egui::vec2(-5000.0, -5000.0),
            TailSide::Right,
            egui::vec2(500.0, 400.0)
        ),
        egui::vec2(500.0, 400.0)
    );
    assert_eq!(
        resized_bubble_size(
            cur,
            ResizeEdge::Top,
            egui::vec2(0.0, 5000.0),
            TailSide::Right,
            big
        ),
        egui::vec2(400.0, BUBBLE_USER_MIN_HEIGHT)
    );

    // User height is a floor over the auto height.
    assert_eq!(
        chat_bubble_height(
            &[],
            false,
            false,
            false,
            false,
            false,
            false,
            COMPOSER_MIN_HEIGHT,
            Some(400.0)
        ),
        400.0
    );
    assert_eq!(
        chat_bubble_height(
            &[],
            false,
            false,
            false,
            false,
            false,
            false,
            COMPOSER_MIN_HEIGHT,
            Some(100.0)
        ),
        BUBBLE_USER_MIN_HEIGHT
    );
}

#[test]
fn composer_starts_single_line_and_grows_with_multiline_input_up_to_the_scroll_cap() {
    let ctx = egui::Context::default();
    rai_engine_ui::theme::apply(&ctx);
    let mut output = ctx.run_ui(egui::RawInput::default(), |_ui| {});
    output.textures_delta.clear();

    let base = composer_layout(&ctx, "", BUBBLE_WIDTH, false);
    assert!((base.block_height - COMPOSER_MIN_HEIGHT).abs() < 0.01);
    assert!((base.field_height - COMPOSER_FIELD_MIN_HEIGHT).abs() < 0.01);

    let one = composer_layout(&ctx, "hello", BUBBLE_WIDTH, false);
    assert!((one.block_height - base.block_height).abs() < 0.01);
    assert!((one.field_height - base.field_height).abs() < 0.01);

    let two = composer_layout(&ctx, "hello\nworld", BUBBLE_WIDTH, false);
    assert!(two.field_height > one.field_height);
    assert!(two.block_height > one.block_height);
    assert!(
        (two.block_height - base.block_height - (two.field_height - base.field_height)).abs()
            < 0.01
    );

    let many_lines = "line\n".repeat(20);
    let capped = composer_layout(&ctx, &many_lines, BUBBLE_WIDTH, false);
    assert!((capped.field_height - capped.field_max_height).abs() < 0.01);
    assert!(capped.field_height > two.field_height);
    assert!(capped.field_max_height > COMPOSER_FIELD_MIN_HEIGHT);

    // A narrower (busy) composer wraps text sooner than the idle one.
    let long_line = "word ".repeat(40);
    assert!(
        composer_layout(&ctx, &long_line, BUBBLE_WIDTH, true).field_height
            > composer_layout(&ctx, &long_line, BUBBLE_WIDTH, false).field_height
    );
}

#[test]
fn plain_enter_submits_but_shift_enter_does_not() {
    let key = |modifiers| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    assert!(plain_enter_pressed(&[key(egui::Modifiers::NONE)]));
    assert!(!plain_enter_pressed(&[key(egui::Modifiers::SHIFT)]));
    assert!(!plain_enter_pressed(&[]));
}

#[test]
fn bubble_user_size_survives_chat_close_reopen() {
    let mut state = AssistantState::default();
    state.bubble_user_size = Some(egui::vec2(520.0, 640.0));
    state.models_picker_open = true;
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Open);
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Close);
    assert!(!state.models_picker_open);
    assert_eq!(state.bubble_user_size, Some(egui::vec2(520.0, 640.0)));
    assert_eq!(on_mascot_clicked(&mut state), MascotClickAction::Open);
    assert_eq!(state.bubble_user_size, Some(egui::vec2(520.0, 640.0)));
}

#[test]
fn greeting_sits_left_of_the_spawn_corner() {
    let pet = rect(1776.0, 888.0, PET_SIZE, PET_SIZE);
    let content = rect(0.0, 0.0, 1920.0, 1080.0);
    let size = egui::vec2(GREETING_WIDTH, GREETING_HEIGHT);

    let (pos, tail) = greeting_pos(pet, size, content);

    assert_eq!(tail, TailSide::Right);
    assert!((pos.x + GREETING_WIDTH + BUBBLE_GAP - pet.left()).abs() < 0.01);
    // Vertically centered on the mascot, not bottom-aligned with it.
    assert!((pos.y + GREETING_HEIGHT * 0.5 - pet.center().y).abs() < 0.01);

    // Flipped to the right at the left edge, still centered.
    let pet = rect(20.0, 100.0, PET_SIZE, PET_SIZE);
    let (pos, tail) = greeting_pos(pet, size, content);
    assert_eq!(tail, TailSide::Left);
    assert!((pos.x - pet.right() - BUBBLE_GAP).abs() < 0.01);
    assert!((pos.y + GREETING_HEIGHT * 0.5 - pet.center().y).abs() < 0.01);
}

#[test]
fn bubble_sits_left_of_the_mascot_by_default() {
    let pet = rect(800.0, 600.0, PET_SIZE, PET_SIZE);
    let content = rect(0.0, 0.0, 1000.0, 800.0);

    let (pos, tail) = bubble_placement(pet, egui::vec2(BUBBLE_WIDTH, 400.0), content);

    assert_eq!(tail, TailSide::Right);
    assert!((pos.x + BUBBLE_WIDTH + BUBBLE_GAP - pet.left()).abs() < 0.01);
    assert!((pos.y + 400.0 - pet.bottom()).abs() < 0.01);
}

#[test]
fn bubble_flips_to_the_right_when_there_is_no_room_on_the_left() {
    let pet = rect(20.0, 100.0, PET_SIZE, PET_SIZE);
    let content = rect(0.0, 0.0, 1000.0, 800.0);

    let (pos, tail) = bubble_placement(pet, egui::vec2(BUBBLE_WIDTH, 300.0), content);

    assert_eq!(tail, TailSide::Left);
    assert!((pos.x - pet.right() - BUBBLE_GAP).abs() < 0.01);
}

#[test]
fn bubble_stays_inside_the_content_rect() {
    let pet = rect(900.0, 4.0, PET_SIZE, PET_SIZE);
    let content = rect(0.0, 0.0, 1000.0, 400.0);

    let (pos, _) = bubble_placement(pet, egui::vec2(BUBBLE_WIDTH, 280.0), content);

    assert!(pos.x >= content.left() + EDGE_MARGIN);
    assert!(pos.x + BUBBLE_WIDTH <= content.right() - EDGE_MARGIN);
    assert!(pos.y >= content.top() + EDGE_MARGIN);
    assert!(pos.y + 280.0 <= content.bottom() - EDGE_MARGIN);
}

#[test]
fn gear_overlaps_the_painted_artwork_not_the_allocation_corner() {
    let pet = rect(800.0, 600.0, PET_SIZE, PET_SIZE);
    let visual = visual_mascot_rect(pet);
    let gear = gear_rect(pet);

    // The gear circle crosses the painted artwork's south-east edge:
    // it overlaps the visual rect and protrudes past it, no floating gap.
    // Anchoring to the allocation corner fails both checks (that gear
    // rect sits fully past the visual rect's right/bottom edges).
    assert!(visual.intersects(gear));
    assert!(gear.right() > visual.right() && gear.bottom() > visual.bottom());
    assert!(gear.left() < visual.right() && gear.top() < visual.bottom());
    // Center pushed ~5.5px out along the SE diagonal past the painted
    // edge (visual center to gear center distance ~40px): the on-edge
    // placement (~34px) and the corner anchor (~89px) both fail this.
    let offset = gear.center() - visual.center();
    assert!(offset.x > 15.0 && offset.y > 15.0);
    assert!((offset.x - offset.y).abs() < 1.0);
    assert!((38.0..=42.0).contains(&offset.length()));
    // ~5.5px beyond the on-edge center (89.4, 85.7 relative at the current
    // PET_SIZE).
    let on_edge_center = egui::pos2(pet.left() + 89.4, pet.top() + 85.7);
    assert!((4.0..=6.5).contains(&(gear.center() - on_edge_center).length()));
    // Far from the allocation corner (pet corner inset 2px).
    let old_center = egui::pos2(pet.right() - 2.0, pet.bottom() - 2.0);
    assert!((gear.center() - old_center).length() > 35.0);
    // Still fully inside the allocation square after the outward
    // shift: no protruding strips to sense.
    assert!(pet.contains_rect(gear));
    // 22px button and ~16px glyph diameter: ~3px gray rim per side
    // (reverting to 24px/19.6px would leave only ~2.2px and fail here).
    assert!((gear.width() - 22.0).abs() < 0.01);
    assert!((GEAR_BUTTON_SIZE - GEAR_TOOTH_TIP_RADIUS * 2.0 - 6.0).abs() < 0.01);
}

#[test]
fn visual_bounds_match_the_png_alpha_bounds() {
    let pet = rect(0.0, 0.0, PET_SIZE, PET_SIZE);
    let visual = visual_mascot_rect(pet);

    // Intersection of the alpha (> 128) bounding boxes of the three
    // bundled poses, recomputed from the shipped PNG bytes.
    let (mut left, mut top, mut right, mut bottom) = (0.0f32, 0.0f32, 1.0f32, 1.0f32);
    for bytes in [IDLE_BYTES, THINKING_BYTES, POINTING_BYTES] {
        let image = image::load_from_memory(bytes).expect("bundled mascot pose");
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0, 0);
        for (x, y, pixel) in rgba.enumerate_pixels() {
            if pixel[3] > 128 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        left = left.max(min_x as f32 / width as f32);
        top = top.max(min_y as f32 / height as f32);
        right = right.min(max_x as f32 / width as f32);
        bottom = bottom.min(max_y as f32 / height as f32);
    }
    assert!((visual.min.x - left * PET_SIZE).abs() < 1.0);
    assert!((visual.min.y - top * PET_SIZE).abs() < 1.0);
    assert!((visual.max.x - right * PET_SIZE).abs() < 1.0);
    assert!((visual.max.y - bottom * PET_SIZE).abs() < 1.0);

    // SE ray exit of the idle pose from the visual center: the gear
    // center must sit 5px beyond that painted boundary, along the SE
    // diagonal (the on-edge placement and the corner anchor both fail).
    let image = image::load_from_memory(IDLE_BYTES).expect("bundled mascot pose");
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let center = visual.center();
    let center_px = (
        center.x / PET_SIZE * width as f32,
        center.y / PET_SIZE * height as f32,
    );
    let diag = std::f32::consts::FRAC_1_SQRT_2;
    let mut exit_px = center_px;
    let mut step = 0.0f32;
    while step < width as f32 {
        let x = (center_px.0 + step * diag).round() as i64;
        let y = (center_px.1 + step * diag).round() as i64;
        if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
            break;
        }
        if rgba.get_pixel(x as u32, y as u32)[3] > 128 {
            exit_px = (x as f32, y as f32);
        }
        step += 0.5;
    }
    let exit = egui::pos2(
        exit_px.0 / width as f32 * PET_SIZE,
        exit_px.1 / height as f32 * PET_SIZE,
    );
    let gear = gear_rect(pet);
    let expected = egui::pos2(exit.x + 5.0 * diag, exit.y + 5.0 * diag);
    assert!(
        (gear.center() - expected).length() < 1.5,
        "gear center {:?} must sit 5px beyond the painted SE boundary {:?}",
        gear.center(),
        expected
    );
    let outset = (gear.center() - exit).length();
    assert!(
        (4.0..=6.0).contains(&outset),
        "outset from the painted SE boundary must be 5px (within 4..=6), got {outset}"
    );
}

#[test]
fn mood_follows_busy_and_unread_answer() {
    let mut app = EditorApp::new(crate::editor::cli::Cli::default());
    assert_eq!(pet_mood(&app), PetMood::Idle);

    app.assistant.messages.push(ChatMessage {
        role: Role::Assistant,
        text: "hola".to_string(),
        streaming: false,
    });
    app.assistant.unread = true;
    assert_eq!(pet_mood(&app), PetMood::Pointing);

    app.assistant.open = true;
    assert_eq!(pet_mood(&app), PetMood::Idle);

    app.assistant.status = ChatStatus::Loading;
    assert_eq!(pet_mood(&app), PetMood::Thinking);
}

#[test]
fn connection_refresh_waits_for_interval_and_in_flight_completion() {
    let start = Instant::now();
    assert!(connection_refresh_due(None, false, start));
    assert!(!connection_refresh_due(None, true, start));
    assert!(!connection_refresh_due(
        Some(start),
        false,
        start + SETTINGS_CONNECTION_REFRESH - Duration::from_millis(1)
    ));
    assert!(connection_refresh_due(
        Some(start),
        false,
        start + SETTINGS_CONNECTION_REFRESH
    ));
    assert!(!connection_refresh_due(
        Some(start),
        true,
        start + SETTINGS_CONNECTION_REFRESH
    ));
}
