//! Floating RAI-AGENT chat window and the right-sidebar entry point.
//!
//! The window is a top-level [`egui::Window`] drawn after the editor frame, so
//! it floats over the scene and the sidebars and can be moved, collapsed,
//! resized or closed without being trapped in a panel. The conversation state,
//! backend boundary and command catalog live in `crate::editor::assistant`.

use egui::RichText;
use egui_phosphor::regular as icons;

use crate::editor::app::EditorApp;
use crate::editor::assistant::{BackendKind, ChatMessage, ChatStatus, Role};
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

/// Height reserved for the composer plus the status line.
const COMPOSER_RESERVE: f32 = 58.0;
/// Height reserved for a pending command confirmation card.
const PROPOSAL_RESERVE: f32 = 104.0;
/// Fixed height of the assistant section at the bottom of the right sidebar.
const SIDEBAR_SECTION_HEIGHT: f32 = 84.0;

/// Draws the floating chat. Called every frame: streaming continues even when
/// the window is closed, so reopening it shows the finished reply.
pub(crate) fn show(ctx: &egui::Context, app: &mut EditorApp) {
    app.assistant.poll();
    if app.assistant.status.is_busy() {
        // Streaming is driven by backend polls: keep frames coming while busy.
        ctx.request_repaint();
    }
    if !app.assistant.open {
        return;
    }
    let locale = app.cli.locale;
    let mut open = true;
    egui::Window::new(format!(
        "{}  {}",
        icons::ROBOT,
        tr(locale, "RAI-AGENT assistant")
    ))
    .id(egui::Id::new("editor_assistant_chat"))
    .open(&mut open)
    .collapsible(true)
    .resizable(true)
    .default_size([430.0, 520.0])
    .min_width(340.0)
    .min_height(260.0)
    .default_pos(ctx.content_rect().center() - egui::vec2(215.0, 260.0))
    .frame(
        egui::Frame::popup(&ctx.style_of(egui::Theme::Dark))
            .fill(theme::PANEL_BG)
            .stroke(egui::Stroke::new(1.0, theme::BORDER))
            .inner_margin(egui::Margin::same(12)),
    )
    .show(ctx, |ui| body(ui, app, locale));
    app.assistant.open = open;
}

/// Bottom section of the right sidebar: AI-AGENT icon plus the chat entry.
pub(crate) fn sidebar_section(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    ensure_icon(ui.ctx(), &mut app.assistant.icon);
    ui.horizontal(|ui| {
        assistant_icon(ui, app.assistant.icon.as_ref(), 26.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("RAI-AGENT")
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT),
            );
            let running = plugin_runtime::server_running();
            let (text, color) = if running {
                (tr(locale, "OpenCode running"), theme::SUCCESS)
            } else {
                (tr(locale, "OpenCode stopped"), theme::TEXT_MUTED)
            };
            ui.label(RichText::new(text).size(10.0).color(color));
        });
    });
    ui.add_space(6.0);
    if ui_kit::wide_button_click_sized(
        ui,
        ui.available_width(),
        icons::CHAT,
        tr(locale, "Chat with me"),
        "",
        theme::INFO,
    ) {
        app.assistant.open = true;
    }
}

/// Height the right sidebar must reserve for [`sidebar_section`].
pub(crate) const fn sidebar_section_height() -> f32 {
    SIDEBAR_SECTION_HEIGHT
}

fn body(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ensure_icon(ui.ctx(), &mut app.assistant.icon);
    header(ui, app, locale);
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);

    let reserved = COMPOSER_RESERVE
        + if app.assistant.proposals.is_empty() {
            0.0
        } else {
            PROPOSAL_RESERVE
        };
    history(ui, app, locale, reserved);
    proposal_card(ui, app, locale);
    error_banner(ui, app, locale);
    if matches!(app.assistant.status, ChatStatus::Loading) {
        ui_kit::inline_loader(ui, tr(locale, "Thinking…"));
    }
    composer(ui, app, locale);
}

fn header(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.horizontal(|ui| {
        assistant_icon(ui, app.assistant.icon.as_ref(), 24.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("RAI-AGENT")
                    .size(13.5)
                    .strong()
                    .color(theme::TEXT),
            );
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
                    .size(10.0)
                    .color(color),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui_kit::small_icon_button_click(
                ui,
                icons::GEAR_SIX,
                tr(locale, "Assistant settings"),
            ) {
                app.plugins_modal.open = true;
                plugins::request_snapshot(app);
            }
            // Backend del chat en uso, independiente de si el servidor OpenCode
            // está arrancado: no se anuncia una conexión que no existe.
            let kind = app.assistant.backend_kind();
            let color = match kind {
                BackendKind::OpenCode => theme::SUCCESS,
                BackendKind::Stub => theme::WARNING,
            };
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    tr(locale, "Chat backend"),
                    kind.label(locale)
                ))
                .size(9.5)
                .color(color),
            );
        });
    });
}

fn history(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale, reserved: f32) {
    let height = (ui.available_height() - reserved).max(140.0);
    let backend = app.assistant.backend_kind();
    egui::ScrollArea::vertical()
        .id_salt("editor_assistant_history")
        .max_height(height)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if app.assistant.messages.is_empty() {
                empty_state(ui, app.assistant.icon.as_ref(), locale, backend);
                return;
            }
            for message in &app.assistant.messages {
                bubble(ui, message, locale);
            }
        });
}

fn empty_state(
    ui: &mut egui::Ui,
    icon: Option<&egui::TextureHandle>,
    locale: Locale,
    backend: BackendKind,
) {
    ui.add_space(18.0);
    ui.vertical_centered(|ui| {
        assistant_icon(ui, icon, 44.0);
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr(locale, "Hi, I'm RAI-AGENT"))
                .size(14.0)
                .strong()
                .color(theme::TEXT),
        );
        ui.label(
            RichText::new(tr(
                locale,
                "Ask me about the engine or type /open <panel>, /grid on|off, /clear.",
            ))
            .size(11.5)
            .color(theme::TEXT_MUTED),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr(
                locale,
                "Commands always ask for confirmation before running.",
            ))
            .size(10.0)
            .color(theme::TEXT_MUTED),
        );
        if backend == BackendKind::Stub {
            ui.label(
                RichText::new(tr(
                    locale,
                    "The OpenCode backend is not connected yet: the chat runs in offline placeholder mode.",
                ))
                .size(10.0)
                .color(theme::WARNING),
            );
        }
    });
}

fn bubble(ui: &mut egui::Ui, message: &ChatMessage, locale: Locale) {
    let (icon, accent, fill) = match message.role {
        Role::User => (icons::USER, theme::INFO, theme::INPUT_BG),
        Role::Assistant => (icons::ROBOT, theme::SUCCESS, theme::SIDEBAR_BG),
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(6)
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

fn proposal_card(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    let Some(command) = app.assistant.proposals.front().cloned() else {
        return;
    };
    ui.add_space(4.0);
    egui::Frame::new()
        .fill(theme::WARNING.linear_multiply(0.08))
        .stroke(egui::Stroke::new(1.0, theme::WARNING))
        .corner_radius(6)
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
        .corner_radius(6)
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
        let width = (ui.available_width() - 38.0).max(140.0);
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

fn assistant_icon(ui: &mut egui::Ui, icon: Option<&egui::TextureHandle>, size: f32) {
    if let Some(texture) = icon {
        ui.image((texture.id(), egui::vec2(size, size)));
    } else {
        ui.label(
            RichText::new(icons::ROBOT)
                .size(size * 0.8)
                .color(theme::INFO),
        );
    }
}

/// Loads the RAI-AGENT icon once per egui context.
fn ensure_icon(ctx: &egui::Context, slot: &mut Option<egui::TextureHandle>) {
    if slot.is_some() {
        return;
    }
    let bytes = include_bytes!("../../../../../assets/RAI-AGENT.png");
    if let Ok(image) = image::load_from_memory(bytes) {
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            rgba.as_raw(),
        );
        *slot = Some(ctx.load_texture("rai_agent_chat_icon", color, egui::TextureOptions::LINEAR));
    }
}
