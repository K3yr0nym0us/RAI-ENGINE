//! Game menu sounds: the tones built into the engine and what replaces them.

use std::collections::BTreeMap;

use rai_engine_core::player_ui::game_menu::MenuSound;

use super::*;
use crate::editor::assets::AssetEntry;

fn event_name(sound: MenuSound, locale: Locale) -> &'static str {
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

/// One row per menu event: preview and the sound it plays.
pub(super) fn menu_sounds(
    ui: &mut egui::Ui,
    assigned: &BTreeMap<String, String>,
    project_sounds: &[&AssetEntry],
    locale: Locale,
    actions: &mut Vec<LeftAction>,
) {
    widgets::caption(ui, crate::editor::i18n::tr(locale, "Game menu sounds"));
    ui.add_space(4.0);

    let built_in = crate::editor::i18n::tr(locale, "Built-in sound");
    let mut options = vec![(String::new(), built_in.to_string())];
    options.extend(
        project_sounds
            .iter()
            .map(|sound| (sound.path.clone(), sound.name.clone())),
    );

    for sound in MenuSound::ALL {
        let current = assigned.get(sound.key());
        widgets::list_row(ui, event_name(sound, locale), 26.0, |ui| {
            if widgets::icon_action(
                ui,
                icons::PLAY,
                18.0,
                crate::editor::theme::INFO,
                crate::editor::i18n::tr(locale, "Play sound"),
            ) {
                actions.push(LeftAction::PreviewMenuSound(sound.key()));
            }
        });
        let mut selected = Some(current.cloned().unwrap_or_default());
        if widgets::combo_string_truncated(
            ui,
            &format!("menu_sound_{}", sound.key()),
            ui.available_width(),
            &options,
            &mut selected,
        ) {
            actions.push(LeftAction::SetMenuSound {
                sound: sound.key(),
                path: selected.filter(|path| !path.is_empty()),
            });
        }
        ui.add_space(8.0);
    }
}
