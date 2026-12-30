use egui::RichText;
use egui_phosphor::regular as icons;
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::cli::Locale;
use crate::editor::i18n::tr;
use crate::editor::plugin_runtime;
use crate::editor::plugins;
use crate::editor::theme;
use crate::editor::ui::components::{self as ui_kit, ModalButtonStyle};

use super::state::close_settings_state;

const DISCONNECT_WIDTH: f32 = 130.0;
const CONNECT_WIDTH: f32 = 110.0;

/// Closes the settings window (X, Esc or footer button).
pub(crate) fn close_settings(app: &mut EditorApp) {
    close_settings_state(&mut app.assistant);
}

/// Body of the native settings window. Opening it never downloads or installs
/// anything: the assistant uses the OpenCode CLI installed on the system and
/// asks the user to install it when missing.
pub(crate) fn show_settings_in_window(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    ui_kit::modal_panel(ui, |ui| {
        if !plugin_runtime::assistant_installed() {
            missing_opencode_section(ui, app, locale);
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
        }
        connection_section(ui, app, locale);
        if app.assistant.settings_busy {
            ui.add_space(6.0);
            ui_kit::inline_loader(ui, tr(locale, "Loading…"));
        }
        if let Some(error) = &app.assistant.settings_error {
            ui.add_space(6.0);
            ui.label(RichText::new(error).size(11.0).color(theme::DANGER));
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if ui_kit::modal_button(
                ui,
                icons::X,
                tr(locale, "Close"),
                ModalButtonStyle::Secondary,
                CONNECT_WIDTH,
                true,
            ) {
                close_settings(app);
            }
        });
    });
}

fn missing_opencode_section(ui: &mut egui::Ui, app: &mut EditorApp, locale: Locale) {
    ui.label(
        RichText::new(format!(
            "{} {}",
            icons::WARNING,
            tr(locale, "OpenCode is not installed")
        ))
        .size(12.0)
        .strong()
        .color(theme::WARNING),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            locale,
            "Install OpenCode on your system, then reopen the editor to use RAI-AGENT.",
        ))
        .size(11.0)
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(6.0);
    if ui_kit::modal_button(
        ui,
        icons::GLOBE,
        tr(locale, "Install OpenCode"),
        ModalButtonStyle::Primary,
        ui.available_width(),
        true,
    ) {
        plugins::action(app, "open_opencode_install", json!({}));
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
                DISCONNECT_WIDTH,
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
            // visible border (OUTLINE_SECONDARY reads on the dark panel).
            let width = (ui.available_width() - CONNECT_WIDTH - 8.0).max(110.0);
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
                CONNECT_WIDTH,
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
    if app.assistant.settings_opencode_connected {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("OpenCode account")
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
        });
    } else if ui_kit::modal_button(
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
