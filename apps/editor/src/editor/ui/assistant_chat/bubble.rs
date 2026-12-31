use egui::{Align, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::assistant::{ChatMessage, ChatStatus, MessageDelivery, Role};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

use super::state::*;

pub(super) fn bubble_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
    if !app.assistant.open {
        return;
    }
    let locale = app.cli.locale;
    let collapsed = app.assistant.collapsed;
    let content = ctx.content_rect();
    let user_size = app.assistant.bubble_user_size;
    let bubble_width = effective_bubble_size(0.0, user_size, content).x;
    let composer_metrics = composer_layout(
        ctx,
        &app.assistant.input,
        bubble_width,
        app.assistant.status.is_busy(),
    );
    let composer_height = composer_metrics.block_height;
    let height = if collapsed {
        BUBBLE_COLLAPSED_HEIGHT
    } else {
        chat_bubble_height(
            &app.assistant.messages,
            app.assistant.models_picker_open,
            models_suggestion_shown(&app.assistant),
            !app.assistant.proposals.is_empty(),
            !app.assistant.permission_requests.is_empty(),
            matches!(app.assistant.status, ChatStatus::Error(_)),
            matches!(app.assistant.status, ChatStatus::Loading),
            composer_height,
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
                        body(
                            ui,
                            app,
                            locale,
                            collapsed,
                            size.y,
                            user_size.is_some(),
                            composer_height,
                            composer_metrics,
                        );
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

/// Rounded tail joining the bubble with the mascot, like the CSS overlay's
/// rotated square/triangle. Painted after the frame so it covers its border.
pub(super) fn speech_tail(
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

pub(super) fn body(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    locale: Locale,
    collapsed: bool,
    effective_height: f32,
    user_sized: bool,
    composer_height: f32,
    composer_metrics: ComposerLayout,
) {
    header(ui, app, locale, collapsed);
    if collapsed {
        return;
    }
    ui.add_space(4.0);

    history(
        ui,
        app,
        locale,
        effective_height,
        user_sized,
        composer_height,
    );
    permission_card(ui, app, locale);
    proposal_card(ui, app, locale);
    error_banner(ui, app, locale);
    if matches!(app.assistant.status, ChatStatus::Loading) {
        thinking(ui, locale);
    }
    models_picker(ui, app, locale);
    composer(ui, app, locale, composer_metrics);
}

pub(super) fn header(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, collapsed: bool) {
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
                app.assistant.new_chat();
            }
        });
    });
}

pub(super) fn history(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    locale: Locale,
    effective_height: f32,
    user_sized: bool,
    composer_height: f32,
) {
    egui::ScrollArea::vertical()
        .id_salt("editor_assistant_history")
        .max_height(history_allowance(
            &app.assistant.messages,
            app.assistant.models_picker_open,
            models_suggestion_shown(&app.assistant),
            !app.assistant.proposals.is_empty(),
            !app.assistant.permission_requests.is_empty(),
            matches!(app.assistant.status, ChatStatus::Error(_)),
            matches!(app.assistant.status, ChatStatus::Loading),
            composer_height,
            effective_height,
            user_sized,
        ))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if app.assistant.messages.is_empty() {
                empty_state(ui, app, locale);
                return;
            }
            let mut cancel_pending = None;
            for message in &app.assistant.messages {
                if let Some(local_id) = bubble(ui, message, locale) {
                    cancel_pending = Some(local_id);
                }
            }
            if let Some(local_id) = cancel_pending {
                app.assistant.cancel_pending_message(local_id);
            }
        });
}

pub(super) fn empty_state(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.add_space(8.0);
    let text = tr(
        locale,
        "Hi! I'm RAI-AGENT, your AI assistant.\nFeel free to ask me anything about the engine.",
    );
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(texture) = &app.assistant.greeting_wave {
            ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(
                texture.id(),
                egui::vec2(15.0, 15.0),
            )));
        }
        ui.label(
            RichText::new(first)
                .size(13.0)
                .strong()
                .color(theme::TEXT_ON_WHITE),
        );
    });
    if !rest.is_empty() {
        ui.label(
            RichText::new(rest)
                .size(13.0)
                .strong()
                .color(theme::TEXT_ON_WHITE),
        );
    }
}

/// Draws one conversation bubble; returns a pending message id to cancel when
/// its cancel button was clicked.
pub(super) fn bubble(ui: &mut egui::Ui, message: &ChatMessage, locale: Locale) -> Option<u64> {
    let (icon, accent, fill) = match message.role {
        Role::User => (icons::USER, theme::INFO_ON_WHITE, theme::BUBBLE_USER_BG),
        Role::Assistant => (icons::ROBOT, theme::SUCCESS, theme::BUBBLE_ASSISTANT_BG),
    };
    let mut cancel_pending = None;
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
            if message.role == Role::User {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let status = match message.delivery {
                        MessageDelivery::Pending => tr(locale, "Pending"),
                        MessageDelivery::Received => tr(locale, "Received"),
                        MessageDelivery::Failed => tr(locale, "Not sent"),
                        MessageDelivery::Cancelled => tr(locale, "Cancelled"),
                    };
                    ui_kit::hint(ui, status);
                    if message.delivery == MessageDelivery::Pending
                        && let Some(local_id) = message.local_id
                        && ui_kit::icon_action(
                            ui,
                            icons::X,
                            16.0,
                            theme::TEXT_ON_WHITE_MUTED,
                            tr(locale, "Cancel send"),
                        )
                    {
                        cancel_pending = Some(local_id);
                    }
                });
            }
        });
    ui.add_space(6.0);
    cancel_pending
}

pub(super) fn thinking(ui: &mut egui::Ui, locale: Locale) {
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

pub(super) fn permission_card(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let Some(permission) = app.assistant.permission_requests.first().cloned() else {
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
                    RichText::new(icons::GLOBE)
                        .size(12.0)
                        .color(theme::WARNING_ON_WHITE),
                );
                ui.label(
                    RichText::new(tr(locale, "The assistant needs your permission"))
                        .size(11.0)
                        .strong()
                        .color(theme::WARNING_ON_WHITE),
                );
            });
            let detail = if matches!(
                permission.action.as_str(),
                "rai_engine_agent_camera" | "rai_engine_screenshot"
            ) {
                tr(locale, "Camera").to_string()
            } else if permission.resources.is_empty() {
                permission.action.clone()
            } else {
                format!(
                    "{} · {}",
                    permission.action,
                    permission.resources.join(", ")
                )
            };
            ui.label(RichText::new(detail).size(11.0).color(theme::TEXT_ON_WHITE));
            if let Some(error) = app.assistant.permission_error.clone() {
                ui.label(
                    RichText::new(error)
                        .size(11.0)
                        .color(theme::DANGER_ON_WHITE),
                );
            }
            ui.add_space(4.0);
            let enabled = !app.assistant.permission_busy;
            ui.horizontal(|ui| {
                if ui_kit::modal_button(
                    ui,
                    icons::CHECK,
                    tr(locale, "Yes, allow"),
                    ModalButtonStyle::Primary,
                    130.0,
                    enabled,
                ) {
                    plugins::action(
                        app,
                        "permission_reply",
                        json!({
                            "session_id": &permission.session_id,
                            "request_id": &permission.request_id,
                            "decision": "once",
                            "grant": &permission.action,
                        }),
                    );
                }
                if ui_kit::modal_button(
                    ui,
                    icons::X,
                    tr(locale, "Reject"),
                    ModalButtonStyle::Secondary,
                    110.0,
                    enabled,
                ) {
                    plugins::action(
                        app,
                        "permission_reply",
                        json!({
                            "session_id": &permission.session_id,
                            "request_id": &permission.request_id,
                            "decision": "reject",
                        }),
                    );
                }
            });
        });
}

pub(super) fn proposal_card(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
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
                            app.push_log(format!("[AI-AGENT] {}", command.label(locale)), false);
                        }
                        Err(error) => {
                            app.push_log(
                                format!("[AI-AGENT] {}: {error}", tr(locale, "Command failed")),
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

pub(super) fn error_banner(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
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
pub(super) fn models_picker(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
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

pub(super) fn composer(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    locale: Locale,
    layout: ComposerLayout,
) {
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
        let buttons = if busy { 76.0 } else { 38.0 };
        let width = (ui.available_width() - buttons).max(120.0);
        // The TextEdit owns its white fill and border directly; no extra
        // wrapper frame that could steal height or clip the input.
        let field = ui
            .allocate_ui_with_layout(
                egui::vec2(width, layout.field_height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(width);
                    egui::ScrollArea::vertical()
                        .id_salt("editor_assistant_composer_scroll")
                        .max_height(layout.field_height)
                        .min_scrolled_height(0.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let field_width = ui.available_width();
                            ui.add(
                                egui::TextEdit::multiline(&mut app.assistant.input)
                                    // Stable id: suggestion/picker insertions
                                    // above must never re-id this field (that reset its
                                    // focus state when typing "/").
                                    .id(egui::Id::new("editor_assistant_composer"))
                                    .desired_width(field_width)
                                    .desired_rows(1)
                                    .vertical_align(egui::Align::Center)
                                    .min_size(egui::vec2(0.0, layout.field_height))
                                    // Shift+Enter inserts a newline; plain Enter submits below.
                                    .return_key(egui::KeyboardShortcut::new(
                                        egui::Modifiers::SHIFT,
                                        egui::Key::Enter,
                                    ))
                                    // The TextEdit itself paints the single border and fill.
                                    .frame(
                                        egui::Frame::new()
                                            .fill(egui::Color32::WHITE)
                                            .stroke(egui::Stroke::new(
                                                1.5,
                                                theme::OUTLINE_SECONDARY,
                                            ))
                                            .corner_radius(6)
                                            .inner_margin(egui::Margin::symmetric(7, 3)),
                                    )
                                    .hint_text(tr(locale, "Ask RAI-AGENT.")),
                            )
                        })
                        .inner
                },
            )
            .inner;
        if field.has_focus() && ui.input(|input| plain_enter_pressed(&input.events)) {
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
        if busy
            && ui_kit::solid_icon_button_click(
                ui,
                icons::STOP,
                tr(locale, "Stop"),
                theme::DANGER,
                true,
            )
        {
            app.assistant.cancel();
        }
        if ui_kit::solid_icon_button_click(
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
