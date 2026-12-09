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

use egui::{Align, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assistant::{AssistantState, BackendKind, ChatMessage, ChatStatus, Role};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

/// Size of the floating mascot.
const PET_SIZE: f32 = 104.0;
/// Gap between the mascot and its speech bubble.
const BUBBLE_GAP: f32 = 10.0;
/// Length of the speech bubble tail.
const TAIL_LENGTH: f32 = 10.0;
/// Width of the chat speech bubble.
const BUBBLE_WIDTH: f32 = 400.0;
/// Height of the expanded chat bubble.
const BUBBLE_HEIGHT: f32 = 480.0;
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
/// Frame inner margin of the bubble (also used to derive its content size).
const BUBBLE_MARGIN: f32 = 12.0;
/// Height reserved for the composer plus the status line.
const COMPOSER_RESERVE: f32 = 58.0;
/// Height reserved for a pending command confirmation card.
const PROPOSAL_RESERVE: f32 = 124.0;
/// Height reserved for the error banner.
const ERROR_RESERVE: f32 = 96.0;
/// Height reserved for the thinking line.
const THINKING_RESERVE: f32 = 22.0;
/// Size of the round gear button overlapped on the mascot artwork (small,
/// with the glyph filling most of the circle).
const GEAR_BUTTON_SIZE: f32 = 22.0;
/// How far beyond the ellipse-inscribed south-east boundary point the gear
/// center sits, along the south-east diagonal. The ellipse point itself is
/// ~2.1px beyond the measured alpha exit point, so this places the center
/// ~5px outside the painted idle edge while the 22px circle (radius 11px)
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
const SETTINGS_WIDTH: f32 = 340.0;
/// Estimated height of the settings popup, used to place it next to the pet.
const SETTINGS_HEIGHT_ESTIMATE: f32 = 460.0;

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

/// Draws the mascot, the chat bubble and (when open) the settings popup.
/// Called every frame: streaming continues even when the bubble is closed,
/// so reopening it shows the reply.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    app.assistant.poll();
    if app.assistant.open {
        app.assistant.unread = false;
    }
    if app.assistant.status.is_busy() {
        // Streaming is driven by backend polls: keep frames coming while busy.
        ctx.request_repaint();
    }
    let pet = pet_area(ctx, app);
    greeting_area(ctx, app, pet);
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
/// [`PET_SIZE`] the ellipse point is ~(74.0, 71.0) and the directly measured
/// alpha exit point of the idle pose is ~(72.5, 69.6) (~2.1px inside the
/// ellipse point), so the center lands at ~(76.1, 73.2): ~5px outside the
/// painted idle edge, yet the 22px circle still crosses it (and the
/// thinking/pointing edges, whose exits are within ~4px of the center).
/// Even shifted outward the gear rect ends at ~(87.1, 84.2), inside the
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
fn paint_filled_gear(painter: &egui::Painter, center: egui::Pos2, button_fill: egui::Color32) {
    let white = egui::Color32::WHITE;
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
    painter.circle_filled(center, GEAR_HOLE_RADIUS, button_fill);
}

/// Floating mascot. Returns its on-screen rect so the bubble can attach to it.
fn pet_area(ctx: &egui::Context, app: &mut EditorApp) -> egui::Rect {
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
            // gear rect ends at ~(87, 84) inside this square, so no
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
                    theme::INFO.linear_multiply(0.10),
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
                        egui::Color32::WHITE,
                    );
                }
                None => {
                    ui.painter().text(
                        image_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icons::ROBOT,
                        egui::FontId::proportional(PET_SIZE * 0.6),
                        theme::INFO,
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
            painter.circle_filled(gear_rect.center(), GEAR_BUTTON_SIZE * 0.5, gear_fill);
            painter.circle_stroke(
                gear_rect.center(),
                GEAR_BUTTON_SIZE * 0.5,
                egui::Stroke::new(1.0, theme::BORDER),
            );
            paint_filled_gear(painter, gear_rect.center(), gear_fill);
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
        // Re-checked on every click that could open the chat (closing an
        // open chat/settings ignores it). Skipped while chat is open.
        let configured = !app.assistant.open
            && !app.assistant.settings_open
            && assistant_configured(&app.assistant);
        on_mascot_clicked(&mut app.assistant, configured);
    }
    rect
}

/// Mascot anchor: the pinned drag position once the user has dragged the
/// mascot, otherwise the bottom-right corner of the full editor window
/// (over the right sidebar, where the old sidebar assistant section used
/// to sit), not the engine viewport.
fn pet_anchor(content: egui::Rect, pinned_pos: Option<egui::Pos2>) -> egui::Pos2 {
    if let Some(pos) = pinned_pos {
        return pos;
    }
    let pos = egui::pos2(
        content.right() - PET_SIZE - EDGE_MARGIN,
        content.bottom() - PET_SIZE - EDGE_MARGIN,
    );
    egui::pos2(
        pos.x.max(content.left() + EDGE_MARGIN),
        pos.y.max(content.top() + EDGE_MARGIN),
    )
}

/// Height of the bubble for the current editor/window size.
fn bubble_height(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() - EDGE_MARGIN * 2.0).clamp(280.0, BUBBLE_HEIGHT)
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

/// Spawn greeting is shown until dismissed and never overlaps the chat
/// bubble or the settings popup.
fn greeting_visible(state: &AssistantState) -> bool {
    !state.greeting_dismissed && !state.open && !state.settings_open
}

/// Outcome of a mascot click (see [`on_mascot_clicked`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MascotClickAction {
    OpenChat,
    OpenSettings,
    CloseChat,
    CloseSettings,
}

/// Agent configured enough to chat, checked without network calls on the
/// UI thread. Explicit Automatic (persisted preference with no selection)
/// counts as resolvable: installed + running already guarantees the real
/// OpenCode backend (never the stub), and the send path re-validates
/// against the live catalog, surfacing an in-chat error if truly no model
/// exists. Anything else (no binary, server stopped, no model) routes to
/// settings instead of chat.
fn assistant_configured(state: &AssistantState) -> bool {
    if !plugin_runtime::assistant_installed() || !plugin_runtime::server_running() {
        return false;
    }
    assistant_configured_parts(
        true,
        true,
        plugin_runtime::assistant_selected_model().is_some(),
        plugin_runtime::assistant_automatic_model(),
        state.settings_models.iter().any(|model| model.free),
    )
}

/// Pure core of [`assistant_configured`] over plain inputs (unit-tested).
fn assistant_configured_parts(
    installed: bool,
    server_running: bool,
    has_selected_model: bool,
    automatic_model: bool,
    has_free_model: bool,
) -> bool {
    installed && server_running && (has_selected_model || automatic_model || has_free_model)
}

/// Mascot click, re-checking configuration on every would-open branch:
/// greeting visible -> dismiss + open chat/settings by configured; chat
/// open -> close it; settings open -> close settings (never chat on top);
/// otherwise open chat (configured) or settings (not configured).
fn on_mascot_clicked(state: &mut AssistantState, configured: bool) -> MascotClickAction {
    if greeting_visible(state) {
        state.greeting_dismissed = true;
        if configured {
            state.open = true;
            state.collapsed = false;
            return MascotClickAction::OpenChat;
        }
        state.settings_open = true;
        return MascotClickAction::OpenSettings;
    }
    if state.open {
        state.open = false;
        return MascotClickAction::CloseChat;
    }
    if state.settings_open {
        state.settings_open = false;
        state.settings_provision_requested = false;
        return MascotClickAction::CloseSettings;
    }
    if configured {
        state.open = true;
        state.collapsed = false;
        state.greeting_dismissed = true;
        MascotClickAction::OpenChat
    } else {
        state.settings_open = true;
        state.greeting_dismissed = true;
        MascotClickAction::OpenSettings
    }
}

/// Gear click: toggles the settings popup; opening it also dismisses the
/// greeting permanently. Closing it re-arms auto-provisioning for the
/// next open (one attempt per open, never per frame).
fn on_gear_clicked(state: &mut AssistantState) {
    state.settings_open = !state.settings_open;
    if state.settings_open {
        state.greeting_dismissed = true;
    } else {
        state.settings_provision_requested = false;
    }
}

/// Small white comic greeting bubble left of the mascot (same side/flip
/// as the chat bubble, vertically centered on it). Anchored to the mascot
/// rect, so it follows drags and the unpinned spawn anchor. Clicking it
/// dismisses.
fn greeting_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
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
                .fill(egui::Color32::WHITE)
                .stroke(egui::Stroke::new(1.5, theme::BORDER))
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
                egui::Color32::BLACK,
            );
            let tip_y = pet.center().y.clamp(rect.top() + 9.0, rect.bottom() - 9.0);
            speech_tail(ui.painter(), rect, tip_y, tail, egui::Color32::WHITE);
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
    let height = if collapsed {
        BUBBLE_COLLAPSED_HEIGHT
    } else {
        bubble_height(ctx)
    };
    let size = egui::vec2(BUBBLE_WIDTH, height);
    let (pos, tail) = bubble_placement(pet, size, ctx.content_rect());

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
                    ui.set_width(BUBBLE_WIDTH - BUBBLE_MARGIN * 2.0);
                    ui.set_height(height - BUBBLE_MARGIN * 2.0);
                    // White-bubble scope: light visuals so default widget
                    // text, inputs and scrollbars read dark-on-white. The
                    // settings popup keeps the dark theme (own scope).
                    ui.scope(|ui| {
                        ui.style_mut().visuals = egui::Visuals::light();
                        body(ui, app, locale, collapsed);
                    });
                });
            let rect = frame.response.rect;
            let tip_y = pet
                .center()
                .y
                .clamp(rect.top() + 22.0, rect.bottom() - 22.0);
            speech_tail(ui.painter(), rect, tip_y, tail, egui::Color32::WHITE);
        });
}

/// What showing the settings popup should auto-provision (once per open).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProvisionAction {
    None,
    DownloadAndStart,
    StartServer,
}

/// Pure trigger decision: packaged (bundled) builds are a no-op (their
/// zero-click path already works); a legacy dev binary only needs the
/// server started; no binary at all needs the Windows dev download (the
/// worker reports the platform message on Linux). In-flight or already
/// attempted this open never re-triggers.
fn provision_action(
    bundled_resolves: bool,
    legacy_resolves: bool,
    server_running: bool,
    in_flight: bool,
    already_requested: bool,
) -> ProvisionAction {
    if in_flight || already_requested || server_running || bundled_resolves {
        ProvisionAction::None
    } else if legacy_resolves {
        ProvisionAction::StartServer
    } else {
        ProvisionAction::DownloadAndStart
    }
}

/// Settings popup opened from the mascot gear. Anchored where the chat
/// bubble sits (left of the pet), drawn last so it stays on top.
fn settings_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
    let locale = app.cli.locale;
    let provision = provision_action(
        plugin_runtime::assistant_bundled(),
        plugin_runtime::assistant_installed() && !plugin_runtime::assistant_bundled(),
        plugin_runtime::server_running(),
        app.assistant.settings_provisioning || app.assistant.settings_busy,
        app.assistant.settings_provision_requested,
    );
    if provision != ProvisionAction::None {
        app.assistant.settings_provision_requested = true;
        app.assistant.settings_provisioning = true;
        app.assistant.settings_busy = true;
        app.assistant.settings_error = None;
        plugin_runtime::provision_assistant_async(app);
    }
    if plugin_runtime::server_running() && !app.assistant.settings_bootstrap_requested {
        app.assistant.settings_bootstrap_requested = true;
        plugins::action(app, "assistant_bootstrap", json!({}));
    }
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
            if ui_kit::small_icon_button_click(ui, icons::X, tr(locale, "Close")) {
                app.assistant.settings_open = false;
                app.assistant.settings_provision_requested = false;
            }
        });
    });
    ui.add_space(6.0);
    server_section(ui, app, locale);
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    model_section(ui, app, locale);
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    connection_section(ui, app, locale);
    if app.assistant.settings_provisioning {
        ui.add_space(6.0);
        let percent = app
            .plugins_modal
            .progress
            .as_ref()
            .filter(|progress| progress.plugin_id == plugin_runtime::ASSISTANT_ID)
            .map(|progress| progress.overall_percent)
            .unwrap_or(0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} — {}%",
                    tr(locale, "Installing OpenCode"),
                    percent
                ))
                .size(11.0)
                .color(theme::TEXT_MUTED),
            );
            if ui_kit::modal_button(
                ui,
                icons::X,
                tr(locale, "Cancel"),
                ModalButtonStyle::Secondary,
                90.0,
                true,
            ) {
                plugin_runtime::cancel_install();
            }
        });
    } else if app.assistant.settings_busy {
        ui.add_space(6.0);
        ui_kit::inline_loader(ui, tr(locale, "Loading…"));
    }
    if let Some(error) = &app.assistant.settings_error {
        ui.add_space(6.0);
        ui.label(RichText::new(error).size(11.0).color(theme::DANGER));
    }
}

fn server_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    // Packaged builds bundle OpenCode; dev builds without a resolved binary
    // auto-provision in the background (see provision_action/settings_area).
    // There is intentionally no Install button in either case.
    let available = plugin_runtime::assistant_installed();
    let bundled = plugin_runtime::assistant_bundled();
    let running = plugin_runtime::server_running();
    let (icon, text, color) = if running {
        (
            icons::CHECK_CIRCLE,
            tr(locale, "OpenCode server running"),
            theme::SUCCESS,
        )
    } else {
        (
            icons::MINUS_CIRCLE,
            tr(locale, "OpenCode server stopped"),
            theme::TEXT_MUTED,
        )
    };
    ui.label(
        RichText::new(format!("{icon} {text}"))
            .size(11.0)
            .color(color),
    );
    ui.add_space(4.0);

    let busy = app.assistant.settings_busy;
    if !available {
        // Auto-provisioning is in flight (or failed into settings_error
        // below): progress/error surface in settings_body, never a
        // "reinstall" dead end — dev downloads it by itself on Windows.
        ui.label(
            RichText::new(tr(locale, "Installing OpenCode"))
                .size(11.0)
                .color(theme::TEXT_MUTED),
        );
        return;
    }

    ui.horizontal(|ui| {
        if ui_kit::modal_button(
            ui,
            icons::PLAY,
            tr(locale, "Start OpenCode server"),
            ModalButtonStyle::Primary,
            150.0,
            !running && !busy,
        ) {
            plugins::action(app, "assistant_server_start", json!({}));
        }
        if ui_kit::modal_button(
            ui,
            icons::STOP,
            tr(locale, "Stop OpenCode server"),
            ModalButtonStyle::Secondary,
            150.0,
            running && !busy,
        ) {
            plugins::action(app, "assistant_server_stop", json!({}));
        }
    });
    // Only the legacy user-data copy can be removed; the bundled copy ships
    // with the editor and is never offered for uninstall.
    if !bundled {
        ui.add_space(6.0);
        if ui_kit::modal_button(
            ui,
            icons::TRASH,
            tr(locale, "Uninstall OpenCode"),
            ModalButtonStyle::Danger,
            ui.available_width(),
            !running && !busy,
        ) {
            app.assistant.settings_busy = true;
            app.plugins_modal.busy_id = Some(plugin_runtime::ASSISTANT_ID.to_string());
            plugins::action(
                app,
                "uninstall",
                json!({ "plugin_id": plugin_runtime::ASSISTANT_ID }),
            );
        }
        if running {
            ui.label(
                RichText::new(tr(locale, "Stop the OpenCode server before uninstalling."))
                    .size(10.0)
                    .color(theme::TEXT_MUTED),
            );
        }
    }
}

fn model_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.label(
        RichText::new(tr(locale, "Model"))
            .size(12.0)
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(4.0);
    if !plugin_runtime::server_running() {
        ui.label(
            RichText::new(tr(locale, "Start the OpenCode server to choose a model."))
                .size(11.0)
                .color(theme::TEXT_MUTED),
        );
        return;
    }
    let mut options: Vec<(String, String)> = vec![(
        String::new(),
        tr(locale, "Automatic (first free model)").to_string(),
    )];
    options.extend(
        app.assistant
            .settings_models
            .iter()
            .map(|model| (model.reference.clone(), model.name.clone())),
    );
    let mut selected = Some(
        app.assistant
            .settings_selected_model
            .clone()
            .unwrap_or_default(),
    );
    if ui_kit::combo_string(
        ui,
        "assistant_settings_model",
        ui.available_width(),
        &options,
        &mut selected,
    ) {
        let value = selected.unwrap_or_default();
        plugins::action(app, "set_model", json!({ "model": value }));
    }
    if let Some(error) = &app.assistant.settings_models_error {
        ui.label(RichText::new(error).size(11.0).color(theme::WARNING));
    }
    if !app.assistant.settings_models.iter().any(|model| model.free) {
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                locale,
                "No free models available. Connect your OpenCode account.",
            ))
            .size(11.0)
            .color(theme::TEXT_MUTED),
        );
    }
}

fn connection_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.label(
        RichText::new(tr(locale, "Model and connection"))
            .size(12.0)
            .strong()
            .color(theme::TEXT),
    );
    ui.add_space(4.0);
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(locale, "OpenCode Go token"))
                    .size(12.0)
                    .color(theme::TEXT_MUTED),
            );
            // No password variant exists in the widget catalog (and crates/ui
            // is out of scope here): mirror the old panel's password field.
            let width = (ui.available_width() - 88.0).max(110.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.assistant.settings_token)
                    .password(true)
                    .hint_text(tr(locale, "Paste your OpenCode Go API key"))
                    .desired_width(width),
            );
            if ui_kit::modal_button(
                ui,
                icons::PLUG,
                tr(locale, "Connect"),
                ModalButtonStyle::Primary,
                80.0,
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
        icons::ARROW_COUNTER_CLOCKWISE,
        tr(locale, "Connect OpenCode account"),
        ModalButtonStyle::Secondary,
        200.0,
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
    let stroke = egui::Stroke::new(1.5, theme::BORDER);
    painter.line_segment([top, tip], stroke);
    painter.line_segment([bottom, tip], stroke);
}

fn body(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, collapsed: bool) {
    header(ui, app, locale, collapsed);
    if collapsed {
        return;
    }
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    let reserved = COMPOSER_RESERVE
        + if app.assistant.proposals.is_empty() {
            0.0
        } else {
            PROPOSAL_RESERVE
        }
        + if matches!(app.assistant.status, ChatStatus::Error(_)) {
            ERROR_RESERVE
        } else {
            0.0
        }
        + if matches!(app.assistant.status, ChatStatus::Loading) {
            THINKING_RESERVE
        } else {
            0.0
        };
    history(ui, app, locale, reserved);
    proposal_card(ui, app, locale);
    error_banner(ui, app, locale);
    if matches!(app.assistant.status, ChatStatus::Loading) {
        thinking(ui, locale);
    }
    composer(ui, app, locale);
}

fn header(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, collapsed: bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("RAI-AGENT")
                .size(13.5)
                .strong()
                .color(theme::TEXT_ON_WHITE),
        );
        // Backend of the chat in use, independent from the server process: no
        // connection is announced when there is none ("OpenCode stopped" is
        // not shown anywhere).
        let kind = app.assistant.backend_kind();
        let color = match kind {
            BackendKind::OpenCode => theme::SUCCESS_ON_WHITE,
            BackendKind::Stub => theme::WARNING_ON_WHITE,
        };
        ui.label(
            RichText::new(format!("{} {}", icons::CIRCLE, kind.label(locale)))
                .size(9.5)
                .color(color),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui_kit::solid_icon_button_click(
                ui,
                icons::X,
                tr(locale, "Close"),
                theme::ACCENT,
                true,
            ) {
                app.assistant.open = false;
            }
            let (icon, hint) = if collapsed {
                (icons::CARET_UP, "Expand")
            } else {
                (icons::CARET_DOWN, "Collapse")
            };
            if ui_kit::solid_icon_button_click(ui, icon, tr(locale, hint), theme::ACCENT, true) {
                app.assistant.collapsed = !collapsed;
            }
            if !app.assistant.messages.is_empty()
                && !app.assistant.status.is_busy()
                && ui_kit::solid_icon_button_click(
                    ui,
                    icons::TRASH,
                    tr(locale, "Clear conversation"),
                    theme::ACCENT,
                    true,
                )
            {
                app.assistant.messages.clear();
            }
        });
    });
}

fn history(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, reserved: f32) {
    let height = (ui.available_height() - reserved).max(60.0);
    let backend = app.assistant.backend_kind();
    egui::ScrollArea::vertical()
        .id_salt("editor_assistant_history")
        .max_height(height)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if app.assistant.messages.is_empty() {
                empty_state(ui, locale, backend);
                return;
            }
            for message in &app.assistant.messages {
                bubble(ui, message, locale);
            }
        });
}

fn empty_state(ui: &mut egui::Ui, locale: Locale, backend: BackendKind) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Hi! I'm RAI-AGENT, your AI assistant. If you need anything, don't hesitate to ask me.",
        ))
        .size(13.0)
        .strong()
        .color(theme::TEXT_ON_WHITE),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Ask me about the engine or type /open <panel>, /grid on|off, /clear.",
        ))
        .size(11.5)
        .color(theme::TEXT_ON_WHITE_MUTED),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Commands always ask for confirmation before running.",
        ))
        .size(10.0)
        .color(theme::TEXT_ON_WHITE_MUTED),
    );
    if backend == BackendKind::Stub {
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                locale,
                "The OpenCode backend is not connected yet: the chat runs in offline placeholder mode.",
            ))
            .size(10.0)
            .color(theme::WARNING_ON_WHITE),
        );
    }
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
            if command.is_destructive() {
                ui.label(
                    RichText::new(tr(
                        locale,
                        "This action is destructive: it will ask for confirmation again.",
                    ))
                    .size(10.0)
                    .color(theme::DANGER_ON_WHITE),
                );
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let style = if command.is_destructive() {
                    ModalButtonStyle::Danger
                } else {
                    ModalButtonStyle::Primary
                };
                if ui_kit::modal_button(ui, icons::PLAY, tr(locale, "Run"), style, 110.0, true) {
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

fn composer(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.add_space(4.0);
    let busy = app.assistant.status.is_busy();
    let mut submitted = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 38.0).max(120.0);
        let field = ui
            .add_enabled_ui(!busy, |ui| {
                // White-bubble scope gets a white field: the catalog
                // text_field hardcodes dark INPUT_BG (dark theme).
                ui.add_sized(
                    [width, 26.0],
                    egui::TextEdit::singleline(&mut app.assistant.input)
                        .desired_width(width)
                        .background_color(egui::Color32::WHITE)
                        .margin(egui::Margin::symmetric(8, 4))
                        .hint_text(tr(locale, "Ask RAI-AGENT…")),
                )
            })
            .inner;
        if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            submitted = true;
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
    if submitted {
        app.assistant.send(locale);
    }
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
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            rgba.as_raw(),
        );
        *slot = Some(ctx.load_texture(name, color, egui::TextureOptions::LINEAR));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    #[test]
    fn unpinned_anchor_follows_the_content_rect_pinned_anchor_does_not() {
        // Pre-maximize restore size (80% of 1920x1080) vs maximized window.
        let restore = rect(0.0, 0.0, 1536.0, 864.0);
        let maximized = rect(0.0, 0.0, 1920.0, 1080.0);

        assert_eq!(pet_anchor(restore, None), egui::pos2(1416.0, 744.0));
        assert_eq!(pet_anchor(maximized, None), egui::pos2(1800.0, 960.0));

        let pinned = egui::pos2(300.0, 200.0);
        assert_eq!(pet_anchor(restore, Some(pinned)), pinned);
        assert_eq!(pet_anchor(maximized, Some(pinned)), pinned);

        // Tiny windows keep the old edge clamp.
        assert_eq!(
            pet_anchor(rect(0.0, 0.0, 100.0, 100.0), None),
            egui::pos2(EDGE_MARGIN, EDGE_MARGIN)
        );
    }

    #[test]
    fn greeting_starts_visible_first_mascot_click_opens_chat_when_configured() {
        let mut state = AssistantState::default();
        assert!(greeting_visible(&state));

        // First click dismisses the greeting AND opens chat in same click.
        assert_eq!(
            on_mascot_clicked(&mut state, true),
            MascotClickAction::OpenChat
        );
        assert!(state.greeting_dismissed);
        assert!(state.open);
        assert!(!state.settings_open);
        assert!(!state.collapsed);
        assert!(!greeting_visible(&state));

        // Chat open: click closes it even if configuration was lost since.
        assert_eq!(
            on_mascot_clicked(&mut state, false),
            MascotClickAction::CloseChat
        );
        assert!(!state.open);
        // Chat closed + still unconfigured: settings again, never stub chat.
        assert_eq!(
            on_mascot_clicked(&mut state, false),
            MascotClickAction::OpenSettings
        );
        assert!(state.settings_open);
        assert!(!state.open);
    }

    #[test]
    fn click_reopens_settings_when_still_unconfigured_after_closing_it() {
        // Greeting was dismissed via settings earlier; user closed settings
        // without configuring anything. Next click must reopen settings.
        let mut state = AssistantState::default();
        assert_eq!(
            on_mascot_clicked(&mut state, false),
            MascotClickAction::OpenSettings
        );
        on_gear_clicked(&mut state); // close settings, nothing configured
        assert!(!state.settings_open);

        assert_eq!(
            on_mascot_clicked(&mut state, false),
            MascotClickAction::OpenSettings
        );
        assert!(state.settings_open);
        assert!(!state.open);
    }

    #[test]
    fn mascot_click_closes_settings_without_opening_chat() {
        let mut state = AssistantState::default();
        state.greeting_dismissed = true;
        state.settings_open = true;
        state.settings_provision_requested = true;

        assert_eq!(
            on_mascot_clicked(&mut state, true),
            MascotClickAction::CloseSettings
        );
        assert!(!state.settings_open);
        assert!(!state.open);
        assert!(!state.settings_provision_requested);
    }

    #[test]
    fn configured_parts_cover_binary_server_and_model_combinations() {
        // No binary resolves.
        assert!(!assistant_configured_parts(false, true, true, true, true));
        // Server stopped.
        assert!(!assistant_configured_parts(true, false, true, true, true));
        // Installed + running but no model at all.
        assert!(!assistant_configured_parts(true, true, false, false, false));
        // Explicit Automatic preference (send path revalidates live).
        assert!(assistant_configured_parts(true, true, false, true, false));
        // Explicit selected model, cached free model.
        assert!(assistant_configured_parts(true, true, true, false, false));
        assert!(assistant_configured_parts(true, true, false, false, true));
    }

    #[test]
    fn provision_action_covers_bundled_legacy_and_guards() {
        // Packaged builds: bundled binary resolves -> no-op even if stopped.
        assert_eq!(
            provision_action(true, false, false, false, false),
            ProvisionAction::None
        );
        // Server already running -> nothing to provision.
        assert_eq!(
            provision_action(false, true, true, false, false),
            ProvisionAction::None
        );
        // Single-flight / once-per-open guards.
        assert_eq!(
            provision_action(false, true, false, true, false),
            ProvisionAction::None
        );
        assert_eq!(
            provision_action(false, false, false, false, true),
            ProvisionAction::None
        );
        // Dev legacy binary: only the server needs starting.
        assert_eq!(
            provision_action(false, true, false, false, false),
            ProvisionAction::StartServer
        );
        // Dev without any binary: download, then start (worker decides).
        assert_eq!(
            provision_action(false, false, false, false, false),
            ProvisionAction::DownloadAndStart
        );
    }

    #[test]
    fn first_mascot_click_opens_settings_when_not_configured() {
        let mut state = AssistantState::default();
        assert!(greeting_visible(&state));

        assert_eq!(
            on_mascot_clicked(&mut state, false),
            MascotClickAction::OpenSettings
        );
        assert!(state.greeting_dismissed);
        assert!(state.settings_open);
        assert!(!state.open);
        assert!(!greeting_visible(&state));
    }

    #[test]
    fn opening_chat_or_settings_dismisses_the_greeting() {
        let mut state = AssistantState::default();
        state.greeting_dismissed = true;
        state.collapsed = true;
        on_mascot_clicked(&mut state, true);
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
    fn greeting_sits_left_of_the_spawn_corner() {
        let pet = rect(1800.0, 960.0, PET_SIZE, PET_SIZE);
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
        // Center pushed ~5px out along the SE diagonal past the painted
        // edge (visual center to gear center distance ~33px): the on-edge
        // placement (~28px) and the corner anchor (~71px) both fail this.
        let offset = gear.center() - visual.center();
        assert!(offset.x > 15.0 && offset.y > 15.0);
        assert!((offset.x - offset.y).abs() < 1.0);
        assert!((30.0..=35.0).contains(&offset.length()));
        // ~5px beyond the previous on-edge center (72.6, 69.6 relative).
        let on_edge_center = egui::pos2(pet.left() + 72.6, pet.top() + 69.6);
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
