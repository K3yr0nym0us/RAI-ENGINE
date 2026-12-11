use super::*;

pub(super) fn controls_body(
    ui: &mut egui::Ui,
    locale: Locale,
    controls: Option<&ControlSummary>,
    actions: &mut Vec<LeftAction>,
) {
    let enabled = controls.is_some();
    if controls.is_none() {
        widgets::note(
            ui,
            crate::editor::i18n::tr(
                locale,
                "Add a player to the scene to configure its controls.",
            ),
        );
    }

    let width = ui.available_width();
    let keyboard_count = controls.map_or(0, |controls| controls.keyboard.len());
    let gamepad_count = controls.map_or(0, |controls| controls.gamepad.len());
    let keyboard_label = format!(
        "{}  ({keyboard_count})",
        crate::editor::i18n::tr(locale, "Configure keyboard + mouse")
    );
    let gamepad_label = format!(
        "{}  ({gamepad_count})",
        crate::editor::i18n::tr(locale, "Configure gamepads")
    );

    ui.add_enabled_ui(enabled, |ui| {
        if widgets::wide_button_click_sized(
            ui,
            width,
            icons::KEYBOARD,
            &keyboard_label,
            crate::editor::i18n::tr(locale, "Configure player keyboard and mouse"),
            crate::editor::theme::INFO,
        ) {
            actions.push(LeftAction::OpenControlBindings("keyboard_mouse"));
        }
        ui.add_space(2.0);
        if widgets::wide_button_click_sized(
            ui,
            width,
            icons::GAME_CONTROLLER,
            &gamepad_label,
            crate::editor::i18n::tr(locale, "Configure player gamepads"),
            crate::editor::theme::WARNING,
        ) {
            actions.push(LeftAction::OpenControlBindings("gamepad"));
        }
    });
}
