//! Runtime of the game menu: applies the player's settings, keeps them in
//! built games and tells the HUD pass what each row shows.

use std::path::PathBuf;
use std::time::Instant;

use rai_engine_core::i18n::LocaleId;
use rai_engine_core::player_ui::game_menu::{
    KeyAction, MenuItemView, MenuPlatform, MenuRole, MenuSetting, MenuTab, PlayerSettings,
    ValueText, bind_key, bound_key, compact_rows, game_text, menu_role, remap_key, role_available,
    step_choice,
};

use crate::engine3d::config_3d::reflection_graphics::{ReflectionMode, ReflectionTier};
use crate::engine3d::config_3d::shadow_graphics::ShadowTier;
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
use crate::engine3d::engine::State;
use crate::engine3d::engine_command::{EngineCommand, EngineCommand3dOnly};

use super::menu_sounds::MenuSound;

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
    tab_changed: Option<Instant>,
    /// Tab shown while editing the screen: the one of the last picked element.
    edit_tab: MenuTab,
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
        let path = rai_engine_core::platform::user_data_dir()
            .join("games")
            .join(name)
            .join(SETTINGS_FILE);
        self.settings = PlayerSettings::load(&path);
        self.store = Some(path);
    }

    fn save(&self) {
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

/// `(shadows, textures, reflections, reflection tier, antialiasing)` of a preset.
fn preset(
    quality: &str,
) -> Option<(
    ShadowTier,
    TextureGraphicsTier,
    ReflectionMode,
    ReflectionTier,
    bool,
)> {
    let shadows = ShadowTier::from_wire(quality)?;
    let textures = TextureGraphicsTier::from_wire(quality)?;
    let (mode, tier, taa) = match quality {
        "low" => (ReflectionMode::Off, ReflectionTier::Off, false),
        "medium" => (ReflectionMode::Ssr, ReflectionTier::Medium, true),
        _ => (ReflectionMode::Ssr, ReflectionTier::High, true),
    };
    Some((shadows, textures, mode, tier, taa))
}

impl State {
    pub(crate) fn menu_platform(&self) -> MenuPlatform {
        MenuPlatform {
            embedded: self.embedded,
            mobile: cfg!(target_os = "android"),
            ray_tracing: self.vulkan.hw_rt(),
            languages: self.menu_languages().len(),
        }
    }

    fn menu_languages(&self) -> Vec<LocaleId> {
        let mut languages: Vec<LocaleId> = BUILT_IN_LANGUAGES
            .iter()
            .filter_map(|tag| LocaleId::parse(tag).ok())
            .collect();
        for catalog in &self.i18n.snapshot().catalogs.catalogs {
            // `pt` and `zh` are aliases of the regional built-ins.
            let tag = catalog.locale.to_string();
            if tag != "pt" && tag != "zh" && !languages.contains(&catalog.locale) {
                languages.push(catalog.locale.clone());
            }
        }
        languages
    }

    fn menu_message(&self, key: &'static str) -> String {
        self.i18n
            .resolve(&game_text(key))
            .map(|text| text.display)
            .unwrap_or_default()
    }

    /// Whether the open menu has game menu elements.
    pub(crate) fn game_menu_open(&self) -> bool {
        self.active_ui_menu_key()
            .and_then(|key| self.player_ui_buttons.get(&key))
            .is_some_and(|buttons| {
                buttons.iter().any(|button| {
                    matches!(
                        menu_role(&button.key),
                        Some(MenuRole::Tab(_) | MenuRole::Option(_))
                    )
                })
            })
    }

    pub(crate) fn setting_value(&self, setting: MenuSetting) -> String {
        let stored = self.game_menu.settings.get(setting).map(str::to_string);
        match setting {
            MenuSetting::Quality => {
                let current = (
                    self.shadow_tier,
                    self.setting_value(MenuSetting::Textures),
                    self.reflection_mode,
                    self.taa_enabled,
                );
                ["low", "medium", "high", "ultra"]
                    .into_iter()
                    .find(|quality| {
                        preset(quality).is_some_and(|(shadows, textures, mode, _, taa)| {
                            current.0 == shadows
                                && current.1 == textures.wire()
                                && current.2 == mode
                                && current.3 == taa
                        })
                    })
                    .unwrap_or("custom")
                    .to_string()
            }
            // A tier change may still be queued behind texture work.
            MenuSetting::Textures => {
                stored.unwrap_or_else(|| self.graphics_texture_tier.wire().to_string())
            }
            MenuSetting::Shadows => self.shadow_tier.wire().to_string(),
            MenuSetting::Reflections => self.reflection_mode.wire().to_string(),
            MenuSetting::Antialiasing => flag(self.taa_enabled),
            MenuSetting::FpsLimit => self.target_fps.to_string(),
            MenuSetting::Vsync => flag(self.vsync_enabled),
            MenuSetting::Fullscreen => flag(self.window.fullscreen().is_some()),
            MenuSetting::MasterVolume | MenuSetting::UiVolume | MenuSetting::Sensitivity => {
                stored.unwrap_or_else(|| "100".into())
            }
            MenuSetting::InvertY => stored.unwrap_or_else(|| "off".into()),
            MenuSetting::Hud => stored.unwrap_or_else(|| "on".into()),
            MenuSetting::UiMotion => stored.unwrap_or_else(|| "full".into()),
            MenuSetting::Fov => format!("{:.0}", self.camera.fov_y.to_degrees()),
            MenuSetting::Language => self.i18n.active_language().to_string(),
            setting => setting
                .key_action()
                .map(|action| bound_key(&self.game_menu.settings, action))
                .unwrap_or_default(),
        }
    }

    /// Applies one value to the running game without storing it.
    fn apply_setting(&mut self, setting: MenuSetting, value: &str) {
        let on = value == "on";
        match setting {
            MenuSetting::Textures => {
                if let Some(tier) = TextureGraphicsTier::from_wire(value) {
                    self.handle_command(EngineCommand::Only3d(
                        EngineCommand3dOnly::SetGraphicsTextureTier {
                            tier: tier.wire().to_string(),
                        },
                    ));
                }
            }
            MenuSetting::Shadows => {
                if let Some(tier) = ShadowTier::from_wire(value) {
                    self.set_shadow_tier(tier);
                }
            }
            MenuSetting::Reflections => {
                if let Some(mode) = ReflectionMode::from_wire(value) {
                    self.set_reflection_mode(mode);
                    if mode != ReflectionMode::Off && self.reflection_tier == ReflectionTier::Off {
                        self.set_reflection_tier(ReflectionTier::Medium);
                    }
                }
            }
            MenuSetting::Antialiasing => self.set_taa(on, None, None),
            MenuSetting::FpsLimit => {
                if let Ok(fps) = value.parse::<u64>() {
                    self.target_fps = fps.min(1000);
                }
            }
            MenuSetting::Vsync => self.set_vsync(on),
            MenuSetting::Fullscreen => {
                if self.menu_platform().embedded {
                    return;
                }
                self.window
                    .set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
            }
            MenuSetting::MasterVolume => {
                if let Ok(percent) = value.parse::<u8>() {
                    self.set_master_volume(f32::from(percent.min(100)) / 100.0);
                }
            }
            MenuSetting::Fov => {
                if let Ok(degrees) = value.parse::<f32>()
                    && degrees.is_finite()
                {
                    self.camera.fov_y = degrees.clamp(30.0, 85.0).to_radians();
                }
            }
            MenuSetting::Language => {
                if let Ok(language) = LocaleId::parse(value) {
                    self.set_active_language(language.clone());
                    self.set_formatting_locale(language);
                }
            }
            // Read where they are used.
            _ => {}
        }
    }

    /// Replays the stored choices over what the level just set.
    pub(crate) fn apply_player_settings(&mut self) {
        let platform = self.menu_platform();
        let stored: Vec<(MenuSetting, String)> = MenuSetting::ALL
            .into_iter()
            .filter(|setting| setting.available(platform))
            .filter_map(|setting| {
                let value = self.game_menu.settings.get(setting)?;
                Some((setting, value.to_string()))
            })
            .collect();
        for (setting, value) in stored {
            self.apply_setting(setting, &value);
        }
    }

    /// The editor preview must not keep the choices of a previous test run.
    pub(crate) fn reset_preview_player_settings(&mut self) {
        if self.game_menu.store.is_none() && !self.play_scenes.replaying() {
            self.game_menu.settings = PlayerSettings::default();
            self.set_master_volume(1.0);
        }
        self.game_menu.capturing = None;
    }

    pub(crate) fn step_setting(&mut self, setting: MenuSetting, direction: i32) {
        let platform = self.menu_platform();
        if !setting.available(platform) {
            return;
        }
        if let Some(action) = setting.key_action() {
            self.game_menu.capturing = Some(action);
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
        if setting == MenuSetting::Quality {
            let Some((shadows, textures, mode, tier, taa)) = preset(value) else {
                return;
            };
            self.set_player_setting(MenuSetting::Shadows, shadows.wire());
            self.set_player_setting(MenuSetting::Textures, textures.wire());
            self.set_player_setting(MenuSetting::Reflections, mode.wire());
            self.set_player_setting(MenuSetting::Antialiasing, &flag(taa));
            self.set_reflection_tier(tier);
            return;
        }
        self.game_menu.settings.set(setting, value);
        self.apply_setting(setting, value);
        self.game_menu.save();
    }

    fn select_menu_tab(&mut self, tab: MenuTab) {
        if self.game_menu.tab != tab {
            self.game_menu.tab = tab;
            self.game_menu.tab_changed = Some(Instant::now());
        }
        self.game_menu.capturing = None;
    }

    fn step_menu_tab(&mut self, direction: i32) {
        let len = MenuTab::ALL.len() as i32;
        let index = MenuTab::ALL
            .iter()
            .position(|tab| *tab == self.game_menu.tab)
            .unwrap_or(0) as i32;
        self.select_menu_tab(MenuTab::ALL[(index + direction).rem_euclid(len) as usize]);
    }

    /// Built-in behaviour of a menu element. `true` when nothing else should
    /// run for this click.
    pub(crate) fn game_menu_click(&mut self, key: &str, direction: i32) -> bool {
        let Some(role) = menu_role(key) else {
            return false;
        };
        if role == MenuRole::Decoration || !role_available(role, self.menu_platform()) {
            return true;
        }
        match role {
            MenuRole::Tab(tab) => {
                self.select_menu_tab(tab);
                self.play_menu_sound(MenuSound::Select);
            }
            MenuRole::Option(setting) => {
                self.play_menu_sound(MenuSound::Select);
                self.step_setting(setting, direction);
                self.rebuild_player_ui_overlay();
            }
            MenuRole::Resume => {
                self.play_menu_sound(MenuSound::Back);
                self.close_ui_menu();
            }
            MenuRole::Restart => {
                self.play_menu_sound(MenuSound::Select);
                self.close_ui_menu();
                self.play_scenes.restart_requested = true;
            }
            MenuRole::Quit => {
                self.close_ui_menu();
                self.game_menu.quit_requested = true;
            }
            MenuRole::Decoration => {}
        }
        true
    }

    /// Keys with a menu meaning beyond the generic focus navigation.
    pub(crate) fn game_menu_key(&mut self, key: &str) -> bool {
        if !self.game_menu_open() {
            return false;
        }
        if let Some(action) = self.game_menu.capturing {
            self.game_menu.capturing = None;
            if key != "ESC" {
                bind_key(&mut self.game_menu.settings, action, key);
                self.game_menu.save();
                self.play_menu_sound(MenuSound::Select);
            }
            self.rebuild_player_ui_overlay();
            return true;
        }
        let focused = self
            .player_ui_menu_focused_key
            .as_deref()
            .and_then(menu_role);
        let direction = match key {
            "TAB" | "PAGE_NEXT" => {
                self.step_menu_tab(1);
                self.play_menu_sound(MenuSound::Hover);
                return true;
            }
            "PAGE_PREVIOUS" => {
                self.step_menu_tab(-1);
                self.play_menu_sound(MenuSound::Hover);
                return true;
            }
            "LEFT" => -1,
            "RIGHT" => 1,
            _ => return false,
        };
        match focused {
            Some(MenuRole::Option(setting)) if setting.key_action().is_none() => {
                self.step_setting(setting, direction);
                self.play_menu_sound(MenuSound::Select);
                self.rebuild_player_ui_overlay();
            }
            Some(MenuRole::Tab(_)) => {
                self.step_menu_tab(direction);
                let tab = self.game_menu.tab.id();
                self.player_ui_menu_focused_key = Some(format!("menu_tab_{tab}"));
                self.play_menu_sound(MenuSound::Hover);
            }
            Some(MenuRole::Resume | MenuRole::Restart | MenuRole::Quit) => {
                self.focus_ui_menu_button(direction);
            }
            _ => {}
        }
        true
    }

    /// The pointer moved onto another button.
    pub(crate) fn on_ui_menu_hover(&mut self) {
        if self.game_menu_open() {
            self.play_menu_sound(MenuSound::Hover);
        }
    }

    /// Whether a keyed element of the open menu can take the focus.
    pub(crate) fn game_menu_focusable(&self, key: &str) -> bool {
        match menu_role(key) {
            Some(MenuRole::Decoration) => false,
            Some(MenuRole::Option(setting)) => {
                setting.tab() == self.game_menu.tab && setting.available(self.menu_platform())
            }
            Some(role) => role_available(role, self.menu_platform()),
            None => true,
        }
    }

    /// The key the game should receive, after the player's bindings.
    pub(crate) fn remap_play_key(&self, key: &str) -> Option<String> {
        remap_key(&self.game_menu.settings, key)
    }

    /// Multipliers for the look deltas: `(horizontal, vertical)`.
    pub(crate) fn look_scale(&self) -> (f32, f32) {
        let sensitivity = self
            .game_menu
            .settings
            .get(MenuSetting::Sensitivity)
            .and_then(|value| value.parse::<f32>().ok())
            .map_or(1.0, |percent| (percent / 100.0).clamp(0.1, 4.0));
        let invert = self.game_menu.settings.get(MenuSetting::InvertY) == Some("on");
        (sensitivity, if invert { -sensitivity } else { sensitivity })
    }

    pub(crate) fn hud_hidden_by_player(&self) -> bool {
        self.game_menu.settings.get(MenuSetting::Hud) == Some("off")
    }

    pub(crate) fn menu_motion_reduced(&self) -> bool {
        self.game_menu.settings.get(MenuSetting::UiMotion) == Some("reduced")
    }

    /// Render state of one element of a menu screen; `None` for other keys.
    pub(crate) fn player_ui_menu_item(
        &mut self,
        screen_key: &str,
        key: &str,
    ) -> Option<MenuItemView> {
        let role = menu_role(key)?;
        if !screen_key.starts_with("menu:") {
            return None;
        }
        let editing = self.player_ui_edit_active;
        let tab = if editing {
            self.edit_menu_tab(screen_key)
        } else {
            self.game_menu.tab
        };
        let platform = self.menu_platform();
        let mut view = MenuItemView::default();
        match role {
            MenuRole::Tab(candidate) => view.selected_tab = candidate == tab,
            MenuRole::Option(setting) => {
                view.hidden = setting.tab() != tab || (!editing && !setting.available(platform));
                if view.hidden {
                    return Some(view);
                }
                view.value = Some(self.setting_label(setting));
                if !editing {
                    view.center_y = self.compacted_row(screen_key, key, tab, platform);
                    view.appear = self.game_menu.tab_changed.map_or(1.0, |changed| {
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

    fn setting_label(&self, setting: MenuSetting) -> String {
        if setting.key_action().is_some() {
            if self.game_menu.capturing.map(KeyAction::setting) == Some(setting) {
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
            .player_ui_buttons
            .get(screen_key)?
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
        let picked = self.player_ui_selected_button_id.and_then(|id| {
            let button = self
                .player_ui_buttons
                .get(screen_key)?
                .iter()
                .find(|button| button.id == id)?;
            match menu_role(&button.key)? {
                MenuRole::Tab(tab) => Some(tab),
                MenuRole::Option(setting) => Some(setting.tab()),
                _ => None,
            }
        });
        if let Some(tab) = picked {
            self.game_menu.edit_tab = tab;
        }
        self.game_menu.edit_tab
    }

    /// Rows of the tabs the editor is not showing cannot be picked.
    pub(crate) fn player_ui_edit_hidden_button(&self, key: &str) -> bool {
        matches!(
            menu_role(key),
            Some(MenuRole::Option(setting)) if setting.tab() != self.game_menu.edit_tab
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
