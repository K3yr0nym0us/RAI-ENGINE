use std::path::Path;
use std::time::{Duration, Instant};

use rai_engine_core::platform::OpenCodeUpdateStatus;

use crate::editor::app::{EditorApp, EditorStatus};
use crate::editor::assistant::{AssistantState, ChatMessage};

/// Size of the floating mascot.
pub(super) const PET_SIZE: f32 = 128.0;
/// Gap between the mascot and its speech bubble.
pub(super) const BUBBLE_GAP: f32 = 10.0;
/// Length of the speech bubble tail.
pub(super) const TAIL_LENGTH: f32 = 10.0;
/// Width of the chat speech bubble.
pub(super) const BUBBLE_WIDTH: f32 = 400.0;
/// Max history height inside the chat bubble; beyond it history scrolls.
pub(super) const HISTORY_MAX_HEIGHT: f32 = 320.0;
/// History height with only the rich greeting shown (empty conversation:
/// 8px top space + up to 3 wrapped lines at ~17px + item spacing).
pub(super) const HISTORY_EMPTY_HEIGHT: f32 = 60.0;
/// Hard cap for the total expanded bubble height.
pub(super) const BUBBLE_MAX_HEIGHT: f32 = 560.0;
/// User-resize bounds for the chat bubble (edge dragging).
pub(super) const BUBBLE_USER_MIN_WIDTH: f32 = 300.0;
pub(super) const BUBBLE_USER_MAX_WIDTH: f32 = 640.0;
pub(super) const BUBBLE_USER_MIN_HEIGHT: f32 = 180.0;
pub(super) const BUBBLE_USER_MAX_HEIGHT: f32 = 800.0;
/// Header row height (bare icon buttons).
pub(super) const BUBBLE_HEADER_HEIGHT: f32 = 22.0;
/// Height of the `/models` autocomplete suggestion row incl. spacing.
pub(super) const MODELS_SUGGESTION_HEIGHT: f32 = 34.0;
/// Height of the bubble when only the header is visible.
pub(super) const BUBBLE_COLLAPSED_HEIGHT: f32 = 52.0;
/// Size of the spawn greeting bubble beside the mascot (compact, comic).
pub(super) const GREETING_WIDTH: f32 = 72.0;
pub(super) const GREETING_HEIGHT: f32 = 36.0;
/// Inner margins of the greeting bubble (kept tight around the text).
pub(super) const GREETING_MARGIN_X: f32 = 8.0;
pub(super) const GREETING_MARGIN_Y: f32 = 4.0;
/// Distance kept between the pet/bubble and the editor edges.
pub(super) const EDGE_MARGIN: f32 = 16.0;
/// Bottom offset of the unpinned spawn anchor: [`EDGE_MARGIN`] + 48px, so
/// the mascot spawns a little higher on screen while its right margin stays
/// at [`EDGE_MARGIN`]. Only the default anchor uses it; a pinned drag
/// position already inside the content rect keeps the EDGE_MARGIN clamp.
pub(super) const PET_BOTTOM_MARGIN: f32 = EDGE_MARGIN + 48.0;
/// Frame inner margin of the bubble (also used to derive its content size).
pub(super) const BUBBLE_MARGIN: f32 = 12.0;
/// Height reserved for a pending command confirmation card.
pub(super) const PROPOSAL_RESERVE: f32 = 124.0;
/// Height reserved for a pending permission approval card.
pub(super) const PERMISSION_RESERVE: f32 = 150.0;
/// Height reserved for the `/models` picker panel when open.
pub(super) const MODELS_PICKER_RESERVE: f32 = 196.0;
/// Height reserved for the error banner.
pub(super) const ERROR_RESERVE: f32 = 96.0;
/// Height reserved for the thinking line.
pub(super) const THINKING_RESERVE: f32 = 22.0;
/// Size of the round gear button overlapped on the mascot artwork (small,
/// with the glyph filling most of the circle).
pub(super) const GEAR_BUTTON_SIZE: f32 = 22.0;
/// How far beyond the ellipse-inscribed south-east boundary point the gear
/// center sits, along the south-east diagonal. The ellipse point itself is
/// ~2.5px beyond the measured alpha exit point, so this places the center
/// ~5.5px outside the painted idle edge while the 22px circle (radius 11px)
/// still crosses that edge with no floating gap.
pub(super) const GEAR_EDGE_OUTSET: f32 = 3.0;
/// Solid gear glyph geometry inside the 22px circle (see
/// [`paint_filled_gear`]): tooth tips reach ~16px across, leaving a ~3px
/// rim of button showing around the icon on every side.
pub(super) const GEAR_TOOTH_TIP_RADIUS: f32 = 8.0;
pub(super) const GEAR_BODY_RADIUS: f32 = 5.6;
pub(super) const GEAR_HOLE_RADIUS: f32 = 2.2;
/// Painted-artwork bounds inside the [`PET_SIZE`] square, as fractions of
/// the square. Measured by scanning the alpha channel (> 128) of the three
/// bundled poses: idle (0.204, 0.205)-(0.812, 0.754), thinking
/// (0.180, 0.146)-(0.916, 0.830) and pointing (0.154, 0.155)-(0.847, 0.803).
/// Their intersection is the idle bounds (the tightest pose), so one common
/// visual rect anchors the gear to every pose: the center ends up ~5px
/// outside the idle edge but still inside the larger thinking/pointing
/// edges, and within the gear radius of all three SE edges.
pub(super) const VISUAL_MASCOT_LEFT: f32 = 0.2041;
pub(super) const VISUAL_MASCOT_TOP: f32 = 0.2051;
pub(super) const VISUAL_MASCOT_RIGHT: f32 = 0.8115;
pub(super) const VISUAL_MASCOT_BOTTOM: f32 = 0.7539;
/// Delay after the visibility gate opens (engine `Ready` with no
/// OpenCode update running) before the mascot spawns at all: it is not
/// drawn (nor hit-tested) while the accumulated presented-frame time
/// stays below this.
pub(super) const PET_SPAWN_DELAY: Duration = Duration::from_millis(2_000);
/// Mascot fade-in duration once the spawn delay has elapsed.
pub(super) const PET_FADE_IN: Duration = Duration::from_millis(1_200);
/// Per-step cap for the accumulated spawn+fade: one presented frame may
/// advance it by at most this much, so a single long stall stretches the
/// spawn over several presented frames instead of skipping it (a huge
/// delta cannot jump past the spawn delay either). 50 ms is ~3 frames
/// at 60 fps, below egui's own 0.1 s animation clamp recommendation for
/// `stable_dt`, and leaves the 1.2 s fade at least twenty-four visible
/// steps even after an arbitrarily long freeze.
pub(super) const PET_FADE_STEP_CAP: Duration = Duration::from_millis(50);
/// How often the launcher-written OpenCode update-status file may be
/// re-stat/re-read at most (the file mtime gates the actual read).
pub(super) const OPENCODE_UPDATE_STATUS_REFRESH: Duration = Duration::from_secs(1);
/// How often the open settings window polls the live connection state
/// (account OAuth completion and external OpenCode Go changes).
pub(super) const SETTINGS_CONNECTION_REFRESH: Duration = Duration::from_secs(2);

pub(super) const IDLE_BYTES: &[u8] = include_bytes!("../../../../../../assets/RAI-AGENT.png");
pub(super) const THINKING_BYTES: &[u8] =
    include_bytes!("../../../../../../assets/RAI-AGENT-THINKING.png");
pub(super) const POINTING_BYTES: &[u8] =
    include_bytes!("../../../../../../assets/RAI-AGENT-POINTING.png");

/// Mascot pose, one per mascot image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PetMood {
    Idle,
    Thinking,
    Pointing,
}

/// Side of the bubble the tail grows from (towards the mascot).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TailSide {
    Left,
    Right,
}

pub(super) fn pet_mood(app: &EditorApp) -> PetMood {
    if app.assistant.status.is_busy() {
        PetMood::Thinking
    } else if !app.assistant.open
        && (app.assistant.unread
            || !app.assistant.proposals.is_empty()
            || !app.assistant.permission_requests.is_empty())
    {
        PetMood::Pointing
    } else {
        PetMood::Idle
    }
}

pub(super) fn mood_texture(state: &AssistantState, mood: PetMood) -> Option<&egui::TextureHandle> {
    match mood {
        PetMood::Idle => state.icon.as_ref(),
        PetMood::Thinking => state.icon_thinking.as_ref(),
        PetMood::Pointing => state.icon_pointing.as_ref(),
    }
}

/// Mascot visibility gate: the floating assistant (mascot, greeting,
/// bubble and settings) is painted only once the editor is `Ready` and
/// no OpenCode update is running per the launcher's status signal (a
/// fresh in-progress heartbeat). Absent, terminal (`ready`/`failed`) or
/// stale statuses all count as "no update running", so launching the
/// editor without the launcher shows the mascot as soon as it is ready.
pub(super) fn assistant_pet_visible(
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
pub(super) fn pet_spawn_visible(elapsed: Duration) -> bool {
    elapsed >= PET_SPAWN_DELAY
}

/// Fade-in alpha for the mascot artwork: 0 throughout the spawn delay
/// and at the exact delay boundary, smoothstep up to 1 at
/// `PET_SPAWN_DELAY + PET_FADE_IN` of accumulated presented-frame time,
/// clamped at 1 afterwards.
pub(super) fn pet_fade_alpha(elapsed: Duration) -> f32 {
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
pub(super) fn pet_fade_state(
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
pub(super) fn refresh_opencode_update_status_at(
    state: &mut AssistantState,
    now: Instant,
    path: &Path,
) {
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

/// The painted mascot artwork inside the allocation square (see the
/// `VISUAL_MASCOT_*` fractions for how this was measured). The square has
/// ~20% transparent padding on every side, so anchoring to the square
/// corner left the gear floating well away from the visible orb.
pub(super) fn visual_mascot_rect(pet: egui::Rect) -> egui::Rect {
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
pub(super) fn gear_rect(pet: egui::Rect) -> egui::Rect {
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

/// Mascot anchor: the pinned drag position once the user has dragged the
/// mascot, otherwise the bottom-right corner of the full editor window
/// (over the right sidebar), not the engine viewport, raised by the extra
/// bottom offset
/// ([`PET_BOTTOM_MARGIN`] instead of [`EDGE_MARGIN`] on the Y axis; the X
/// axis keeps [`EDGE_MARGIN`]). A pinned position is clamped inside
/// the content rect: a top-left saved with a smaller mascot (or before a
/// window shrink) must not leave the square partly off-screen, while any
/// position already inside is returned unchanged (it does not follow the
/// corner on resize). The clamp's top edge wins on tiny windows, so the
/// raised spawn never leaves the square above the content rect.
pub(super) fn pet_anchor(content: egui::Rect, pinned_pos: Option<egui::Pos2>) -> egui::Pos2 {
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
pub(super) fn estimated_history_height(messages: &[ChatMessage]) -> f32 {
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
pub(super) fn bubble_extras_height(
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_permission: bool,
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
    if has_permission {
        total += PERMISSION_RESERVE;
    }
    if has_error {
        total += ERROR_RESERVE;
    }
    if loading {
        total += THINKING_RESERVE;
    }
    total
}

/// Single-line composer block height (gap + 30px button row).
pub(super) const COMPOSER_MIN_HEIGHT: f32 = 40.0;
/// Gap before the composer row: 6px item spacing + 4px top space.
pub(super) const COMPOSER_TOP_GAP: f32 = 10.0;
/// Composer send/stop icon button height (sets the single-line row height).
pub(super) const COMPOSER_BUTTON_SIZE: f32 = 30.0;
/// Maximum visible composer lines before the field scrolls internally.
pub(super) const COMPOSER_MAX_LINES: usize = 6;
/// Minimum height of the multiline composer text field.
pub(super) const COMPOSER_FIELD_MIN_HEIGHT: f32 = 26.0;
/// Vertical inner margin of the composer `TextEdit` (4 top + 4 bottom).
pub(super) const COMPOSER_FIELD_MARGIN_Y: f32 = 8.0;
/// Horizontal inner margin of the composer `TextEdit` (8 left + 8 right).
pub(super) const COMPOSER_FIELD_MARGIN_X: f32 = 16.0;
/// Horizontal space reserved for the composer send/stop buttons.
const COMPOSER_BUTTONS_IDLE: f32 = 38.0;
const COMPOSER_BUTTONS_BUSY: f32 = 76.0;

/// Measured composer geometry for the current text and bubble width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ComposerLayout {
    /// Exact height of the multiline field (scroll-capped at `field_max_height`).
    pub field_height: f32,
    /// Height of the field at the visible-line cap.
    pub field_max_height: f32,
    /// Composer block height including its gap above and the button row.
    pub block_height: f32,
}

/// Width available to the composer field (before its inner text margins).
fn composer_field_width(bubble_width: f32, busy: bool) -> f32 {
    let content_width = (bubble_width - BUBBLE_MARGIN * 2.0).max(120.0);
    let buttons = if busy {
        COMPOSER_BUTTONS_BUSY
    } else {
        COMPOSER_BUTTONS_IDLE
    };
    (content_width - buttons).max(120.0)
}

fn composer_line_height(ctx: &egui::Context) -> f32 {
    let style = ctx.global_style();
    let font_id = egui::FontSelection::Default.resolve(&style);
    let row_height = ctx.fonts_mut(|fonts| fonts.row_height(&font_id));
    row_height + style.spacing.extra_text_line_spacing
}

fn composer_galley_height(
    ctx: &egui::Context,
    input: &str,
    wrap_width: f32,
    line_height: f32,
) -> f32 {
    let style = ctx.global_style();
    let font_id = egui::FontSelection::Default.resolve(&style);
    let mut job =
        egui::text::LayoutJob::simple(input.to_string(), font_id, egui::Color32::BLACK, wrap_width);
    job.keep_trailing_whitespace = true;
    for section in &mut job.sections {
        section.format.line_height = Some(line_height);
    }
    let height = ctx.fonts_mut(|fonts| fonts.layout_job(job)).size().y;
    height.max(line_height)
}

/// Measures the composer exactly like its `TextEdit` so the bubble height and
/// the field height stay in sync while typing and wrapping.
pub(super) fn composer_layout(
    ctx: &egui::Context,
    input: &str,
    bubble_width: f32,
    busy: bool,
) -> ComposerLayout {
    let line_height = composer_line_height(ctx);
    let field_max_height = (line_height * COMPOSER_MAX_LINES as f32 + COMPOSER_FIELD_MARGIN_Y)
        .max(COMPOSER_FIELD_MIN_HEIGHT);
    let field_width = composer_field_width(bubble_width, busy);
    let wrap_width = (field_width - COMPOSER_FIELD_MARGIN_X).max(40.0);
    let text_height = composer_galley_height(ctx, input, wrap_width, line_height);
    let field_height = (text_height + COMPOSER_FIELD_MARGIN_Y)
        .max(COMPOSER_FIELD_MIN_HEIGHT)
        .min(field_max_height);
    let row_height = field_height.max(COMPOSER_BUTTON_SIZE);
    ComposerLayout {
        field_height,
        field_max_height,
        block_height: COMPOSER_TOP_GAP + row_height,
    }
}

/// True when `events` contains a plain Enter press (Shift+Enter inserts a
/// newline instead).
pub(super) fn plain_enter_pressed(events: &[egui::Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::Enter,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if *modifiers == egui::Modifiers::NONE
        )
    })
}

/// Fixed (non-history, non-extras) height inside the bubble frame:
/// margins + header row + 4px space + composer block.
pub(super) fn bubble_fixed_height(composer_height: f32) -> f32 {
    BUBBLE_MARGIN * 2.0 + BUBBLE_HEADER_HEIGHT + 4.0 + composer_height
}

/// History height allowed under an effective total height: the estimated
/// history shrunk by optional blocks and (in auto mode) the 320px history
/// cap, so the TOTAL respects the cap even with the picker open. A
/// user-sized bubble may exceed the history cap (that is its purpose).
/// Used by both the bubble size and the history ScrollArea.
pub(super) fn history_allowance(
    messages: &[ChatMessage],
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_permission: bool,
    has_error: bool,
    loading: bool,
    composer_height: f32,
    effective_height: f32,
    user_sized: bool,
) -> f32 {
    let room = effective_height
        - bubble_fixed_height(composer_height)
        - bubble_extras_height(
            picker_open,
            suggestion_shown,
            has_proposal,
            has_permission,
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
pub(super) fn chat_bubble_height(
    messages: &[ChatMessage],
    picker_open: bool,
    suggestion_shown: bool,
    has_proposal: bool,
    has_permission: bool,
    has_error: bool,
    loading: bool,
    composer_height: f32,
    user_height: Option<f32>,
) -> f32 {
    let allowance = history_allowance(
        messages,
        picker_open,
        suggestion_shown,
        has_proposal,
        has_permission,
        has_error,
        loading,
        composer_height,
        BUBBLE_MAX_HEIGHT,
        false,
    );
    let auto = bubble_fixed_height(composer_height)
        + allowance
        + bubble_extras_height(
            picker_open,
            suggestion_shown,
            has_proposal,
            has_permission,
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
pub(super) fn effective_bubble_size(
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
pub(super) enum ResizeEdge {
    Top,
    Left,
    Right,
    TopLeft,
    TopRight,
}

impl ResizeEdge {
    pub(super) fn cursor(self) -> egui::CursorIcon {
        match self {
            ResizeEdge::Top => egui::CursorIcon::ResizeNorth,
            ResizeEdge::Left => egui::CursorIcon::ResizeWest,
            ResizeEdge::Right => egui::CursorIcon::ResizeEast,
            ResizeEdge::TopLeft => egui::CursorIcon::ResizeNorthWest,
            ResizeEdge::TopRight => egui::CursorIcon::ResizeNorthEast,
        }
    }

    pub(super) fn name(self) -> &'static str {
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
pub(super) fn resize_strip(rect: egui::Rect, edge: ResizeEdge) -> egui::Rect {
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
pub(super) fn resized_bubble_size(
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
pub(super) fn models_suggestion_shown(state: &AssistantState) -> bool {
    !state.models_picker_open
        && models_suggestion_visible(&state.input)
        && state.models_suggestion_dismissed_for.as_deref() != Some(state.input.trim())
}

/// Pure prefix test for the autocomplete suggestion (unit-tested).
pub(super) fn models_suggestion_visible(input: &str) -> bool {
    let trimmed = input.trim().to_ascii_lowercase();
    !trimmed.is_empty() && "/models".starts_with(&trimmed)
}

/// Esc-dismissal marker after an input change: cleared when the trimmed
/// input becomes empty (retyping the same text suggests again).
pub(super) fn models_suggestion_dismissal_after_input(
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
pub(super) fn bubble_placement(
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
pub(super) fn greeting_pos(
    pet: egui::Rect,
    size: egui::Vec2,
    content: egui::Rect,
) -> (egui::Pos2, TailSide) {
    let (pos, tail) = bubble_placement(pet, size, content);
    let y = (pet.center().y - size.y * 0.5)
        .max(content.top() + EDGE_MARGIN)
        .min(content.bottom() - size.y - EDGE_MARGIN);
    (egui::pos2(pos.x, y), tail)
}

/// Whether the settings window should dispatch another quiet connection poll.
pub(super) fn connection_refresh_due(
    last: Option<Instant>,
    in_flight: bool,
    now: Instant,
) -> bool {
    !in_flight
        && last.is_none_or(|checked| {
            now.saturating_duration_since(checked) >= SETTINGS_CONNECTION_REFRESH
        })
}

/// Bootstrap re-arm rule: the false->true server transition within an
/// opening clears the attempted gate exactly once.
pub(super) fn bootstrap_attempt_after_frame(
    attempted: bool,
    was_running: bool,
    running: bool,
) -> bool {
    if running && !was_running {
        false
    } else {
        attempted
    }
}

/// Composer interception: only the exact `/models` command (case-
/// insensitive, like the suggestion) opens the picker; anything else,
/// incl. `/models <text>`, is a normal prompt.
pub(super) fn is_models_command(input: &str) -> bool {
    input.trim().eq_ignore_ascii_case("/models")
}

/// Spawn greeting is shown until dismissed and never overlaps the chat
/// bubble or the settings popup.
pub(super) fn greeting_visible(state: &AssistantState) -> bool {
    !state.greeting_dismissed && !state.open && !state.settings_open
}

/// Closes the `/models` picker and re-arms its one-shot bootstrap for
/// the next opening. Every chat-close / settings-open transition calls
/// this so a stale picker never resurrects with a consumed gate.
pub(super) fn close_models_picker(state: &mut AssistantState) {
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
pub(super) enum MascotClickAction {
    Open,
    Close,
    CloseSettingsAndOpen,
}

/// Mascot click = chat entry point, always (no configured gate; the send
/// path surfaces its own errors in chat): greeting visible -> dismiss +
/// open chat; chat open -> close chat; settings open -> close settings
/// and open chat; otherwise open chat.
pub(super) fn on_mascot_clicked(state: &mut AssistantState) -> MascotClickAction {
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

/// Gear click: opens the settings window, or focuses it when already open.
/// Opening it also dismisses the greeting permanently.
pub(super) fn on_gear_clicked(state: &mut AssistantState) {
    if state.settings_open {
        state.settings_focus_requested = true;
        return;
    }
    state.settings_open = true;
    state.greeting_dismissed = true;
    close_models_picker(state);
}

/// Closes the settings window and re-arms the per-open bootstrap gate.
pub(super) fn close_settings_state(state: &mut AssistantState) {
    state.settings_open = false;
    state.settings_bootstrap_attempted = false;
}

/// Edge length (px) of the prefiltered mascot texture for a given
/// `pixels_per_point`: twice the physical pixels the mascot occupies at
/// that DPI, so minification stays at most 2:1 there and still smooth if
/// the window later moves to a monitor with up to 2x the load-time DPI.
/// Clamped to [2 * PET_SIZE, 1024]: never below 2x the logical size at
/// 1.0 ppp, never above the bundled 1024px source art.
pub(super) fn pet_texture_edge(pixels_per_point: f32) -> u32 {
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };
    (PET_SIZE * ppp * 2.0).ceil().clamp(256.0, 1024.0) as u32
}
