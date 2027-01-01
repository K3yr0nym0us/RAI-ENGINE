use std::time::{Duration, Instant};

use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assistant::AssistantState;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;

use super::bubble::{bubble_area, speech_tail};
use super::state::*;

pub(super) fn ensure_mood_icon(ctx: &egui::Context, state: &mut AssistantState, mood: PetMood) {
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
        PetMood::Working => {
            ensure_icon(
                ctx,
                &mut state.icon_working,
                "rai_agent_pet_working",
                WORKING_BYTES,
            );
        }
        PetMood::Error => {
            ensure_icon(
                ctx,
                &mut state.icon_error,
                "rai_agent_pet_error",
                ERROR_BYTES,
            );
        }
    }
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
pub(super) fn paint_filled_gear(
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
pub(super) fn pet_area(ctx: &egui::Context, app: &mut EditorApp, fade_alpha: f32) -> egui::Rect {
    let mood = pet_mood(app);
    ensure_mood_icon(ctx, &mut app.assistant, mood);
    let texture = mood_texture(&app.assistant, mood).cloned();

    // fixed_pos is recomputed every frame: until the first drag ends the
    // anchor is the current window corner, so maximize-on-launch/resize
    // settles the mascot into the true corner (a one-time default_pos can
    // stick to the pre-maximize restore-size rect of the first frames).
    // movable(true) must follow fixed_pos (fixed_pos clears movable in
    // egui 0.36) or the drag would never register its movement.
    let content = ctx.content_rect();
    let toast_lift = crate::editor::ui::task_toasts::agent_bottom_lift(
        content,
        app.right_sidebar_rect,
        app.right_sidebar_footer_rect,
        app.background_tasks.tasks().len(),
        PET_BOTTOM_MARGIN,
    );
    let anchor = pet_anchor(content, app.assistant.pet_pinned_pos, toast_lift);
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

/// Small white comic greeting bubble left of the mascot (same side/flip
/// as the chat bubble, vertically centered on it). Anchored to the mascot
/// rect, so it follows drags and the unpinned spawn anchor. Clicking it
/// dismisses. `fade_alpha` (0..=1) fades the bubble fill, border, tail
/// and text together with the mascot artwork.
pub(super) fn greeting_area(
    ctx: &egui::Context,
    app: &mut EditorApp,
    pet: egui::Rect,
    fade_alpha: f32,
) {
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

/// Loads one RAI-AGENT pose once per egui context.
pub(super) fn ensure_icon(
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

/// Draws the mascot and the chat bubble.
/// Called every frame: streaming continues even when the bubble is closed,
/// so reopening it shows the reply. Painting is gated on
/// [`assistant_pet_visible`] (engine ready); the auto-start, bootstrap and
/// `poll()` above the gate always run, so a hidden mascot never interrupts
/// an in-flight turn.
/// Startup auto-start kick, fired once on the first frame when the system
/// OpenCode CLI is installed.
static SERVER_AUTO_STARTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    let project_dir = app.project_dir.clone();
    app.assistant
        .sync_project(project_dir.as_deref(), plugin_runtime::server_ready());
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
    app.assistant
        .sync_project(project_dir.as_deref(), plugin_runtime::server_ready());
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
    // Quiet connection poll while settings is open: an account OAuth login
    // completes in the browser without any editor event, so the window must
    // keep asking the server until the credential appears.
    if app.assistant.settings_open && running_now {
        let poll_now = Instant::now();
        if !app.assistant.settings_busy
            && connection_refresh_due(
                app.assistant.settings_connection_checked_at,
                app.assistant.settings_connection_refreshing,
                poll_now,
            )
        {
            app.assistant.settings_connection_checked_at = Some(poll_now);
            plugins::action(app, "assistant_connection", json!({}));
        }
        ctx.request_repaint_after(SETTINGS_CONNECTION_REFRESH);
    }
    app.assistant.set_repaint_context(ctx);
    app.assistant.poll();
    if let Some(permission) = app.assistant.take_auto_permission_reply() {
        plugins::action(
            app,
            "permission_reply",
            json!({
                "session_id": &permission.session_id,
                "request_id": &permission.request_id,
                "decision": "once",
            }),
        );
    }
    if app.assistant.open {
        app.assistant.unread = false;
    }
    if app.assistant.status.is_busy() {
        // Streaming is driven by backend polls: keep frames coming while busy.
        ctx.request_repaint();
    } else if app.assistant.has_background_worker() {
        // Background subagent reports and permission retractions can arrive
        // while idle: poll them without requiring user input.
        ctx.request_repaint_after(Duration::from_millis(250));
    }
    // Visibility gate (painting only): hidden until the engine is Ready.
    // Everything above (auto-start, bootstrap, poll) already ran ungated.
    let gate_open = assistant_pet_visible(app.status);
    if gate_open {
        // Decode the current pose before the spawn sequence advances
        // below, so the PNG decode/resize cost is absorbed by the spawn
        // delay (the mascot is not drawn yet anyway) instead of eating
        // into the first presented fade frame. Runs on every gate-open
        // frame including during the delay; a no-op once loaded. Only
        // the current pose is preloaded (`pet_area` still ensures
        // whichever pose becomes current later, e.g. working/error/pointing);
        // preloading every pose would decode unseen images on the gate-open
        // frame.
        let mood = pet_mood(app);
        ensure_mood_icon(ctx, &mut app.assistant, mood);
        ensure_icon(
            ctx,
            &mut app.assistant.greeting_wave,
            "rai_agent_greeting_wave",
            WAVE_BYTES,
        );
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
}
