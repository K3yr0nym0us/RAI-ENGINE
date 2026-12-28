//! The tones built into the engine, listed with the project sounds.

use rai_engine_core::player_ui::game_menu::MenuSound;

use super::*;

pub(crate) fn built_in_name(sound: MenuSound, locale: Locale) -> &'static str {
    crate::editor::i18n::tr(
        locale,
        match sound {
            MenuSound::Hover => "Menu hover",
            MenuSound::Select => "Menu select",
            MenuSound::Open => "Menu open",
            MenuSound::Back => "Menu back",
        },
    )
}

/// One row per built-in tone: it can be heard but not removed.
pub(super) fn built_in_rows(ui: &mut egui::Ui, locale: Locale, actions: &mut Vec<LeftAction>) {
    for sound in MenuSound::ALL {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(4)
            .stroke(egui::Stroke::new(1.0, crate::editor::theme::BORDER))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    widgets::body_text(ui, built_in_name(sound, locale));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_action(
                            ui,
                            icons::PLAY,
                            18.0,
                            crate::editor::theme::INFO,
                            crate::editor::i18n::tr(locale, "Play sound"),
                        ) {
                            actions.push(LeftAction::PreviewMenuSound(sound.key()));
                        }
                        widgets::tiny(ui, crate::editor::i18n::tr(locale, "Built-in"));
                    });
                });
            });
        ui.add_space(4.0);
    }
}
