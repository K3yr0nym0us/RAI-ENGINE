use egui::{Align, Layout, RichText};
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

use super::state::*;

/// Settings popup opened from the mascot gear. Anchored where the chat
/// bubble sits (left of the pet), drawn last so it stays on top. Opening
/// it never downloads or installs anything: the binary ships next to the
/// editor (build time) and the server auto-starts at editor startup.
pub(super) fn settings_area(ctx: &egui::Context, app: &mut EditorApp, pet: egui::Rect) {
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

pub(super) fn settings_body(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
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

pub(super) fn connection_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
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
