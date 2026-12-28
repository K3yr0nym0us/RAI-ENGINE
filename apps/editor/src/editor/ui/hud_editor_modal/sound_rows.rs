//! Sounds of a menu screen (open, back) and of its buttons (hover, select).

use egui_phosphor::regular as icons;
use rai_engine_core::player_ui::game_menu::{
    MenuRole, MenuSound, SOUND_BUILT_IN, SOUND_NONE, SoundChoice, menu_role, sound_choice,
};
use serde_json::json;

use crate::editor::app::EditorApp;
use crate::editor::hud_editor::{self, HudElement};
use crate::editor::i18n::tr;

use super::super::components as ui_kit;
use super::creation::screen_elements;

/// Whether the edited screen has game menu elements, whose sounds default to
/// the built-in tones instead of silence.
fn game_menu_screen(app: &EditorApp) -> bool {
    screen_elements(app).iter().any(|element| {
        matches!(
            menu_role(&element.role),
            Some(MenuRole::Tab(_) | MenuRole::Option(_))
        )
    })
}

/// Caption, choice and preview. Returns the newly stored value.
fn sound_row(
    ui: &mut egui::Ui,
    app: &mut EditorApp,
    label: &str,
    salt: &str,
    current: &str,
    moment: MenuSound,
    game_menu: bool,
) -> Option<String> {
    let locale = app.cli.locale;
    let built_in = tr(locale, "Built-in sound").to_string();
    let silent = tr(locale, "No sound").to_string();
    let mut options = if game_menu {
        vec![(String::new(), built_in), (SOUND_NONE.to_string(), silent)]
    } else {
        vec![
            (String::new(), silent),
            (SOUND_BUILT_IN.to_string(), built_in),
        ]
    };
    options.extend(
        app.assets
            .sounds
            .iter()
            .filter_map(|sound| Some((sound.id.clone()?, sound.name.clone()))),
    );

    ui_kit::caption(ui, label);
    ui.add_space(4.0);
    let mut selected = Some(current.to_string());
    let changed = ui
        .horizontal(|ui| {
            let width = (ui.available_width()
                - ui_kit::SMALL_ICON_BUTTON_SIZE
                - ui.spacing().item_spacing.x)
                .max(80.0);
            let changed = ui_kit::combo_string_truncated(ui, salt, width, &options, &mut selected);
            if ui_kit::small_icon_button_click(ui, icons::PLAY, tr(locale, "Play sound")) {
                match sound_choice(current, game_menu) {
                    SoundChoice::Silent => {}
                    SoundChoice::BuiltIn => app.send_engine(json!({
                        "cmd": "preview_builtin_sound", "sound": moment.key()
                    })),
                    SoundChoice::Project(id) => {
                        let path = app
                            .assets
                            .sounds
                            .iter()
                            .find(|sound| sound.id.as_deref() == Some(id))
                            .map(|sound| sound.path.clone());
                        if let Some(path) = path {
                            app.send_engine(json!({
                                "cmd": "play_audio", "path": path, "loop_": false
                            }));
                        }
                    }
                }
            }
            changed
        })
        .inner;
    selected.filter(|value| changed && value != current)
}

/// Hover and select sounds of a menu button.
pub(super) fn element_sounds(ui: &mut egui::Ui, app: &mut EditorApp, element: &HudElement) {
    let locale = app.cli.locale;
    let game_menu = game_menu_screen(app) && menu_role(&element.role) != Some(MenuRole::Quit);
    let resume = menu_role(&element.role) == Some(MenuRole::Resume);
    for (label, field, current, moment) in [
        (
            "Hover sound",
            "hover_sound",
            element.hover_sound.as_str(),
            MenuSound::Hover,
        ),
        (
            "Select sound",
            "select_sound",
            element.select_sound.as_str(),
            if resume {
                MenuSound::Back
            } else {
                MenuSound::Select
            },
        ),
    ] {
        let salt = format!("hud_{field}_{}", element.id);
        if let Some(value) = sound_row(
            ui,
            app,
            tr(locale, label),
            &salt,
            current,
            moment,
            game_menu,
        ) {
            hud_editor::set_props(
                app,
                element,
                super::property_rows::single_prop(field, json!(value)),
            );
        }
        ui.add_space(8.0);
    }
}

/// Open and back sounds of the edited menu screen.
pub(super) fn screen_sounds(ui: &mut egui::Ui, app: &mut EditorApp) {
    let locale = app.cli.locale;
    let id = app.hud_editor.screen_id.clone();
    let Some((open, back)) = app
        .ui_screens
        .menu
        .iter()
        .find(|screen| screen.id == id)
        .map(|screen| (screen.open_sound.clone(), screen.back_sound.clone()))
    else {
        return;
    };
    let game_menu = game_menu_screen(app);
    for (label, current, moment) in [
        ("Open sound", open.as_str(), MenuSound::Open),
        ("Back sound", back.as_str(), MenuSound::Back),
    ] {
        let salt = format!("hud_screen_{}_{id}", moment.key());
        if let Some(value) = sound_row(
            ui,
            app,
            tr(locale, label),
            &salt,
            current,
            moment,
            game_menu,
        ) {
            if let Some(screen) = app.ui_screens.menu.iter_mut().find(|s| s.id == id) {
                match moment {
                    MenuSound::Open => screen.open_sound = value,
                    _ => screen.back_sound = value,
                }
            }
            app.sync_ui_kind("menu");
        }
        ui.add_space(8.0);
    }
}
