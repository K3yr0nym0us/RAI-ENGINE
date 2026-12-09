//! RAI-AGENT mascot, chat speech bubble and settings popup.
//!
//! The assistant floats over the editor as a pet: only the mascot is visible
//! until it is clicked, then a tailed speech bubble opens next to it. A small
//! round gear at the mascot's bottom-right corner opens the settings popup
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
/// Size of the round gear button at the mascot's bottom-right corner.
const GEAR_BUTTON_SIZE: f32 = 28.0;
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
    bubble_area(ctx, app, pet);
    if app.assistant.settings_open {
        settings_area(ctx, app, pet);
    }
}

/// Floating mascot. Returns its on-screen rect so the bubble can attach to it.
fn pet_area(ctx: &egui::Context, app: &mut EditorApp) -> egui::Rect {
    let mood = pet_mood(app);
    ensure_mood_icon(ctx, &mut app.assistant, mood);
    let texture = mood_texture(&app.assistant, mood).cloned();

    let area = egui::Area::new(egui::Id::new("editor_assistant_pet"))
        .order(egui::Order::Foreground)
        .movable(true)
        .sense(egui::Sense::click_and_drag())
        .default_pos(default_pet_pos(ctx))
        .show(ctx, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(PET_SIZE, PET_SIZE), egui::Sense::hover());
            let hovered = ui.rect_contains_pointer(rect);
            if hovered || app.assistant.open {
                ui.painter().circle_filled(
                    rect.center(),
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
            let image_rect = rect.translate(egui::vec2(0.0, bob));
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
            // Small round gray gear at the bottom-right corner: opens the
            // settings popup without toggling the chat bubble.
            let gear_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 16.0, rect.bottom() - 16.0),
                egui::vec2(GEAR_BUTTON_SIZE, GEAR_BUTTON_SIZE),
            );
            let mut gear_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(gear_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
            );
            let (_, gear_response) = gear_ui.allocate_exact_size(
                egui::vec2(GEAR_BUTTON_SIZE, GEAR_BUTTON_SIZE),
                egui::Sense::click(),
            );
            let gear_hovered = gear_response.hovered();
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
            painter.text(
                gear_rect.center(),
                egui::Align2::CENTER_CENTER,
                icons::GEAR_SIX,
                egui::FontId::proportional(15.0),
                egui::Color32::WHITE,
            );
            (rect, gear_response.clicked())
        });

    let (_, gear_clicked) = area.inner;
    let rect = area.response.rect;
    if gear_clicked {
        app.assistant.settings_open = !app.assistant.settings_open;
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
        app.assistant.open = !app.assistant.open;
        if app.assistant.open {
            app.assistant.collapsed = false;
        }
    }
    rect
}

/// Spawn position: bottom-right corner of the full editor window (over the
/// right sidebar, where the old sidebar assistant section used to sit), not
/// the engine viewport. Only applies until the mascot is dragged: its
/// position then lives in the egui Area state.
fn default_pet_pos(ctx: &egui::Context) -> egui::Pos2 {
    let content = ctx.content_rect();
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
                .fill(theme::PANEL_BG)
                .stroke(egui::Stroke::new(1.5, theme::BORDER))
                .corner_radius(14)
                .inner_margin(egui::Margin::same(BUBBLE_MARGIN as i8))
                .show(ui, |ui| {
                    ui.set_width(BUBBLE_WIDTH - BUBBLE_MARGIN * 2.0);
                    ui.set_height(height - BUBBLE_MARGIN * 2.0);
                    body(ui, app, locale, collapsed);
                });
            let rect = frame.response.rect;
            let tip_y = pet
                .center()
                .y
                .clamp(rect.top() + 22.0, rect.bottom() - 22.0);
            speech_tail(ui.painter(), rect, tip_y, tail);
        });
}

/// Settings popup opened from the mascot gear. Anchored where the chat
/// bubble sits (left of the pet), drawn last so it stays on top.
fn settings_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
    let locale = app.cli.locale;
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
    if app.assistant.settings_busy && !app.assistant.settings_installing {
        ui.add_space(6.0);
        ui_kit::inline_loader(ui, tr(locale, "Loading…"));
    }
    if let Some(error) = &app.assistant.settings_error {
        ui.add_space(6.0);
        ui.label(RichText::new(error).size(11.0).color(theme::DANGER));
    }
}

fn server_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let installed = plugin_runtime::assistant_installed();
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

    if app.assistant.settings_installing {
        let progress = app
            .plugins_modal
            .progress
            .as_ref()
            .filter(|item| item.plugin_id == plugin_runtime::ASSISTANT_ID)
            .cloned();
        let phase = progress.as_ref().map(|item| item.phase.as_str());
        let label = match phase {
            Some("opencode") => tr(locale, "Downloading OpenCode…"),
            Some("extracting") => tr(locale, "Installing…"),
            Some("preparing") => tr(locale, "Preparing assistant workspace…"),
            _ => tr(locale, "Preparing download…"),
        };
        ui.label(RichText::new(label).size(12.0).strong().color(theme::TEXT));
        let indeterminate = matches!(phase, Some("extracting" | "preparing"));
        let percent = progress.as_ref().map_or(0, |item| item.overall_percent);
        ui.add(
            egui::ProgressBar::new(if indeterminate {
                0.35
            } else {
                percent as f32 / 100.0
            })
            .desired_width(ui.available_width())
            .text(RichText::new(if indeterminate {
                "…".to_string()
            } else {
                format!("{percent}%")
            }))
            .animate(indeterminate),
        );
        ui.add_space(6.0);
        if ui_kit::modal_button(
            ui,
            icons::X,
            tr(locale, "Cancel"),
            ModalButtonStyle::Secondary,
            ui.available_width(),
            !app.plugins_modal.cancelling,
        ) {
            plugins::action(app, "cancel", json!({}));
        }
        return;
    }

    let busy = app.assistant.settings_busy;
    if !installed {
        if plugin_runtime::assistant_install_available() {
            if ui_kit::modal_button(
                ui,
                icons::DOWNLOAD,
                tr(locale, "Install OpenCode"),
                ModalButtonStyle::Primary,
                ui.available_width(),
                !busy,
            ) {
                app.assistant.settings_installing = true;
                app.plugins_modal.busy_id = Some(plugin_runtime::ASSISTANT_ID.to_string());
                app.plugins_modal.cancelling = false;
                app.plugins_modal.progress = None;
                plugins::action(
                    app,
                    "install",
                    json!({ "plugin_id": plugin_runtime::ASSISTANT_ID }),
                );
            }
        } else {
            let _ = ui_kit::modal_button(
                ui,
                icons::DOWNLOAD,
                tr(locale, "Publication pending"),
                ModalButtonStyle::Secondary,
                ui.available_width(),
                false,
            );
            ui.label(
                RichText::new(tr(locale, "The Linux artifact is not published yet."))
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
        }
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
    ui.add_space(6.0);
    if ui_kit::modal_button(
        ui,
        icons::TRASH,
        tr(locale, "Uninstall OpenCode"),
        ModalButtonStyle::Danger,
        ui.available_width(),
        !running && !busy,
    ) {
        app.assistant.settings_installing = true;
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
fn speech_tail(painter: &egui::Painter, rect: egui::Rect, tip_y: f32, side: TailSide) {
    let (base_x, direction) = match side {
        TailSide::Right => (rect.right(), 1.0),
        TailSide::Left => (rect.left(), -1.0),
    };
    let top = egui::pos2(base_x - direction * 2.0, tip_y - 9.0);
    let bottom = egui::pos2(base_x - direction * 2.0, tip_y + 9.0);
    let tip = egui::pos2(base_x + direction * TAIL_LENGTH, tip_y);
    painter.add(egui::Shape::convex_polygon(
        vec![top, bottom, tip],
        theme::PANEL_BG,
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
                .color(theme::TEXT),
        );
        // Backend of the chat in use, independent from the server process: no
        // connection is announced when there is none ("OpenCode stopped" is
        // not shown anywhere).
        let kind = app.assistant.backend_kind();
        let color = match kind {
            BackendKind::OpenCode => theme::SUCCESS,
            BackendKind::Stub => theme::WARNING,
        };
        ui.label(
            RichText::new(format!("{} {}", icons::CIRCLE, kind.label(locale)))
                .size(9.5)
                .color(color),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui_kit::small_icon_button_click(ui, icons::X, tr(locale, "Close")) {
                app.assistant.open = false;
            }
            let (icon, hint) = if collapsed {
                (icons::CARET_UP, "Expand")
            } else {
                (icons::CARET_DOWN, "Collapse")
            };
            if ui_kit::small_icon_button_click(ui, icon, tr(locale, hint)) {
                app.assistant.collapsed = !collapsed;
            }
            if !app.assistant.messages.is_empty()
                && !app.assistant.status.is_busy()
                && ui_kit::small_icon_button_click(
                    ui,
                    icons::TRASH,
                    tr(locale, "Clear conversation"),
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
        .color(theme::TEXT),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Ask me about the engine or type /open <panel>, /grid on|off, /clear.",
        ))
        .size(11.5)
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Commands always ask for confirmation before running.",
        ))
        .size(10.0)
        .color(theme::TEXT_MUTED),
    );
    if backend == BackendKind::Stub {
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(
                locale,
                "The OpenCode backend is not connected yet: the chat runs in offline placeholder mode.",
            ))
            .size(10.0)
            .color(theme::WARNING),
        );
    }
}

fn bubble(ui: &mut egui::Ui, message: &ChatMessage, locale: Locale) {
    let (icon, accent, fill) = match message.role {
        Role::User => (icons::USER, theme::INFO, theme::INPUT_BG),
        Role::Assistant => (icons::ROBOT, theme::SUCCESS, theme::SIDEBAR_BG),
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
                    .color(theme::TEXT),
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
                .color(theme::TEXT_MUTED),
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
        .fill(theme::WARNING.linear_multiply(0.08))
        .stroke(egui::Stroke::new(1.0, theme::WARNING))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::WARNING)
                        .size(12.0)
                        .color(theme::WARNING),
                );
                ui.label(
                    RichText::new(tr(locale, "The assistant wants to run a command"))
                        .size(11.0)
                        .strong()
                        .color(theme::WARNING),
                );
            });
            ui.label(
                RichText::new(command.label(locale))
                    .size(12.5)
                    .color(theme::TEXT),
            );
            if command.is_destructive() {
                ui.label(
                    RichText::new(tr(
                        locale,
                        "This action is destructive: it will ask for confirmation again.",
                    ))
                    .size(10.0)
                    .color(theme::DANGER),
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
        .fill(theme::DANGER.linear_multiply(0.10))
        .stroke(egui::Stroke::new(1.0, theme::DANGER))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(locale, "The assistant failed"))
                    .size(11.0)
                    .strong()
                    .color(theme::DANGER),
            );
            ui.label(RichText::new(error).size(11.0).color(theme::TEXT));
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
                ui_kit::text_field_sized(
                    ui,
                    width,
                    &mut app.assistant.input,
                    tr(locale, "Ask RAI-AGENT…"),
                )
            })
            .inner;
        if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            submitted = true;
        }
        if busy {
            if ui_kit::small_icon_button_click(ui, icons::STOP, tr(locale, "Stop")) {
                app.assistant.cancel();
            }
        } else if ui_kit::small_icon_button_click(ui, icons::PAPER_PLANE_TILT, tr(locale, "Send")) {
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
