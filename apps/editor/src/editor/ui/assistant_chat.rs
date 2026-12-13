//! RAI-AGENT mascot, chat speech bubble and settings popup.
//!
//! The assistant floats over the editor as a pet: only the mascot is visible
//! until it is clicked, then a tailed speech bubble opens next to it. A small
//! round gear on the mascot artwork's bottom-right edge opens the settings popup
//! (model, OpenCode Go connection, login and server lifecycle). This mirrors
//! the old Electron overlay (mascot + speech bubble + thinking dots) with the
//! editor theme. The bubble and popup are [`egui::Area`]s, not modal windows,
//! so they float over the editor and follow the draggable mascot. Conversation
//! state, the backend boundary and the command catalog live in
//! `crate::editor::assistant`.

use std::path::Path;
use std::time::{Duration, Instant};

use egui::{Align, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use rai_engine_core::platform::OpenCodeUpdateStatus;

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::assistant::{AssistantState, ChatMessage, ChatStatus, Role};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

/// Size of the floating mascot.
const PET_SIZE: f32 = 128.0;
/// Gap between the mascot and its speech bubble.
const BUBBLE_GAP: f32 = 10.0;
/// Length of the speech bubble tail.
const TAIL_LENGTH: f32 = 10.0;
/// Width of the chat speech bubble.
const BUBBLE_WIDTH: f32 = 400.0;
/// Max history height inside the chat bubble; beyond it history scrolls.
const HISTORY_MAX_HEIGHT: f32 = 320.0;
/// History height with only the rich greeting shown (empty conversation:
/// 8px top space + up to 3 wrapped lines at ~17px + item spacing).
const HISTORY_EMPTY_HEIGHT: f32 = 60.0;
/// Hard cap for the total expanded bubble height.
const BUBBLE_MAX_HEIGHT: f32 = 560.0;
/// User-resize bounds for the chat bubble (edge dragging).
const BUBBLE_USER_MIN_WIDTH: f32 = 300.0;
const BUBBLE_USER_MAX_WIDTH: f32 = 640.0;
const BUBBLE_USER_MIN_HEIGHT: f32 = 180.0;
const BUBBLE_USER_MAX_HEIGHT: f32 = 800.0;
/// Header row height (bare icon buttons).
const BUBBLE_HEADER_HEIGHT: f32 = 22.0;
/// Height of the `/models` autocomplete suggestion row incl. spacing.
const MODELS_SUGGESTION_HEIGHT: f32 = 34.0;
/// Height of the bubble when only the header is visible.
const BUBBLE_COLLAPSED_HEIGHT: f32 = 52.0;
/// Size of the spawn greeting bubble beside the mascot (compact, comic).
const GREETING_WIDTH: f32 = 72.0;
const GREETING_HEIGHT: f32 = 36.0;
/// Inner margins of the greeting bubble (kept tight around the text).
const GREETING_MARGIN_X: f32 = 8.0;
const GREETING_MARGIN_Y: f32 = 4.0;
/// Distance kept between the pet/bubble and the editor edges.
const EDGE_MARGIN: f32 = 16.0;
/// Bottom offset of the unpinned spawn anchor: [`EDGE_MARGIN`] + 48px, so
/// the mascot spawns a little higher on screen while its right margin stays
/// at [`EDGE_MARGIN`]. Only the default anchor uses it; a pinned drag
/// position already inside the content rect keeps the EDGE_MARGIN clamp.
const PET_BOTTOM_MARGIN: f32 = EDGE_MARGIN + 48.0;
/// Frame inner margin of the bubble (also used to derive its content size).
const BUBBLE_MARGIN: f32 = 12.0;
/// Height reserved for a pending command confirmation card.
const PROPOSAL_RESERVE: f32 = 124.0;
/// Height reserved for the `/models` picker panel when open.
const MODELS_PICKER_RESERVE: f32 = 196.0;
/// Height reserved for the error banner.
const ERROR_RESERVE: f32 = 96.0;
/// Height reserved for the thinking line.
const THINKING_RESERVE: f32 = 22.0;
/// Size of the round gear button overlapped on the mascot artwork (small,
/// with the glyph filling most of the circle).
const GEAR_BUTTON_SIZE: f32 = 22.0;
/// How far beyond the ellipse-inscribed south-east boundary point the gear
/// center sits, along the south-east diagonal. The ellipse point itself is
/// ~2.5px beyond the measured alpha exit point, so this places the center
/// ~5.5px outside the painted idle edge while the 22px circle (radius 11px)
/// still crosses that edge with no floating gap.
const GEAR_EDGE_OUTSET: f32 = 3.0;
/// Solid gear glyph geometry inside the 22px circle (see
/// [`paint_filled_gear`]): tooth tips reach ~16px across, leaving a ~3px
/// rim of button showing around the icon on every side.
const GEAR_TOOTH_TIP_RADIUS: f32 = 8.0;
const GEAR_BODY_RADIUS: f32 = 5.6;
const GEAR_HOLE_RADIUS: f32 = 2.2;
/// Painted-artwork bounds inside the [`PET_SIZE`] square, as fractions of
/// the square. Measured by scanning the alpha channel (> 128) of the three
/// bundled poses: idle (0.204, 0.205)-(0.812, 0.754), thinking
/// (0.180, 0.146)-(0.916, 0.830) and pointing (0.154, 0.155)-(0.847, 0.803).
/// Their intersection is the idle bounds (the tightest pose), so one common
/// visual rect anchors the gear to every pose: the center ends up ~5px
/// outside the idle edge but still inside the larger thinking/pointing
/// edges, and within the gear radius of all three SE edges.
const VISUAL_MASCOT_LEFT: f32 = 0.2041;
const VISUAL_MASCOT_TOP: f32 = 0.2051;
const VISUAL_MASCOT_RIGHT: f32 = 0.8115;
const VISUAL_MASCOT_BOTTOM: f32 = 0.7539;
/// Width of the assistant settings popup.
const SETTINGS_WIDTH: f32 = 360.0;
/// Estimated height of the slimmed settings popup (title/X row 30 +
/// token label ~15 + field/Connect row 30 + stored-token hint ~28 over
/// 2 lines + login button 30 + frame margins 24 + ~5x6 item spacing),
/// used to place it next to the pet like the chat bubble.
const SETTINGS_HEIGHT_ESTIMATE: f32 = 210.0;
/// Delay after the visibility gate opens (engine `Ready` with no
/// OpenCode update running) before the mascot spawns at all: it is not
/// drawn (nor hit-tested) while the accumulated presented-frame time
/// stays below this.
const PET_SPAWN_DELAY: Duration = Duration::from_millis(2_000);
/// Mascot fade-in duration once the spawn delay has elapsed.
const PET_FADE_IN: Duration = Duration::from_millis(1_200);
/// Per-step cap for the accumulated spawn+fade: one presented frame may
/// advance it by at most this much, so a single long stall stretches the
/// spawn over several presented frames instead of skipping it (a huge
/// delta cannot jump past the spawn delay either). 50 ms is ~3 frames
/// at 60 fps, below egui's own 0.1 s animation clamp recommendation for
/// `stable_dt`, and leaves the 1.2 s fade at least twenty-four visible
/// steps even after an arbitrarily long freeze.
const PET_FADE_STEP_CAP: Duration = Duration::from_millis(50);
/// How often the launcher-written OpenCode update-status file may be
/// re-stat/re-read at most (the file mtime gates the actual read).
const OPENCODE_UPDATE_STATUS_REFRESH: Duration = Duration::from_secs(1);

const IDLE_BYTES: &[u8] = include_bytes!("../../../../../assets/RAI-AGENT.png");
const THINKING_BYTES: &[u8] = include_bytes!("../../../../../assets/RAI-AGENT-THINKING.png");
const POINTING_BYTES: &[u8] = include_bytes!("../../../../../assets/RAI-AGENT-POINTING.png");

/// Mascot pose, mirroring the three images of the old overlay FAB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PetMood {
    Idle,
    Thinking,
    Pointing,
}

/// Side of the bubble the tail grows from (towards the mascot).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TailSide {
    Left,
    Right,
}

fn pet_mood(app: &EditorApp) -> PetMood {
    if app.assistant.status.is_busy() {
        PetMood::Thinking
    } else if !app.assistant.open && (app.assistant.unread || !app.assistant.proposals.is_empty()) {
        PetMood::Pointing
    } else {
        PetMood::Idle
    }
}

fn mood_texture(state: &AssistantState, mood: PetMood) -> Option<&egui::TextureHandle> {
    match mood {
        PetMood::Idle => state.icon.as_ref(),
        PetMood::Thinking => state.icon_thinking.as_ref(),
        PetMood::Pointing => state.icon_pointing.as_ref(),
    }
}

fn ensure_mood_icon(ctx: &egui::Context, state: &mut AssistantState, mood: PetMood) {
    match mood {
        PetMood::Idle => ensure_icon(ctx, &mut state.icon, "rai_agent_pet_idle", IDLE_BYTES),
        PetMood::Thinking => {
            ensure_icon(
                ctx,
                &mut state.icon_thinking,
                "rai_agent_pet_thinking",
                THINKING_BYTES,
            );
        }
        PetMood::Pointing => {
            ensure_icon(
                ctx,
                &mut state.icon_pointing,
                "rai_agent_pet_pointing",
                POINTING_BYTES,
            );
        }
    }
}

/// Mascot visibility gate: the floating assistant (mascot, greeting,
/// bubble and settings) is painted only once the editor is `Ready` and
/// no OpenCode update is running per the launcher's status signal (a
/// fresh in-progress heartbeat). Absent, terminal (`ready`/`failed`) or
/// stale statuses all count as "no update running", so launching the
/// editor without the launcher shows the mascot as soon as it is ready.
fn assistant_pet_visible(
    status: EditorStatus,
    update: Option<OpenCodeUpdateStatus>,
    now_unix_ms: u64,
) -> bool {
    status == EditorStatus::Ready
        && !update.is_some_and(|status| status.is_fresh_in_progress(now_unix_ms))
}

/// Whether the mascot should be drawn at all for this accumulated
/// presented-frame time: only once the spawn delay has elapsed. Below
/// [`PET_SPAWN_DELAY`] the spawn sequence is still waiting, so the pet
/// area (artwork, gear hit-test, greeting and bubble) is skipped
/// entirely rather than drawn at alpha 0.
fn pet_spawn_visible(elapsed: Duration) -> bool {
    elapsed >= PET_SPAWN_DELAY
}

/// Fade-in alpha for the mascot artwork: 0 throughout the spawn delay
/// and at the exact delay boundary, smoothstep up to 1 at
/// `PET_SPAWN_DELAY + PET_FADE_IN` of accumulated presented-frame time,
/// clamped at 1 afterwards.
fn pet_fade_alpha(elapsed: Duration) -> f32 {
    let fade_elapsed = elapsed.saturating_sub(PET_SPAWN_DELAY);
    let t = (fade_elapsed.as_secs_f32() / PET_FADE_IN.as_secs_f32()).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Spawn/fade state transition (pure seam): returns the new accumulated
/// presented-frame elapsed time since the gate opened and the current
/// alpha ([`pet_fade_alpha`] of it; [`pet_spawn_visible`] decides whether
/// anything is drawn yet). Time accumulates from per-frame deltas capped
/// at [`PET_FADE_STEP_CAP`] per call and clamped to
/// `PET_SPAWN_DELAY + PET_FADE_IN`, never from a wall-clock origin, so a
/// stall between presented frames cannot skip the delay or the fade.
/// The first gate-open call only arms the accumulation at zero (alpha 0,
/// invisible): its delta belongs to frames presented before the gate
/// opened. A closed gate clears the accumulation, so reopening the gate
/// restarts the full spawn delay from 0.
fn pet_fade_state(
    fade_elapsed: Option<Duration>,
    gate_open: bool,
    frame_delta: Duration,
) -> (Option<Duration>, f32) {
    if !gate_open {
        return (None, 0.0);
    }
    match fade_elapsed {
        Some(elapsed) => {
            let advanced =
                (elapsed + frame_delta.min(PET_FADE_STEP_CAP)).min(PET_SPAWN_DELAY + PET_FADE_IN);
            (Some(advanced), pet_fade_alpha(advanced))
        }
        None => (Some(Duration::ZERO), 0.0),
    }
}

/// Refreshes the cached OpenCode update status at most once per
/// [`OPENCODE_UPDATE_STATUS_REFRESH`], and only re-reads the file when
/// its mtime changed since the last read (a deleted file re-reads as
/// "no update"). Never touches the file on throttled frames.
fn refresh_opencode_update_status_at(state: &mut AssistantState, now: Instant, path: &Path) {
    if state
        .opencode_update_status_checked_at
        .is_some_and(|checked| {
            now.saturating_duration_since(checked) < OPENCODE_UPDATE_STATUS_REFRESH
        })
    {
        return;
    }
    let already_checked = state.opencode_update_status_checked_at.is_some();
    state.opencode_update_status_checked_at = Some(now);
    let mtime = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok();
    if already_checked && mtime == state.opencode_update_status_mtime {
        return;
    }
    state.opencode_update_status_mtime = mtime;
    state.opencode_update_status = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| OpenCodeUpdateStatus::from_json(&text));
}

/// Draws the mascot, the chat bubble and (when open) the settings popup.
/// Called every frame: streaming continues even when the bubble is closed,
/// so reopening it shows the reply. Painting is gated on
/// [`assistant_pet_visible`] (engine ready, no OpenCode update running);
/// the auto-start, bootstrap and `poll()` above the gate always run, so
/// a hidden mascot never interrupts an in-flight turn.
/// Startup auto-start kick, fired once on the first frame (the binary is
/// placed next to the editor at build time by run.mjs/build-dist).
static SERVER_AUTO_STARTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    if !SERVER_AUTO_STARTED.swap(true, std::sync::atomic::Ordering::Relaxed)
        && plugin_runtime::assistant_installed()
        && !plugin_runtime::server_running()
    {
        plugin_runtime::start_server_async();
    }
    // Bootstrap (models + Go state) for whichever surface is open:
    // one fetch per opening (attempted gate), re-armed once when the
    // server transitions stopped->running while a surface is open.
    let running_now = plugin_runtime::server_running();
    app.assistant.settings_bootstrap_attempted = bootstrap_attempt_after_frame(
        app.assistant.settings_bootstrap_attempted,
        app.assistant.server_was_running,
        running_now,
    );
    app.assistant.server_was_running = running_now;
    if (app.assistant.settings_open || app.assistant.models_picker_open)
        && running_now
        && !app.assistant.settings_bootstrap_attempted
    {
        app.assistant.settings_bootstrap_attempted = true;
        plugins::action(app, "assistant_bootstrap", json!({}));
    }
    app.assistant.poll();
    if app.assistant.open {
        app.assistant.unread = false;
    }
    if app.assistant.status.is_busy() {
        // Streaming is driven by backend polls: keep frames coming while busy.
        ctx.request_repaint();
    }
    // Visibility gate (painting only): hidden until the engine is Ready
    // and no OpenCode update is running. Everything above (auto-start,
    // bootstrap, poll) already ran ungated this frame.
    let now = Instant::now();
    refresh_opencode_update_status_at(
        &mut app.assistant,
        now,
        &rai_engine_core::platform::opencode_update_status_path(),
    );
    let gate_open = assistant_pet_visible(
        app.status,
        app.assistant.opencode_update_status,
        rai_engine_core::platform::now_unix_ms(),
    );
    if gate_open {
        // Decode the current pose before the spawn sequence advances
        // below, so the PNG decode/resize cost is absorbed by the spawn
        // delay (the mascot is not drawn yet anyway) instead of eating
        // into the first presented fade frame. Runs on every gate-open
        // frame including during the delay; a no-op once loaded. Only
        // the current pose is preloaded (`pet_area` still ensures
        // whichever pose becomes current later, e.g.
        // thinking/pointing); preloading all three would decode two
        // unseen images on the gate-open frame.
        let mood = pet_mood(app);
        ensure_mood_icon(ctx, &mut app.assistant, mood);
    }
    // Presented-frame delta for the spawn+fade: egui's smoothed frame
    // time (`stable_dt` handles the first frame after a reactive-mode
    // sleep by falling back to `predicted_dt`), capped inside
    // `pet_fade_state`, so one long stall (scene load, first-frame
    // pipeline/texture work) advances the spawn by at most one capped
    // step instead of jumping straight past the delay to opaque.
    let stable_dt = ctx.input(|input| input.stable_dt);
    let frame_delta = if stable_dt.is_finite() && stable_dt > 0.0 {
        Duration::from_secs_f32(stable_dt)
    } else {
        Duration::ZERO
    };
    let (fade_elapsed, fade_alpha) =
        pet_fade_state(app.assistant.pet_fade_elapsed, gate_open, frame_delta);
    app.assistant.pet_fade_elapsed = fade_elapsed;
    if gate_open && fade_alpha < 1.0 {
        // While the spawn sequence is incomplete — throughout the spawn
        // delay (alpha stays 0) and the fade-in — keep frames coming so
        // the accumulation ticks even when the editor would otherwise
        // idle. Afterwards the completed mascot costs no extra repaint.
        ctx.request_repaint();
    }
    if !gate_open {
        return;
    }
    // Spawn delay not yet elapsed: draw nothing at all (no pet area, no
    // greeting or chat bubble, no settings popup, no hit-testing). The
    // preload above already ran, so its cost is absorbed by the wait.
    // Chat/settings stay reachable later exactly as before once the
    // mascot spawns; nothing here redesigns them.
    let spawn_visible = fade_elapsed.is_some_and(pet_spawn_visible);
    if !spawn_visible {
        return;
    }
    let pet = pet_area(ctx, app, fade_alpha);
    greeting_area(ctx, app, pet, fade_alpha);
    bubble_area(ctx, app, pet);
    if app.assistant.settings_open {
        settings_area(ctx, app, pet);
    }
}

/// The painted mascot artwork inside the allocation square (see the
/// `VISUAL_MASCOT_*` fractions for how this was measured). The square has
/// ~20% transparent padding on every side, so anchoring to the square
/// corner left the gear floating well away from the visible orb.
fn visual_mascot_rect(pet: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(
            pet.left() + pet.width() * VISUAL_MASCOT_LEFT,
            pet.top() + pet.height() * VISUAL_MASCOT_TOP,
        ),
        egui::pos2(
            pet.left() + pet.width() * VISUAL_MASCOT_RIGHT,
            pet.top() + pet.height() * VISUAL_MASCOT_BOTTOM,
        ),
    )
}

/// Gear rect overlapped on the artwork's south-east edge: the center sits
/// [`GEAR_EDGE_OUTSET`] beyond the 45-degree boundary point of the ellipse
/// inscribed in [`visual_mascot_rect`], along the SE diagonal. At
/// [`PET_SIZE`] the ellipse point is ~(91.1, 87.4) and the directly measured
/// alpha exit point of the idle pose is ~(89.2, 85.7) (~2.5px inside the
/// ellipse point), so the center lands at ~(93.2, 89.6): ~5.5px outside the
/// painted idle edge, yet the 22px circle still crosses it (and the
/// thinking/pointing edges, whose exits are within ~4px of the center).
/// Even shifted outward the gear rect ends at ~(104.2, 100.6), inside the
/// allocation square, so no protruding allocation strips are needed.
fn gear_rect(pet: egui::Rect) -> egui::Rect {
    let visual = visual_mascot_rect(pet);
    let center = visual.center();
    let semi_x = visual.width() * 0.5;
    let semi_y = visual.height() * 0.5;
    let diag = std::f32::consts::FRAC_1_SQRT_2;
    // Distance from the ellipse center to its edge along the SE diagonal.
    let ray = 1.0 / ((diag / semi_x).powi(2) + (diag / semi_y).powi(2)).sqrt();
    let along = ray + GEAR_EDGE_OUTSET;
    egui::Rect::from_center_size(
        egui::pos2(center.x + along * diag, center.y + along * diag),
        egui::vec2(GEAR_BUTTON_SIZE, GEAR_BUTTON_SIZE),
    )
}

/// Paints the settings gear as a solid white glyph (six-toothed disc with a
/// button-colored center hole) centered in the round gray button.
///
/// Hand-drawn because the pinned egui-phosphor 0.14 build only enables its
/// default `regular` feature (confirmed with `cargo tree`): there is no
/// compiled `fill` variant font to resolve a filled glyph from, and the
/// editor font setup registers only the regular outline font. Enabling
/// `fill` would require Cargo.toml and theme font changes outside this
/// file's scope, so the glyph is composed from filled shapes instead of
/// the outline `GEAR_SIX` character.
/// `alpha` fades the whole glyph (white teeth and the button-colored
/// center hole) together with the gear button around it.
fn paint_filled_gear(
    painter: &egui::Painter,
    center: egui::Pos2,
    button_fill: egui::Color32,
    alpha: f32,
) {
    let white = egui::Color32::WHITE.linear_multiply(alpha);
    painter.circle_filled(center, GEAR_BODY_RADIUS, white);
    let root_radius = GEAR_BODY_RADIUS - 0.8;
    let root_half_angle = 0.33f32;
    let tip_half_angle = 0.23f32;
    for tooth in 0..6 {
        let angle = -std::f32::consts::FRAC_PI_2 + tooth as f32 * std::f32::consts::TAU / 6.0;
        let polar = |radius: f32, offset: f32| {
            egui::pos2(
                center.x + radius * (angle + offset).cos(),
                center.y + radius * (angle + offset).sin(),
            )
        };
        painter.add(egui::Shape::convex_polygon(
            vec![
                polar(root_radius, -root_half_angle),
                polar(GEAR_TOOTH_TIP_RADIUS, -tip_half_angle),
                polar(GEAR_TOOTH_TIP_RADIUS, tip_half_angle),
                polar(root_radius, root_half_angle),
            ],
            white,
            egui::Stroke::NONE,
        ));
    }
    painter.circle_filled(center, GEAR_HOLE_RADIUS, button_fill.linear_multiply(alpha));
}

/// Floating mascot. Returns its on-screen rect so the bubble can attach to it.
/// `fade_alpha` (0..=1) fades the artwork, hover halo and gear in the
/// same paint pass; the greeting drawn by the caller fades with it, while
/// the bubble/settings drawn by the callers appear unfaded (a startup
/// state, normally closed at gate opening).
fn pet_area(ctx: &egui::Context, app: &mut EditorApp, fade_alpha: f32) -> egui::Rect {
    let mood = pet_mood(app);
    ensure_mood_icon(ctx, &mut app.assistant, mood);
    let texture = mood_texture(&app.assistant, mood).cloned();

    // fixed_pos is recomputed every frame: until the first drag ends the
    // anchor is the current window corner, so maximize-on-launch/resize
    // settles the mascot into the true corner (a one-time default_pos can
    // stick to the pre-maximize restore-size rect of the first frames).
    // movable(true) must follow fixed_pos (fixed_pos clears movable in
    // egui 0.36) or the drag would never register its movement.
    let anchor = pet_anchor(ctx.content_rect(), app.assistant.pet_pinned_pos);
    let area = egui::Area::new(egui::Id::new("editor_assistant_pet"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .movable(true)
        .sense(egui::Sense::click_and_drag())
        .show(ctx, |ui| {
            // Allocate exactly the mascot square. Even shifted outward, the
            // gear rect ends at ~(104, 101) inside this square, so no
            // protruding allocation is needed: clicks/drags on the gear are
            // handled by its own child response, and there are no invisible
            // strips past the right/bottom edges toggling the bubble.
            // Bubble placement below uses the mascot rect itself.
            let (pet_rect, _) =
                ui.allocate_exact_size(egui::vec2(PET_SIZE, PET_SIZE), egui::Sense::hover());
            let hovered = ui.rect_contains_pointer(pet_rect);
            if hovered || app.assistant.open {
                ui.painter().circle_filled(
                    pet_rect.center(),
                    PET_SIZE * 0.46,
                    theme::INFO.linear_multiply(0.10 * fade_alpha),
                );
            }
            let bob = if mood == PetMood::Thinking {
                let time = ui.input(|input| input.time) as f32;
                (time * 5.0).sin() * 2.0
            } else {
                0.0
            };
            let image_rect = pet_rect.translate(egui::vec2(0.0, bob));
            match &texture {
                Some(texture) => {
                    ui.painter().image(
                        texture.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE.linear_multiply(fade_alpha),
                    );
                }
                None => {
                    ui.painter().text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icons::ROBOT,
                        egui::FontId::proportional(PET_SIZE * 0.6),
                        theme::INFO.linear_multiply(fade_alpha),
                    );
                }
            }
            // Small round gray gear overlapped on the artwork's south-east
            // edge: opens the settings popup without toggling the chat
            // bubble. Its tooltip lives on this response (not the area
            // response, which covers the whole mascot including the gear).
            let gear_rect = gear_rect(image_rect);
            let mut gear_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(gear_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
            );
            let (_, gear_response) = gear_ui.allocate_exact_size(
                egui::vec2(GEAR_BUTTON_SIZE, GEAR_BUTTON_SIZE),
                egui::Sense::click(),
            );
            let gear_clicked = gear_response.clicked();
            let gear_hovered = gear_response.hovered();
            if gear_hovered {
                let _ = gear_response.on_hover_text(tr(app.cli.locale, "Assistant settings"));
            }
            let gear_fill = if gear_hovered {
                theme::SECONDARY_HOVER
            } else {
                theme::OUTLINE_SECONDARY
            };
            let painter = ui.painter();
            painter.circle_filled(
                gear_rect.center(),
                GEAR_BUTTON_SIZE * 0.5,
                gear_fill.linear_multiply(fade_alpha),
            );
            painter.circle_stroke(
                gear_rect.center(),
                GEAR_BUTTON_SIZE * 0.5,
                egui::Stroke::new(1.0, theme::BORDER.linear_multiply(fade_alpha)),
            );
            paint_filled_gear(painter, gear_rect.center(), gear_fill, fade_alpha);
            (pet_rect, gear_clicked, gear_hovered)
        });

    // Bubble/settings placement anchors to the mascot rect itself.
    let (rect, gear_clicked, gear_hovered) = area.inner;
    // Keep the last dragged rect in pet_pinned_pos (the single pinned
    // source): fixed_pos rewrites the Area pivot on the release frame too,
    // so pinning only at drag end would snap back to the corner. A plain
    // click never reaches dragged(), so it never pins.
    if area.response.dragged() {
        app.assistant.pet_pinned_pos = Some(rect.min);
    }
    if gear_clicked {
        on_gear_clicked(&mut app.assistant);
        return rect;
    }
    if gear_hovered {
        // Pointer is on the gear: its own response already carries the
        // settings tooltip, and the mascot toggle must not claim hover or
        // the click (a press released over the gear is not a bubble toggle).
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        return rect;
    }
    let response = area
        .response
        .on_hover_text(tr(app.cli.locale, "Open the assistant chat"));
    if response.hovered() {
        ctx.set_cursor_icon(if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::PointingHand
        });
    }
    if response.clicked() {
        on_mascot_clicked(&mut app.assistant);
    }
    rect
}

/// Mascot anchor: the pinned drag position once the user has dragged the
/// mascot, otherwise the bottom-right corner of the full editor window
/// (over the right sidebar, where the old sidebar assistant section used
/// to sit), not the engine viewport, raised by the extra bottom offset
/// ([`PET_BOTTOM_MARGIN`] instead of [`EDGE_MARGIN`] on the Y axis; the X
/// axis keeps [`EDGE_MARGIN`]). A pinned position is clamped inside
/// the content rect: a top-left saved with a smaller mascot (or before a
/// window shrink) must not leave the square partly off-screen, while any
/// position already inside is returned unchanged (it does not follow the
/// corner on resize). The clamp's top edge wins on tiny windows, so the
/// raised spawn never leaves the square above the content rect.
fn pet_anchor(content: egui::Rect, pinned_pos: Option<egui::Pos2>) -> egui::Pos2 {
    let corner = egui::pos2(
        content.right() - PET_SIZE - EDGE_MARGIN,
        content.bottom() - PET_SIZE - EDGE_MARGIN,
    );
    // Unpinned spawn: same right margin, but PET_BOTTOM_MARGIN from the
    // bottom edge. Through clamp_inside, tiny heights keep the top margin.
    let spawn = egui::pos2(corner.x, content.bottom() - PET_SIZE - PET_BOTTOM_MARGIN);
    let clamp_inside = |pos: egui::Pos2| {
        egui::pos2(
            pos.x.min(corner.x).max(content.left() + EDGE_MARGIN),
            pos.y.min(corner.y).max(content.top() + EDGE_MARGIN),
        )
    };
    match pinned_pos {
        Some(pos) => clamp_inside(pos),
        None => clamp_inside(spawn),
    }
}

/// Raw estimated history height (uncapped): greeting-only when empty,
/// ~46px per message plus ~17px per ~62-char line. Caps live in
/// [`history_allowance`], not here.
fn estimated_history_height(messages: &[ChatMessage]) -> f32 {
    if messages.is_empty() {
        return HISTORY_EMPTY_HEIGHT;
    }
    messages
        .iter()
        .map(|message| {
            let chars = message.text.chars().count().max(1) as f32;
            let lines = (chars / 62.0).ceil().max(1.0);
            46.0 + lines * 17.0
        })
        .sum()
}

/// Height of the optional blocks below the history (picker, suggestion,
/// proposal, error, thinking).
fn bubble_extras_height(
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_error: bool,
    loading: bool,
) -> f32 {
    let mut total = 0.0;
    if picker_open {
        total += MODELS_PICKER_RESERVE;
    }
    if suggestion_shown {
        total += MODELS_SUGGESTION_HEIGHT;
    }
    if has_proposal {
        total += PROPOSAL_RESERVE;
    }
    if has_error {
        total += ERROR_RESERVE;
    }
    if loading {
        total += THINKING_RESERVE;
    }
    total
}

/// Fixed (non-history, non-extras) height inside the bubble frame:
/// margins + header row + 4px space + composer block.
fn bubble_fixed_height() -> f32 {
    BUBBLE_MARGIN * 2.0 + BUBBLE_HEADER_HEIGHT + 4.0 + 40.0
}

/// History height allowed under an effective total height: the estimated
/// history shrunk by optional blocks and (in auto mode) the 320px history
/// cap, so the TOTAL respects the cap even with the picker open. A
/// user-sized bubble may exceed the history cap (that is its purpose).
/// Used by both the bubble size and the history ScrollArea.
fn history_allowance(
    messages: &[ChatMessage],
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_error: bool,
    loading: bool,
    effective_height: f32,
    user_sized: bool,
) -> f32 {
    let room = effective_height
        - bubble_fixed_height()
        - bubble_extras_height(
            picker_open,
            suggestion_shown,
            has_proposal,
            has_error,
            loading,
        );
    let cap = if user_sized {
        room
    } else {
        room.min(HISTORY_MAX_HEIGHT)
    };
    estimated_history_height(messages).min(cap.max(0.0))
}

/// Total expanded bubble height (frame margins included): fixed blocks +
/// history allowance + optional blocks. Without a user height this is
/// the auto height (capped at `BUBBLE_MAX_HEIGHT` by construction); with
/// one, the user height is a floor — auto-growth may reach it but the
/// bubble never shrinks below it while set (dragging down past the auto
/// height is a no-op visually; history scrolls instead).
fn chat_bubble_height(
    messages: &[ChatMessage],
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_error: bool,
    loading: bool,
    user_height: Option<f32>,
) -> f32 {
    let allowance = history_allowance(
        messages,
        picker_open,
        suggestion_shown,
        has_proposal,
        has_error,
        loading,
        BUBBLE_MAX_HEIGHT,
        false,
    );
    let auto = bubble_fixed_height()
        + allowance
        + bubble_extras_height(
            picker_open,
            suggestion_shown,
            has_proposal,
            has_error,
            loading,
        );
    match user_height {
        Some(height) => auto.max(height.clamp(BUBBLE_USER_MIN_HEIGHT, BUBBLE_USER_MAX_HEIGHT)),
        None => auto.min(BUBBLE_MAX_HEIGHT),
    }
}

/// Effective bubble size: user width wins when set (auto width is fixed),
/// user height is a floor over the auto height, both clamped inside the
/// window content rect (margins preserved).
fn effective_bubble_size(
    auto_height: f32,
    user_size: Option<egui::Vec2>,
    content: egui::Rect,
) -> egui::Vec2 {
    let width = user_size.map(|size| size.x).unwrap_or(BUBBLE_WIDTH);
    let height = match user_size {
        Some(size) => auto_height.max(size.y.clamp(BUBBLE_USER_MIN_HEIGHT, BUBBLE_USER_MAX_HEIGHT)),
        None => auto_height,
    };
    egui::vec2(
        width.min((content.width() - EDGE_MARGIN * 2.0).max(1.0)),
        height.min((content.height() - EDGE_MARGIN * 2.0).max(1.0)),
    )
}

/// Bubble edge/corner that can be dragged to resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    Top,
    Left,
    Right,
    TopLeft,
    TopRight,
}

impl ResizeEdge {
    fn cursor(self) -> egui::CursorIcon {
        match self {
            ResizeEdge::Top => egui::CursorIcon::ResizeNorth,
            ResizeEdge::Left => egui::CursorIcon::ResizeWest,
            ResizeEdge::Right => egui::CursorIcon::ResizeEast,
            ResizeEdge::TopLeft => egui::CursorIcon::ResizeNorthWest,
            ResizeEdge::TopRight => egui::CursorIcon::ResizeNorthEast,
        }
    }

    fn name(self) -> &'static str {
        match self {
            ResizeEdge::Top => "top",
            ResizeEdge::Left => "left",
            ResizeEdge::Right => "right",
            ResizeEdge::TopLeft => "top-left",
            ResizeEdge::TopRight => "top-right",
        }
    }
}

/// Hit strip for a resize edge: ~8px inside the frame border (14px
/// corners), so handles never cover content controls.
fn resize_strip(rect: egui::Rect, edge: ResizeEdge) -> egui::Rect {
    const S: f32 = 8.0;
    const C: f32 = 14.0;
    match edge {
        ResizeEdge::Top => egui::Rect::from_min_max(
            egui::pos2(rect.left() + C, rect.top()),
            egui::pos2(rect.right() - C, rect.top() + S),
        ),
        ResizeEdge::Left => egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + C),
            egui::pos2(rect.left() + S, rect.bottom()),
        ),
        ResizeEdge::Right => egui::Rect::from_min_max(
            egui::pos2(rect.right() - S, rect.top() + C),
            egui::pos2(rect.right(), rect.bottom()),
        ),
        ResizeEdge::TopLeft => egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top()),
            egui::pos2(rect.left() + C, rect.top() + C),
        ),
        ResizeEdge::TopRight => egui::Rect::from_min_max(
            egui::pos2(rect.right() - C, rect.top()),
            egui::pos2(rect.right(), rect.top() + C),
        ),
    }
}

/// Pure resize math: a drag delta applied to `current` on `edge`, with
/// the mascot-facing side anchored by the tail side (placement recomputes
/// position from size, so the anchored edge stays on the tail side).
/// Result clamped to user bounds and the window (`max_size`).
fn resized_bubble_size(
    current: egui::Vec2,
    edge: ResizeEdge,
    delta: egui::Vec2,
    tail: TailSide,
    max_size: egui::Vec2,
) -> egui::Vec2 {
    let mut size = current;
    if matches!(
        edge,
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
    ) {
        size.y -= delta.y;
    }
    if matches!(
        edge,
        ResizeEdge::Left | ResizeEdge::Right | ResizeEdge::TopLeft | ResizeEdge::TopRight
    ) {
        let grow = match tail {
            TailSide::Right => -delta.x,
            TailSide::Left => delta.x,
        };
        size.x += grow;
    }
    let max_w = BUBBLE_USER_MAX_WIDTH
        .min(max_size.x)
        .max(BUBBLE_USER_MIN_WIDTH);
    let max_h = BUBBLE_USER_MAX_HEIGHT
        .min(max_size.y)
        .max(BUBBLE_USER_MIN_HEIGHT);
    egui::vec2(
        size.x.clamp(BUBBLE_USER_MIN_WIDTH, max_w),
        size.y.clamp(BUBBLE_USER_MIN_HEIGHT, max_h),
    )
}

/// True while the `/models` autocomplete suggestion should be visible:
/// input is a non-empty (case-insensitive) prefix of "/models", not
/// Esc-dismissed for this exact text, and the picker is not already open.
fn models_suggestion_shown(state: &AssistantState) -> bool {
    !state.models_picker_open
        && models_suggestion_visible(&state.input)
        && state.models_suggestion_dismissed_for.as_deref() != Some(state.input.trim())
}

/// Pure prefix test for the autocomplete suggestion (unit-tested).
fn models_suggestion_visible(input: &str) -> bool {
    let trimmed = input.trim().to_ascii_lowercase();
    !trimmed.is_empty() && "/models".starts_with(&trimmed)
}

/// Esc-dismissal marker after an input change: cleared when the trimmed
/// input becomes empty (retyping the same text suggests again).
fn models_suggestion_dismissal_after_input(
    dismissed_for: &Option<String>,
    input: &str,
) -> Option<String> {
    if input.trim().is_empty() {
        None
    } else {
        dismissed_for.clone()
    }
}

/// Top-left corner and tail side of the bubble for a given mascot rect.
///
/// The bubble prefers the left of the mascot and flips to its right when the
/// pet has been dragged to the left edge. It is clamped to the content rect.
fn bubble_placement(
    pet: egui::Rect,
    size: egui::Vec2,
    content: egui::Rect,
) -> (egui::Pos2, TailSide) {
    let fits_left = pet.left() - size.x - BUBBLE_GAP >= content.left() + EDGE_MARGIN;
    let fits_right = pet.right() + BUBBLE_GAP + size.x <= content.right() - EDGE_MARGIN;
    let (x, tail) = if fits_left {
        (pet.left() - size.x - BUBBLE_GAP, TailSide::Right)
    } else if fits_right {
        (pet.right() + BUBBLE_GAP, TailSide::Left)
    } else {
        (
            (pet.left() - size.x - BUBBLE_GAP)
                .max(content.left() + EDGE_MARGIN)
                .min(content.right() - size.x - EDGE_MARGIN),
            TailSide::Right,
        )
    };
    let y = (pet.bottom() - size.y)
        .min(content.bottom() - size.y - EDGE_MARGIN)
        .max(content.top() + EDGE_MARGIN);
    (egui::pos2(x, y), tail)
}

/// Greeting placement: same side/flip as the chat bubble, but vertically
/// centered on the mascot rect (the visual orb's center Y), clamped only
/// at the content edges.
fn greeting_pos(pet: egui::Rect, size: egui::Vec2, content: egui::Rect) -> (egui::Pos2, TailSide) {
    let (pos, tail) = bubble_placement(pet, size, content);
    let y = (pet.center().y - size.y * 0.5)
        .max(content.top() + EDGE_MARGIN)
        .min(content.bottom() - size.y - EDGE_MARGIN);
    (egui::pos2(pos.x, y), tail)
}

/// Bootstrap re-arm rule: the false->true server transition within an
/// opening clears the attempted gate exactly once.
fn bootstrap_attempt_after_frame(attempted: bool, was_running: bool, running: bool) -> bool {
    if running && !was_running {
        false
    } else {
        attempted
    }
}

/// Composer interception: only the exact `/models` command (case-
/// insensitive, like the suggestion) opens the picker; anything else,
/// incl. `/models <text>`, is a normal prompt.
fn is_models_command(input: &str) -> bool {
    input.trim().eq_ignore_ascii_case("/models")
}

/// Spawn greeting is shown until dismissed and never overlaps the chat
/// bubble or the settings popup.
fn greeting_visible(state: &AssistantState) -> bool {
    !state.greeting_dismissed && !state.open && !state.settings_open
}

/// Closes the `/models` picker and re-arms its one-shot bootstrap for
/// the next opening. Every chat-close / settings-open transition calls
/// this so a stale picker never resurrects with a consumed gate.
fn close_models_picker(state: &mut AssistantState) {
    state.models_picker_open = false;
    state.settings_bootstrap_attempted = false;
    // Picker closed while the chat stays open: hand focus back to the
    // composer unconditionally (egui already surrendered it on Enter /
    // outside clicks, so gating on prior focus would never fire).
    // Closing the chat itself sets open=false first, so it never refocuses.
    if state.open {
        state.composer_refocus = true;
    }
}

/// Outcome of a mascot click (see [`on_mascot_clicked`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MascotClickAction {
    Open,
    Close,
    CloseSettingsAndOpen,
}

/// Mascot click = chat entry point, always (no configured gate; the send
/// path surfaces its own errors in chat): greeting visible -> dismiss +
/// open chat; chat open -> close chat; settings open -> close settings
/// and open chat; otherwise open chat.
fn on_mascot_clicked(state: &mut AssistantState) -> MascotClickAction {
    if greeting_visible(state) {
        state.greeting_dismissed = true;
        state.open = true;
        state.collapsed = false;
        return MascotClickAction::Open;
    }
    if state.open {
        state.open = false;
        close_models_picker(state);
        return MascotClickAction::Close;
    }
    if state.settings_open {
        state.settings_open = false;
        close_models_picker(state);
        state.open = true;
        state.collapsed = false;
        state.greeting_dismissed = true;
        return MascotClickAction::CloseSettingsAndOpen;
    }
    state.open = true;
    state.collapsed = false;
    state.greeting_dismissed = true;
    MascotClickAction::Open
}

/// Gear click: toggles the settings popup; opening it also dismisses the
/// greeting permanently. Closing it resets the per-open bootstrap gate.
fn on_gear_clicked(state: &mut AssistantState) {
    state.settings_open = !state.settings_open;
    if state.settings_open {
        state.greeting_dismissed = true;
        close_models_picker(state);
    } else {
        state.settings_bootstrap_attempted = false;
    }
}

/// Small white comic greeting bubble left of the mascot (same side/flip
/// as the chat bubble, vertically centered on it). Anchored to the mascot
/// rect, so it follows drags and the unpinned spawn anchor. Clicking it
/// dismisses. `fade_alpha` (0..=1) fades the bubble fill, border, tail
/// and text together with the mascot artwork.
fn greeting_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect, fade_alpha: f32) {
    if !greeting_visible(&app.assistant) {
        return;
    }
    let locale = app.cli.locale;
    let size = egui::vec2(GREETING_WIDTH, GREETING_HEIGHT);
    let (pos, tail) = greeting_pos(pet, size, ctx.content_rect());

    let response = egui::Area::new(egui::Id::new("editor_assistant_greeting"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .movable(false)
        .sense(egui::Sense::click())
        .show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(egui::Color32::WHITE.linear_multiply(fade_alpha))
                .stroke(egui::Stroke::new(
                    1.5,
                    theme::BORDER.linear_multiply(fade_alpha),
                ))
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(
                    GREETING_MARGIN_X as i8,
                    GREETING_MARGIN_Y as i8,
                ))
                .show(ui, |ui| {
                    // Reserve the exact inner box so the frame is the
                    // greeting size; the text itself is painted below.
                    ui.allocate_exact_size(
                        egui::vec2(
                            GREETING_WIDTH - GREETING_MARGIN_X * 2.0,
                            GREETING_HEIGHT - GREETING_MARGIN_Y * 2.0,
                        ),
                        egui::Sense::hover(),
                    );
                });
            let rect = frame.response.rect;
            // Painted (not a label) so the text box centers on the bubble
            // rect instead of hanging from the content area's top edge.
            // rai-bold is the theme's real bold font (RichText::strong only
            // brightens the color in egui).
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr(locale, "Hi!"),
                egui::FontId::new(16.0, egui::FontFamily::Name("rai-bold".into())),
                egui::Color32::BLACK.linear_multiply(fade_alpha),
            );
            let tip_y = pet.center().y.clamp(rect.top() + 9.0, rect.bottom() - 9.0);
            speech_tail(
                ui.painter(),
                rect,
                tip_y,
                tail,
                egui::Color32::WHITE.linear_multiply(fade_alpha),
                fade_alpha,
            );
        });
    if response.response.clicked() {
        app.assistant.greeting_dismissed = true;
    }
}

fn bubble_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
    if !app.assistant.open {
        return;
    }
    let locale = app.cli.locale;
    let collapsed = app.assistant.collapsed;
    let content = ctx.content_rect();
    let user_size = app.assistant.bubble_user_size;
    let height = if collapsed {
        BUBBLE_COLLAPSED_HEIGHT
    } else {
        chat_bubble_height(
            &app.assistant.messages,
            app.assistant.models_picker_open,
            models_suggestion_shown(&app.assistant),
            !app.assistant.proposals.is_empty(),
            matches!(app.assistant.status, ChatStatus::Error(_)),
            matches!(app.assistant.status, ChatStatus::Loading),
            user_size.map(|size| size.y),
        )
    };
    let size = effective_bubble_size(height, user_size, content);
    let (pos, tail) = bubble_placement(pet, size, content);

    egui::Area::new(egui::Id::new("editor_assistant_bubble"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .movable(false)
        .show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(egui::Color32::WHITE)
                .stroke(egui::Stroke::new(1.5, theme::BORDER))
                .corner_radius(14)
                .inner_margin(egui::Margin::same(BUBBLE_MARGIN as i8))
                .show(ui, |ui| {
                    ui.set_width(size.x - BUBBLE_MARGIN * 2.0);
                    ui.set_height(size.y - BUBBLE_MARGIN * 2.0);
                    // White-bubble scope: light visuals so default widget
                    // text, inputs and scrollbars read dark-on-white. The
                    // settings popup keeps the dark theme (own scope).
                    ui.scope(|ui| {
                        ui.style_mut().visuals = egui::Visuals::light();
                        body(ui, app, locale, collapsed, size.y, user_size.is_some());
                    });
                });
            let rect = frame.response.rect;
            let tip_y = pet
                .center()
                .y
                .clamp(rect.top() + 22.0, rect.bottom() - 22.0);
            speech_tail(ui.painter(), rect, tip_y, tail, egui::Color32::WHITE, 1.0);
            // Edge resize handles: invisible strips over the frame border,
            // click+drag sense without the focusable bit (never steals
            // composer focus), corners last so they win their zones.
            let max_size = egui::vec2(
                (content.width() - EDGE_MARGIN * 2.0).max(1.0),
                (content.height() - EDGE_MARGIN * 2.0).max(1.0),
            );
            for edge in [
                ResizeEdge::Top,
                ResizeEdge::Left,
                ResizeEdge::Right,
                ResizeEdge::TopLeft,
                ResizeEdge::TopRight,
            ] {
                let response = ui.interact(
                    resize_strip(rect, edge),
                    egui::Id::new(("editor_assistant_bubble_resize", edge.name())),
                    egui::Sense::CLICK | egui::Sense::DRAG,
                );
                if response.hovered() {
                    ctx.set_cursor_icon(edge.cursor());
                }
                if response.dragged() {
                    app.assistant.bubble_user_size = Some(resized_bubble_size(
                        size,
                        edge,
                        response.drag_delta(),
                        tail,
                        max_size,
                    ));
                }
            }
        });
}

/// Settings popup opened from the mascot gear. Anchored where the chat
/// bubble sits (left of the pet), drawn last so it stays on top. Opening
/// it never downloads or installs anything: the binary ships next to the
/// editor (build time) and the server auto-starts at editor startup.
fn settings_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
    let locale = app.cli.locale;
    let size = egui::vec2(SETTINGS_WIDTH, SETTINGS_HEIGHT_ESTIMATE);
    let (pos, _) = bubble_placement(pet, size, ctx.content_rect());
    egui::Area::new(egui::Id::new("editor_assistant_settings"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .movable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::PANEL_BG)
                .stroke(egui::Stroke::new(1.5, theme::BORDER))
                .corner_radius(14)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(SETTINGS_WIDTH - BUBBLE_MARGIN * 2.0);
                    settings_body(ui, app, locale);
                });
        });
}

fn settings_body(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.horizontal(|ui| {
        ui_kit::modal_title(ui, tr(locale, "Assistant settings"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui_kit::icon_action(ui, icons::X, 22.0, theme::TEXT, tr(locale, "Close")) {
                app.assistant.settings_open = false;
                app.assistant.settings_bootstrap_attempted = false;
            }
        });
    });
    ui.add_space(6.0);
    connection_section(ui, app, locale);
    if app.assistant.settings_busy {
        ui.add_space(6.0);
        ui_kit::inline_loader(ui, tr(locale, "Loading…"));
    }
    if let Some(error) = &app.assistant.settings_error {
        ui.add_space(6.0);
        ui.label(RichText::new(error).size(11.0).color(theme::DANGER));
    }
}

fn connection_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let running = plugin_runtime::server_running();
    let busy = app.assistant.settings_busy;
    if app.assistant.settings_go_connected {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("OpenCode Go")
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::CHECK_CIRCLE,
                    tr(locale, "Connected")
                ))
                .size(11.0)
                .color(theme::SUCCESS),
            );
            if ui_kit::modal_button(
                ui,
                icons::X,
                tr(locale, "Disconnect"),
                ModalButtonStyle::Secondary,
                110.0,
                running && !busy,
            ) {
                plugins::action(app, "disconnect_go", json!({}));
            }
        });
    } else {
        ui.label(
            RichText::new(tr(locale, "OpenCode Go token"))
                .size(12.0)
                .color(theme::TEXT_MUTED),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // No password variant exists in the widget catalog: mirror the
            // old panel's password field, sized to the remaining row width
            // and matched to the 30px Connect button height, with a solid
            // visible border (OUTLINE_SECONDARY reads on the dark popup).
            let width = (ui.available_width() - 92.0).max(110.0);
            egui::Frame::new()
                .fill(theme::INPUT_BG)
                .stroke(egui::Stroke::new(1.5, theme::OUTLINE_SECONDARY))
                .corner_radius(6)
                .inner_margin(egui::Margin::same(0))
                .show(ui, |ui| {
                    ui.add_sized(
                        [width, 30.0],
                        egui::TextEdit::singleline(&mut app.assistant.settings_token)
                            .password(true)
                            .background_color(theme::INPUT_BG)
                            .margin(egui::Margin::symmetric(8, 4))
                            .hint_text(tr(locale, "Paste your OpenCode Go API key"))
                            .desired_width(width),
                    );
                });
            if ui_kit::modal_button(
                ui,
                icons::PLUG,
                tr(locale, "Connect"),
                ModalButtonStyle::Primary,
                84.0,
                running && !busy && app.assistant.settings_token.trim().len() >= 8,
            ) {
                let key = app.assistant.settings_token.trim().to_string();
                plugins::action(app, "connect_go", json!({ "api_key": key }));
            }
        });
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "The token is stored in the isolated OpenCode profile, never in RAI-ENGINE.",
        ))
        .size(11.0)
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(6.0);
    if ui_kit::modal_button(
        ui,
        icons::LINK,
        tr(locale, "Connect OpenCode account"),
        ModalButtonStyle::Primary,
        ui.available_width(),
        running && !busy,
    ) {
        plugins::action(app, "start_login", json!({}));
    }
}

/// Rounded tail joining the bubble with the mascot, like the CSS overlay's
/// rotated square/triangle. Painted after the frame so it covers its border.
fn speech_tail(
    painter: &egui::Painter,
    rect: egui::Rect,
    tip_y: f32,
    side: TailSide,
    fill: egui::Color32,
    alpha: f32,
) {
    let (base_x, direction) = match side {
        TailSide::Right => (rect.right(), 1.0),
        TailSide::Left => (rect.left(), -1.0),
    };
    let top = egui::pos2(base_x - direction * 2.0, tip_y - 9.0);
    let bottom = egui::pos2(base_x - direction * 2.0, tip_y + 9.0);
    let tip = egui::pos2(base_x + direction * TAIL_LENGTH, tip_y);
    painter.add(egui::Shape::convex_polygon(
        vec![top, bottom, tip],
        fill,
        egui::Stroke::NONE,
    ));
    let stroke = egui::Stroke::new(1.5, theme::BORDER.linear_multiply(alpha));
    painter.line_segment([top, tip], stroke);
    painter.line_segment([bottom, tip], stroke);
}

fn body(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    locale: Locale,
    collapsed: bool,
    effective_height: f32,
    user_sized: bool,
) {
    header(ui, app, locale, collapsed);
    if collapsed {
        return;
    }
    ui.add_space(4.0);

    history(ui, app, locale, effective_height, user_sized);
    proposal_card(ui, app, locale);
    error_banner(ui, app, locale);
    if matches!(app.assistant.status, ChatStatus::Loading) {
        thinking(ui, locale);
    }
    models_picker(ui, app, locale);
    composer(ui, app, locale);
}

fn header(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, collapsed: bool) {
    // Bare icon buttons only (no title, no backend marker, no containers),
    // in a slim horizontal row snug in the bubble's top-right corner. The
    // horizontal wrapper is load-bearing: a bare right-to-left with_layout
    // would center the buttons in the full remaining height.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui_kit::icon_action(
                ui,
                icons::X,
                22.0,
                theme::TEXT_ON_WHITE,
                tr(locale, "Close"),
            ) {
                app.assistant.open = false;
                close_models_picker(&mut app.assistant);
            }
            let (icon, hint) = if collapsed {
                (icons::CARET_UP, "Expand")
            } else {
                (icons::CARET_DOWN, "Collapse")
            };
            if ui_kit::icon_action(ui, icon, 22.0, theme::TEXT_ON_WHITE, tr(locale, hint)) {
                app.assistant.collapsed = !collapsed;
            }
            if !app.assistant.messages.is_empty()
                && !app.assistant.status.is_busy()
                && ui_kit::icon_action(
                    ui,
                    icons::TRASH,
                    22.0,
                    theme::TEXT_ON_WHITE,
                    tr(locale, "Clear conversation"),
                )
            {
                app.assistant.messages.clear();
            }
        });
    });
}

fn history(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    locale: Locale,
    effective_height: f32,
    user_sized: bool,
) {
    egui::ScrollArea::vertical()
        .id_salt("editor_assistant_history")
        .max_height(history_allowance(
            &app.assistant.messages,
            app.assistant.models_picker_open,
            models_suggestion_shown(&app.assistant),
            !app.assistant.proposals.is_empty(),
            matches!(app.assistant.status, ChatStatus::Error(_)),
            matches!(app.assistant.status, ChatStatus::Loading),
            effective_height,
            user_sized,
        ))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if app.assistant.messages.is_empty() {
                empty_state(ui, locale);
                return;
            }
            for message in &app.assistant.messages {
                bubble(ui, message, locale);
            }
        });
}

fn empty_state(ui: &mut egui::Ui, locale: Locale) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Hi! I'm RAI-AGENT, your AI assistant. Feel free to ask me anything about the engine.",
        ))
        .size(13.0)
        .strong()
        .color(theme::TEXT_ON_WHITE),
    );
}

fn bubble(ui: &mut egui::Ui, message: &ChatMessage, locale: Locale) {
    let (icon, accent, fill) = match message.role {
        Role::User => (icons::USER, theme::INFO_ON_WHITE, theme::BUBBLE_USER_BG),
        Role::Assistant => (icons::ROBOT, theme::SUCCESS, theme::BUBBLE_ASSISTANT_BG),
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(11.0).color(accent));
                let author = if message.role == Role::User {
                    tr(locale, "You")
                } else {
                    "RAI-AGENT"
                };
                ui.label(RichText::new(author).size(10.0).strong().color(accent));
                if message.streaming {
                    ui.add(egui::Spinner::new().size(9.0));
                }
            });
            ui.label(
                RichText::new(message.display_text())
                    .size(12.5)
                    .color(theme::TEXT_ON_WHITE),
            );
        });
    ui.add_space(4.0);
}

fn thinking(ui: &mut egui::Ui, locale: Locale) {
    ui.ctx().request_repaint();
    let time = ui.input(|input| input.time) as f32;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(locale, "Thinking…"))
                .size(11.0)
                .color(theme::TEXT_ON_WHITE_MUTED),
        );
        for index in 0..3 {
            let phase = ((time * 3.2 - index as f32 * 0.28).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            ui.label(
                RichText::new(icons::CIRCLE)
                    .size(8.0)
                    .color(theme::INFO.linear_multiply(0.25 + 0.75 * phase)),
            );
        }
    });
}

fn proposal_card(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let Some(command) = app.assistant.proposals.front().cloned() else {
        return;
    };
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::BUBBLE_WARNING_BG)
        .stroke(egui::Stroke::new(1.0, theme::WARNING_ON_WHITE))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::WARNING)
                        .size(12.0)
                        .color(theme::WARNING_ON_WHITE),
                );
                ui.label(
                    RichText::new(tr(locale, "The assistant wants to run a command"))
                        .size(11.0)
                        .strong()
                        .color(theme::WARNING_ON_WHITE),
                );
            });
            ui.label(
                RichText::new(command.label(locale))
                    .size(12.5)
                    .color(theme::TEXT_ON_WHITE),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui_kit::modal_button(
                    ui,
                    icons::PLAY,
                    tr(locale, "Run"),
                    ModalButtonStyle::Primary,
                    110.0,
                    true,
                ) {
                    let result = command.apply(app);
                    app.assistant.proposals.pop_front();
                    match result {
                        Ok(()) => {
                            app.push_log(format!("[RAI-AGENT] {}", command.label(locale)), false);
                        }
                        Err(error) => {
                            app.push_log(
                                format!("[RAI-AGENT] {}: {error}", tr(locale, "Command failed")),
                                true,
                            );
                        }
                    }
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Cancel"),
                    ModalButtonStyle::Secondary,
                    110.0,
                    true,
                ) {
                    app.assistant.proposals.pop_front();
                }
            });
        });
}

fn error_banner(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let ChatStatus::Error(error) = &app.assistant.status else {
        return;
    };
    let error = error.clone();
    egui::Frame::new()
        .fill(theme::BUBBLE_ERROR_BG)
        .stroke(egui::Stroke::new(1.0, theme::DANGER_ON_WHITE))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(locale, "The assistant failed"))
                    .size(11.0)
                    .strong()
                    .color(theme::DANGER_ON_WHITE),
            );
            ui.label(RichText::new(error).size(11.0).color(theme::TEXT_ON_WHITE));
            if ui_kit::modal_button(
                ui,
                icons::X,
                tr(locale, "Dismiss"),
                ModalButtonStyle::Secondary,
                110.0,
                true,
            ) {
                app.assistant.dismiss_error();
            }
        });
}

/// `/models` picker panel above the composer: Automatic first, then the
/// bootstrap catalog. Selecting persists via the existing set_model
/// action and closes the picker (reopening refetches once, gated in
/// `show`). Fetch states are explicit: stopped / loading / error / empty.
fn models_picker(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    if !app.assistant.models_picker_open {
        return;
    }
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::BUBBLE_ASSISTANT_BG)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(locale, "Select model"))
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT_ON_WHITE),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui_kit::solid_icon_button_click(
                        ui,
                        icons::X,
                        tr(locale, "Close"),
                        theme::ACCENT,
                        true,
                    ) {
                        close_models_picker(&mut app.assistant);
                    }
                });
            });
            ui.add_space(4.0);
            if !plugin_runtime::server_running() {
                ui.label(
                    RichText::new(tr(locale, "OpenCode server is not running."))
                        .size(11.0)
                        .color(theme::TEXT_ON_WHITE_MUTED),
                );
                return;
            }
            if app.assistant.settings_busy && app.assistant.settings_models.is_empty() {
                ui_kit::inline_loader(ui, tr(locale, "Loading…"));
                return;
            }
            if let Some(error) = &app.assistant.settings_models_error {
                ui.label(
                    RichText::new(error.clone())
                        .size(11.0)
                        .color(theme::WARNING_ON_WHITE),
                );
                return;
            }
            if app.assistant.settings_models.is_empty() {
                ui.label(
                    RichText::new(tr(locale, "No models available."))
                        .size(11.0)
                        .color(theme::TEXT_ON_WHITE_MUTED),
                );
                return;
            }
            let current = app
                .assistant
                .settings_selected_model
                .clone()
                .unwrap_or_default();
            let mut entries: Vec<(String, String, bool)> = vec![(
                String::new(),
                tr(locale, "Automatic (first free model)").to_string(),
                false,
            )];
            entries.extend(
                app.assistant
                    .settings_models
                    .iter()
                    .map(|model| (model.reference.clone(), model.name.clone(), model.free)),
            );
            let mut picked: Option<String> = None;
            egui::ScrollArea::vertical()
                .id_salt("editor_assistant_models")
                .max_height(150.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (reference, name, free) in &entries {
                        let is_current = *reference == current;
                        let label = if *free && !reference.is_empty() {
                            format!("{name} · {}", tr(locale, "Free"))
                        } else {
                            name.clone()
                        };
                        let label = if is_current {
                            format!("✓ {label}")
                        } else {
                            label
                        };
                        let style = if is_current {
                            ModalButtonStyle::Primary
                        } else {
                            ModalButtonStyle::Secondary
                        };
                        if ui_kit::modal_button(ui, "", &label, style, ui.available_width(), true) {
                            picked = Some(reference.clone());
                        }
                    }
                });
            if let Some(reference) = picked {
                plugins::action(app, "set_model", json!({ "model": reference }));
                close_models_picker(&mut app.assistant);
            }
        });
}

fn composer(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.add_space(4.0);
    let busy = app.assistant.status.is_busy();
    let mut submitted = false;
    let mut activate_suggestion = false;
    app.assistant.models_suggestion_dismissed_for = models_suggestion_dismissal_after_input(
        &app.assistant.models_suggestion_dismissed_for,
        &app.assistant.input,
    );
    let suggestion_shown = models_suggestion_shown(&app.assistant);
    if suggestion_shown {
        // Passive suggestion row: Sense::CLICK only (not focusable, never
        // grabs focus) so typing /m… keeps the caret in the composer.
        // A focusable button appearing before the field also used to shift
        // the TextEdit's auto id and drop its focus state.
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::CLICK);
        let fill = if response.hovered() && !busy {
            theme::BUBBLE_USER_BG
        } else {
            theme::BUBBLE_ASSISTANT_BG
        };
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect(
            rect,
            egui::CornerRadius::same(6),
            fill,
            egui::Stroke::new(1.0, theme::INFO_ON_WHITE),
            egui::StrokeKind::Inside,
        );
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("/models — {}", tr(locale, "Select model")),
            egui::FontId::proportional(12.5),
            theme::TEXT_ON_WHITE,
        );
        if !busy && response.clicked() {
            activate_suggestion = true;
        }
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 38.0).max(120.0);
        let field = ui
            .add_enabled_ui(!busy, |ui| {
                // White-bubble scope gets a white field with a clearly
                // visible border: the catalog text_field hardcodes dark
                // INPUT_BG (dark theme) and its border was near-invisible.
                egui::Frame::new()
                    .fill(egui::Color32::WHITE)
                    .stroke(egui::Stroke::new(1.5, theme::BORDER))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::same(0))
                    .show(ui, |ui| {
                        ui.add_sized(
                            [width, 26.0],
                            egui::TextEdit::singleline(&mut app.assistant.input)
                                // Stable id: suggestion/picker insertions
                                // above must never re-id this field (that
                                // reset its focus state when typing "/").
                                .id(egui::Id::new("editor_assistant_composer"))
                                .desired_width(width)
                                .background_color(egui::Color32::WHITE)
                                .margin(egui::Margin::symmetric(8, 4))
                                .hint_text(tr(locale, "Ask RAI-AGENT…")),
                        )
                    })
                    .inner
            })
            .inner;
        if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            submitted = true;
        }
        if app.assistant.composer_refocus {
            field.request_focus();
            app.assistant.composer_refocus = false;
        }
        if suggestion_shown && field.has_focus() {
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                app.assistant.models_suggestion_dismissed_for =
                    Some(app.assistant.input.trim().to_string());
            } else if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
            {
                activate_suggestion = true;
            }
        }
        if busy {
            if ui_kit::solid_icon_button_click(
                ui,
                icons::STOP,
                tr(locale, "Stop"),
                theme::DANGER,
                true,
            ) {
                app.assistant.cancel();
            }
        } else if ui_kit::solid_icon_button_click(
            ui,
            icons::PAPER_PLANE_TILT,
            tr(locale, "Send"),
            theme::ACCENT,
            true,
        ) {
            submitted = true;
        }
    });
    if activate_suggestion || (submitted && suggestion_shown) {
        // Suggestion clicked / Enter / Tab: same as submitting /models.
        app.assistant.input.clear();
        app.assistant.models_picker_open = true;
        app.assistant.models_suggestion_dismissed_for = None;
    } else if submitted {
        if is_models_command(&app.assistant.input) {
            // Exact /models: open the picker instead of sending a prompt.
            app.assistant.input.clear();
            app.assistant.models_picker_open = true;
            app.assistant.models_suggestion_dismissed_for = None;
        } else {
            app.assistant.send(locale);
        }
    }
}

/// Edge length (px) of the prefiltered mascot texture for a given
/// `pixels_per_point`: twice the physical pixels the mascot occupies at
/// that DPI, so minification stays at most 2:1 there and still smooth if
/// the window later moves to a monitor with up to 2x the load-time DPI.
/// Clamped to [2 * PET_SIZE, 1024]: never below 2x the logical size at
/// 1.0 ppp, never above the bundled 1024px source art.
fn pet_texture_edge(pixels_per_point: f32) -> u32 {
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };
    (PET_SIZE * ppp * 2.0).ceil().clamp(256.0, 1024.0) as u32
}

/// Loads one RAI-AGENT pose once per egui context.
fn ensure_icon(
    ctx: &egui::Context,
    slot: &mut Option<egui::TextureHandle>,
    name: &'static str,
    bytes: &[u8],
) {
    if slot.is_some() {
        return;
    }
    if let Ok(image) = image::load_from_memory(bytes) {
        // The 1024px source is minified ~8:1 (128 logical px at 1.0 ppp,
        // 4:1 at 2.0), and plain linear sampling of the full texture
        // aliases badly at that ratio. egui 0.36 has no
        // LINEAR_MIPMAP_LINEAR constant; the mipmap request is
        // `with_mipmap_mode(Some(Linear))`. The editor's Ash upload
        // (`EguiTextureSync`) creates single-mip images and ignores
        // `TextureOptions`, so the flag alone would be a no-op there:
        // prefilter on the CPU at load (Triangle kernel widened to the
        // downscale ratio) to the display-sized edge above, which
        // achieves the same minification smoothing on the current path
        // and stays correct if the upload ever honors mipmaps.
        let (width, height) = (image.width(), image.height());
        let edge = pet_texture_edge(ctx.pixels_per_point())
            .min(width)
            .min(height);
        let image = if width > edge || height > edge {
            let longest = width.max(height) as f32;
            let scaled = |dim: u32| ((dim as f32 * edge as f32 / longest).round() as u32).max(1);
            image.resize_exact(
                scaled(width),
                scaled(height),
                image::imageops::FilterType::Triangle,
            )
        } else {
            image
        };
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            rgba.as_raw(),
        );
        *slot = Some(ctx.load_texture(
            name,
            color,
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rai_engine_core::platform::OpenCodeUpdatePhase;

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

        // Unpinned spawn: 48px above the old EDGE_MARGIN corner on Y
        // (bottom == content bottom - PET_BOTTOM_MARGIN), right margin
        // unchanged (right == content right - EDGE_MARGIN).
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

        // A pinned position inside the content rect (even in the old
        // bottom band below the raised spawn) is returned unchanged:
        // only the unpinned spawn moved up.
        let old_corner = egui::pos2(1392.0, 720.0);
        assert_eq!(pet_anchor(restore, Some(old_corner)), old_corner);

        // A top-left pinned at the old 104px corner (1416, 744 in the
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

        // Tiny windows keep the old edge clamp.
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

        // Gear close path resets it too (and never opens chat).
        let mut state = AssistantState::default();
        state.settings_open = true;
        state.settings_bootstrap_attempted = true;
        on_gear_clicked(&mut state);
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
        state.models_suggestion_dismissed_for =
            models_suggestion_dismissal_after_input(&dismissed, "");
        assert!(models_suggestion_shown(&state));
    }

    #[test]
    fn chat_bubble_height_compact_growing_and_capped() {
        let empty_h = chat_bubble_height(&[], false, false, false, false, false, None);
        assert!((empty_h - 150.0).abs() < 0.01, "empty height {empty_h}");

        let one = [ChatMessage {
            role: Role::User,
            text: "hi".to_string(),
            streaming: false,
        }];
        let one_h = chat_bubble_height(&one, false, false, false, false, false, None);
        assert!(one_h > empty_h, "grows with messages: {one_h} vs {empty_h}");

        // Picker / suggestion add their blocks.
        let picker_h = chat_bubble_height(&[], true, false, false, false, false, None);
        assert!((picker_h - empty_h - MODELS_PICKER_RESERVE).abs() < 0.01);
        let suggestion_h = chat_bubble_height(&[], false, true, false, false, false, None);
        assert!((suggestion_h - empty_h - MODELS_SUGGESTION_HEIGHT).abs() < 0.01);

        // Hard cap even with everything present and a long history.
        let many: Vec<ChatMessage> = (0..30)
            .map(|_| ChatMessage {
                role: Role::Assistant,
                text: "word ".repeat(30),
                streaming: false,
            })
            .collect();
        let capped = chat_bubble_height(&many, true, true, true, true, true, None);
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
                BUBBLE_MAX_HEIGHT,
                false
            ) - 274.0)
                .abs()
                < 0.01
        );
        let picker_capped = chat_bubble_height(&many, true, false, false, false, false, None);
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
            chat_bubble_height(&[], false, false, false, false, false, Some(400.0)),
            400.0
        );
        assert_eq!(
            chat_bubble_height(&[], false, false, false, false, false, Some(100.0)),
            BUBBLE_USER_MIN_HEIGHT
        );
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
        // Vertically centered on the mascot (the old bottom-aligned
        // placement centered it near pet.bottom(), well below center).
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
        // ~5.5px beyond the previous on-edge center (89.4, 85.7 relative
        // at the current PET_SIZE; 72.6, 69.6 at the old 104px size).
        let on_edge_center = egui::pos2(pet.left() + 89.4, pet.top() + 85.7);
        assert!((4.0..=6.5).contains(&(gear.center() - on_edge_center).length()));
        // Far from the old allocation-corner anchor (pet corner inset 2px).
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
}
