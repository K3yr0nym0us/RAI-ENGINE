//! Behaviour of the game menu shared by both engines; each one supplies its
//! screen, its settings and how they apply.

use std::path::PathBuf;
use std::time::Instant;

use crate::i18n::LocaleId;
use crate::i18n_runtime::I18nRuntime;
use crate::player_ui::PlayerUiButton;

use super::{
    KeyAction, MenuClip, MenuItemView, MenuPlatform, MenuRole, MenuSetting, MenuSound, MenuTab,
    PlayerSettings, SoundChoice, ValueText, bind_key, bound_key, center_slots, compact_rows,
    game_text, menu_role, remap_key, role_available, sound_choice, step_choice, tone,
};
const BUILT_IN_LANGUAGES: [&str; 6] = ["en", "es", "de", "pt-BR", "zh-Hans", "ja"];
const SETTINGS_FILE: &str = "player_settings.json";
/// Seconds the rows of a newly picked tab take to settle.
const TAB_TRANSITION_S: f32 = 0.18;

#[derive(Default)]
pub struct GameMenu {
    pub tab: MenuTab,
    pub settings: PlayerSettings,
    /// Key binding row waiting for a key.
    pub capturing: Option<KeyAction>,
    /// Where a built game keeps the settings; `None` in the editor.
    pub store: Option<PathBuf>,
    /// The player chose "Quit game".
    pub quit_requested: bool,
    /// The player chose "Restart level"; for engines without a level loader.
    pub restart_requested: bool,
    tab_changed: Option<Instant>,
    /// Tab shown while editing the screen: the one of the last picked element.
    edit_tab: MenuTab,
    /// `(open, back)` choice of every menu screen, by screen key.
    pub screen_sounds: std::collections::HashMap<String, (String, String)>,
    /// Project sounds already decoded.
    clips: Vec<MenuClip>,
}

impl GameMenu {
    /// Points the menu at the settings file of the built game in `build_root`.
    pub fn attach_store(&mut self, build_root: &std::path::Path) {
        let name: String = build_root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let name = if name.is_empty() { "game".into() } else { name };
        let path = crate::platform::user_data_dir()
            .join("games")
            .join(name)
            .join(SETTINGS_FILE);
        self.settings = PlayerSettings::load(&path);
        self.store = Some(path);
    }

    /// Drops the decoded sounds of a previously loaded project.
    pub fn clear_clips(&mut self) {
        self.clips.clear();
    }

    /// Drops the decoded copy of a removed project sound.
    pub fn forget_sound(&mut self, path: &str) {
        self.clips.retain(|clip| clip.path != path);
    }

    /// Interleaved samples, channels and rate of a built-in tone.
    #[must_use]
    pub fn tone_samples(sound: MenuSound, volume: f32) -> (Vec<f32>, u16, u32) {
        (tone(sound, volume), 1, super::SOUND_SAMPLE_RATE)
    }

    pub fn save(&self) {
        if let Some(path) = &self.store
            && let Err(error) = self.settings.save(path)
        {
            log::warn!("[menu] no se pudieron guardar los ajustes: {error}");
        }
    }
}

fn flag(on: bool) -> String {
    if on { "on" } else { "off" }.to_string()
}

/// Value of the rows no engine derives from its own state.
#[must_use]
pub fn stored_setting_value(settings: &PlayerSettings, setting: MenuSetting) -> String {
    if let Some(action) = setting.key_action() {
        return bound_key(settings, action);
    }
    let fallback = match setting {
        MenuSetting::InvertY => "off",
        MenuSetting::Hud => "on",
        MenuSetting::UiMotion => "full",
        _ => "100",
    };
    settings.get(setting).unwrap_or(fallback).to_string()
}

/// `on`/`off` value of a boolean row.
#[must_use]
pub fn flag_value(on: bool) -> String {
    flag(on)
}

pub trait GameMenuHost {
    fn menu_state(&self) -> &GameMenu;
    fn menu_state_mut(&mut self) -> &mut GameMenu;
    fn menu_platform(&self) -> MenuPlatform;
    fn menu_i18n(&self) -> &I18nRuntime;
    /// Element key of the open menu screen.
    fn menu_screen_key(&self) -> Option<String>;
    fn menu_buttons(&self, screen_key: &str) -> &[PlayerUiButton];
    fn menu_focused_key(&self) -> Option<&str>;
    fn set_menu_focused_key(&mut self, key: String);
    fn move_menu_focus(&mut self, delta: i32);
    /// Button picked in the UI editor.
    fn selected_menu_button(&self) -> Option<u32>;
    fn editing_menu(&self) -> bool;
    fn setting_value(&self, setting: MenuSetting) -> String;
    /// Applies one value to the running game without storing it.
    fn apply_setting(&mut self, setting: MenuSetting, value: &str);
    /// Rows that set several others at once; `true` when handled.
    fn apply_preset(&mut self, _setting: MenuSetting, _value: &str) -> bool {
        false
    }
    /// The level is being replayed inside one test run.
    fn menu_replaying(&self) -> bool {
        false
    }
    fn play_menu_tone(&mut self, samples: Vec<f32>, channels: u16, sample_rate: u32);
    /// Decodes the project sound with this name.
    fn load_menu_clip(&self, name: &str) -> Option<MenuClip>;
    fn redraw_menu(&mut self);
    fn resume_game(&mut self);
    fn restart_level(&mut self);

    /// Plays the project sound `name`; `false` when there is none.
    fn play_project_sound(&mut self, name: &str, volume: f32) -> bool {
        if !self.menu_state().clips.iter().any(|clip| clip.name == name) {
            let Some(clip) = self.load_menu_clip(name) else {
                return false;
            };
            self.menu_state_mut().clips.push(clip);
        }
        let Some(clip) = self
            .menu_state()
            .clips
            .iter()
            .find(|clip| clip.name == name)
        else {
            return false;
        };
        let samples = clip.samples.iter().map(|sample| sample * volume).collect();
        let (channels, rate) = (clip.channels, clip.sample_rate);
        self.play_menu_tone(samples, channels, rate);
        true
    }

    /// Plays what `choice` says for the moment `sound` stands for. A project
    /// sound that no longer exists falls back to the built-in tone.
    fn play_sound_choice(&mut self, choice: &str, sound: MenuSound, game_menu: bool) {
        let volume = self
            .setting_value(MenuSetting::UiVolume)
            .parse::<f32>()
            .map_or(1.0, |percent| (percent / 100.0).clamp(0.0, 1.0));
        if volume <= 0.0 {
            return;
        }
        match sound_choice(choice, game_menu) {
            SoundChoice::Silent => return,
            SoundChoice::Project(name) if self.play_project_sound(name, volume) => return,
            SoundChoice::Project(_) | SoundChoice::BuiltIn => {}
        }
        let (samples, channels, rate) = GameMenu::tone_samples(sound, volume);
        self.play_menu_tone(samples, channels, rate);
    }

    /// Hover or select sound of an element of the open menu.
    fn play_element_sound(&mut self, key: &str, sound: MenuSound) {
        let Some(screen) = self.menu_screen_key() else {
            return;
        };
        let choice = self
            .menu_buttons(&screen)
            .iter()
            .find(|button| button.key == key)
            .map(|button| match sound {
                MenuSound::Hover => button.hover_sound.clone(),
                _ => button.select_sound.clone(),
            })
            .unwrap_or_default();
        // Leaving the game has never made a sound of its own.
        let game_menu = self.game_menu_open() && menu_role(key) != Some(MenuRole::Quit);
        self.play_sound_choice(&choice, sound, game_menu);
    }

    /// Open or back sound of the open menu.
    fn play_screen_sound(&mut self, sound: MenuSound) {
        let Some(screen) = self.menu_screen_key() else {
            return;
        };
        let choice = self
            .menu_state()
            .screen_sounds
            .get(&screen)
            .map(|(open, back)| match sound {
                MenuSound::Open => open.clone(),
                _ => back.clone(),
            })
            .unwrap_or_default();
        let game_menu = self.game_menu_open();
        self.play_sound_choice(&choice, sound, game_menu);
    }

    /// `engine.play_sound`: a project sound, or a built-in tone by its key.
    fn play_script_sound(&mut self, name: &str) {
        if self.play_project_sound(name, 1.0) {
            return;
        }
        match MenuSound::from_key(name) {
            Some(sound) => {
                let (samples, channels, rate) = GameMenu::tone_samples(sound, 1.0);
                self.play_menu_tone(samples, channels, rate);
            }
            None => log::warn!("[audio] sonido desconocido: {name}"),
        }
    }

    fn menu_languages(&self) -> Vec<LocaleId> {
        let mut languages: Vec<LocaleId> = BUILT_IN_LANGUAGES
            .iter()
            .filter_map(|tag| LocaleId::parse(tag).ok())
            .collect();
        for catalog in &self.menu_i18n().snapshot().catalogs.catalogs {
            // `pt` and `zh` are aliases of the regional built-ins.
            let tag = catalog.locale.to_string();
            if tag != "pt" && tag != "zh" && !languages.contains(&catalog.locale) {
                languages.push(catalog.locale.clone());
            }
        }
        languages
    }

    fn menu_message(&self, key: &'static str) -> String {
        self.menu_i18n()
            .resolve(&game_text(key))
            .map(|text| text.display)
            .unwrap_or_default()
    }

    /// Whether the open menu has game menu elements.
    fn game_menu_open(&self) -> bool {
        self.menu_screen_key().is_some_and(|key| {
            self.menu_buttons(&key).iter().any(|button| {
                matches!(
                    menu_role(&button.key),
                    Some(MenuRole::Tab(_) | MenuRole::Option(_))
                )
            })
        })
    }

    /// Replays the stored choices over what the level just set.
    fn apply_player_settings(&mut self) {
        let platform = self.menu_platform();
        let stored: Vec<(MenuSetting, String)> = MenuSetting::ALL
            .into_iter()
            .filter(|setting| setting.available(platform))
            .filter_map(|setting| {
                let value = self.menu_state().settings.get(setting)?;
                Some((setting, value.to_string()))
            })
            .collect();
        for (setting, value) in stored {
            self.apply_setting(setting, &value);
        }
    }

    /// The editor preview must not keep the choices of a previous test run.
    fn reset_preview_player_settings(&mut self) {
        if self.menu_state().store.is_none() && !self.menu_replaying() {
            self.menu_state_mut().settings = PlayerSettings::default();
            self.apply_setting(MenuSetting::MasterVolume, "100");
        }
        self.menu_state_mut().capturing = None;
    }

    fn step_setting(&mut self, setting: MenuSetting, direction: i32) {
        let platform = self.menu_platform();
        if !setting.available(platform) {
            return;
        }
        if let Some(action) = setting.key_action() {
            self.menu_state_mut().capturing = Some(action);
            return;
        }
        let current = self.setting_value(setting);
        let next = if setting == MenuSetting::Language {
            let tags: Vec<String> = self
                .menu_languages()
                .iter()
                .map(ToString::to_string)
                .collect();
            let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
            step_choice(&tags, &current, direction, true)
        } else {
            step_choice(
                setting.choices(platform),
                &current,
                direction,
                setting.wraps(),
            )
        };
        let Some(next) = next else {
            return;
        };
        self.set_player_setting(setting, &next);
    }

    fn set_player_setting(&mut self, setting: MenuSetting, value: &str) {
        if self.apply_preset(setting, value) {
            return;
        }
        self.menu_state_mut().settings.set(setting, value);
        self.apply_setting(setting, value);
        self.menu_state().save();
    }

    /// The picked tab, or the first usable one.
    fn current_menu_tab(&self) -> MenuTab {
        let platform = self.menu_platform();
        let picked = self.menu_state().tab;
        std::iter::once(picked)
            .chain(MenuTab::ALL)
            .find(|tab| role_available(MenuRole::Tab(*tab), platform))
            .unwrap_or(picked)
    }

    fn select_menu_tab(&mut self, tab: MenuTab) {
        if self.menu_state().tab != tab {
            self.menu_state_mut().tab = tab;
            self.menu_state_mut().tab_changed = Some(Instant::now());
        }
        self.menu_state_mut().capturing = None;
    }

    fn step_menu_tab(&mut self, direction: i32) {
        let platform = self.menu_platform();
        let tabs: Vec<MenuTab> = MenuTab::ALL
            .into_iter()
            .filter(|tab| role_available(MenuRole::Tab(*tab), platform))
            .collect();
        let current = self.current_menu_tab();
        let Some(index) = tabs.iter().position(|tab| *tab == current) else {
            return;
        };
        let next = (index as i32 + direction).rem_euclid(tabs.len() as i32);
        self.select_menu_tab(tabs[next as usize]);
    }

    /// Built-in behaviour of a menu element. `true` when nothing else should
    /// run for this click.
    fn game_menu_click(&mut self, key: &str, direction: i32) -> bool {
        let Some(role) = menu_role(key) else {
            return false;
        };
        if role == MenuRole::Decoration || !role_available(role, self.menu_platform()) {
            return true;
        }
        match role {
            MenuRole::Tab(tab) => {
                self.select_menu_tab(tab);
                self.play_element_sound(key, MenuSound::Select);
            }
            MenuRole::Option(setting) => {
                self.play_element_sound(key, MenuSound::Select);
                self.step_setting(setting, direction);
                self.redraw_menu();
            }
            MenuRole::Resume => {
                self.play_element_sound(key, MenuSound::Back);
                self.resume_game();
            }
            MenuRole::Restart => {
                self.play_element_sound(key, MenuSound::Select);
                self.resume_game();
                self.restart_level();
            }
            MenuRole::Quit => {
                self.play_element_sound(key, MenuSound::Select);
                self.resume_game();
                self.menu_state_mut().quit_requested = true;
            }
            MenuRole::Decoration => {}
        }
        true
    }

    /// Keys with a menu meaning beyond the generic focus navigation.
    fn game_menu_key(&mut self, key: &str) -> bool {
        if !self.game_menu_open() {
            return false;
        }
        if let Some(action) = self.menu_state().capturing {
            self.menu_state_mut().capturing = None;
            if key != "ESC" {
                bind_key(&mut self.menu_state_mut().settings, action, key);
                self.menu_state().save();
                self.play_focused_sound(MenuSound::Select);
            }
            self.redraw_menu();
            return true;
        }
        let focused = self.menu_focused_key().and_then(menu_role);
        let direction = match key {
            "TAB" | "PAGE_NEXT" => {
                self.step_menu_tab(1);
                self.play_tab_sound();
                return true;
            }
            "PAGE_PREVIOUS" => {
                self.step_menu_tab(-1);
                self.play_tab_sound();
                return true;
            }
            "LEFT" => -1,
            "RIGHT" => 1,
            _ => return false,
        };
        match focused {
            Some(MenuRole::Option(setting)) if setting.key_action().is_none() => {
                self.step_setting(setting, direction);
                self.play_focused_sound(MenuSound::Select);
                self.redraw_menu();
            }
            Some(MenuRole::Tab(_)) => {
                self.step_menu_tab(direction);
                let tab = self.current_menu_tab().id();
                self.set_menu_focused_key(format!("menu_tab_{tab}"));
                self.play_focused_sound(MenuSound::Hover);
            }
            Some(MenuRole::Resume | MenuRole::Restart | MenuRole::Quit) => {
                self.move_menu_focus(direction);
            }
            _ => {}
        }
        true
    }

    /// The pointer moved onto another button.
    fn on_ui_menu_hover(&mut self) {
        self.play_focused_sound(MenuSound::Hover);
    }

    fn play_focused_sound(&mut self, sound: MenuSound) {
        if let Some(key) = self.menu_focused_key().map(str::to_string) {
            self.play_element_sound(&key, sound);
        }
    }

    /// Hover sound of the tab just switched to from the keyboard.
    fn play_tab_sound(&mut self) {
        let tab = self.current_menu_tab().id();
        self.play_element_sound(&format!("menu_tab_{tab}"), MenuSound::Hover);
    }

    /// Whether a keyed element of the open menu can take the focus.
    fn game_menu_focusable(&self, key: &str) -> bool {
        match menu_role(key) {
            Some(MenuRole::Decoration) => false,
            Some(MenuRole::Option(setting)) => {
                setting.tab() == self.current_menu_tab() && setting.available(self.menu_platform())
            }
            Some(role) => role_available(role, self.menu_platform()),
            None => true,
        }
    }

    /// The key the game should receive, after the player's bindings.
    fn remap_play_key(&self, key: &str) -> Option<String> {
        remap_key(&self.menu_state().settings, key)
    }

    fn hud_hidden_by_player(&self) -> bool {
        self.menu_state().settings.get(MenuSetting::Hud) == Some("off")
    }

    fn menu_motion_reduced(&self) -> bool {
        self.menu_state().settings.get(MenuSetting::UiMotion) == Some("reduced")
    }

    /// Render state of one element of a menu screen; `None` for other keys.
    fn player_ui_menu_item(&mut self, screen_key: &str, key: &str) -> Option<MenuItemView> {
        let role = menu_role(key)?;
        if !screen_key.starts_with("menu:") {
            return None;
        }
        let editing = self.editing_menu();
        let tab = if editing {
            self.edit_menu_tab(screen_key)
        } else {
            self.current_menu_tab()
        };
        let platform = self.menu_platform();
        let mut view = MenuItemView::default();
        match role {
            MenuRole::Tab(candidate) => {
                view.selected_tab = candidate == tab;
                if !editing {
                    view.hidden = !role_available(role, platform);
                    view.center_x = self.compacted_tab(screen_key, key, platform);
                }
            }
            MenuRole::Option(setting) => {
                view.hidden = setting.tab() != tab || (!editing && !setting.available(platform));
                if view.hidden {
                    return Some(view);
                }
                view.value = Some(self.setting_label(setting));
                if !editing {
                    view.center_y = self.compacted_row(screen_key, key, tab, platform);
                    view.appear = self.menu_state().tab_changed.map_or(1.0, |changed| {
                        if self.menu_motion_reduced() {
                            return 1.0;
                        }
                        (changed.elapsed().as_secs_f32() / TAB_TRANSITION_S).min(1.0)
                    });
                }
            }
            _ => view.hidden = !editing && !role_available(role, platform),
        }
        Some(view)
    }

    fn compacted_tab(&self, screen_key: &str, key: &str, platform: MenuPlatform) -> Option<f32> {
        let tabs: Vec<(&str, f32, bool)> = self
            .menu_buttons(screen_key)
            .iter()
            .filter_map(|button| match menu_role(&button.key) {
                Some(role @ MenuRole::Tab(_)) => Some((
                    button.key.as_str(),
                    button.center_x,
                    button.visible && role_available(role, platform),
                )),
                _ => None,
            })
            .collect();
        let index = tabs.iter().position(|(candidate, ..)| *candidate == key)?;
        let slots: Vec<(f32, bool)> = tabs.iter().map(|(_, x, on)| (*x, *on)).collect();
        center_slots(&slots).get(index).copied().flatten()
    }

    fn setting_label(&self, setting: MenuSetting) -> String {
        if setting.key_action().is_some() {
            if self.menu_state().capturing.map(KeyAction::setting) == Some(setting) {
                return self.menu_message("menu.press_key");
            }
            return self.setting_value(setting);
        }
        let value = self.setting_value(setting);
        if setting == MenuSetting::Language {
            return language_name(&value);
        }
        match setting.value_text(&value) {
            ValueText::Message(key) => self.menu_message(key),
            ValueText::Plain(text) => text,
        }
    }

    fn compacted_row(
        &self,
        screen_key: &str,
        key: &str,
        tab: MenuTab,
        platform: MenuPlatform,
    ) -> Option<f32> {
        let rows: Vec<(&str, f32, bool)> = self
            .menu_buttons(screen_key)
            .iter()
            .filter_map(|button| match menu_role(&button.key) {
                Some(MenuRole::Option(setting)) if setting.tab() == tab => Some((
                    button.key.as_str(),
                    button.center_y,
                    button.visible && setting.available(platform),
                )),
                _ => None,
            })
            .collect();
        let index = rows.iter().position(|(candidate, ..)| *candidate == key)?;
        let slots: Vec<(f32, bool)> = rows.iter().map(|(_, y, on)| (*y, *on)).collect();
        compact_rows(&slots).get(index).copied().flatten()
    }

    fn edit_menu_tab(&mut self, screen_key: &str) -> MenuTab {
        let picked = self.selected_menu_button().and_then(|id| {
            let button = self
                .menu_buttons(screen_key)
                .iter()
                .find(|button| button.id == id)?;
            match menu_role(&button.key)? {
                MenuRole::Tab(tab) => Some(tab),
                MenuRole::Option(setting) => Some(setting.tab()),
                _ => None,
            }
        });
        if let Some(tab) = picked {
            self.menu_state_mut().edit_tab = tab;
        }
        self.menu_state().edit_tab
    }

    /// Rows of the tabs the editor is not showing cannot be picked.
    fn player_ui_edit_hidden_button(&self, key: &str) -> bool {
        matches!(
            menu_role(key),
            Some(MenuRole::Option(setting)) if setting.tab() != self.menu_state().edit_tab
        )
    }
}

/// Each language in its own script, so players can always find theirs.
fn language_name(tag: &str) -> String {
    match tag {
        "en" => "English",
        "es" => "Español",
        "de" => "Deutsch",
        "pt-BR" => "Português (Brasil)",
        "zh-Hans" => "简体中文",
        "ja" => "日本語",
        other => other,
    }
    .to_string()
}
