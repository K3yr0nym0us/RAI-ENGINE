//! The game menu: an ordinary UI Menu screen whose button keys have a built-in
//! meaning (tabs, setting rows, actions). Authors restyle, move or delete the
//! elements in the UI editor; the engine only supplies behaviour and values.

mod host;
mod messages;
mod settings;
mod sound;
mod template;

pub use host::{GameMenu, GameMenuHost, flag_value, stored_setting_value};
pub use messages::{GAME_MENU_MESSAGES, NAMESPACE, game_text, message_source};
pub use settings::{
    KeyAction, MenuSetting, MenuTab, PlayerSettings, ValueText, bind_key, bound_key, displayed_key,
    remap_key, step_choice,
};
pub use sound::{
    MENU_CLIP_MAX_SECONDS, MenuClip, MenuSound, SOUND_BUILT_IN, SOUND_NONE, SOUND_SAMPLE_RATE,
    SoundChoice, clamped_pitch, clamped_volume, sound_choice, tone,
};
pub use template::default_game_menu;

pub const TAB_PREFIX: &str = "menu_tab_";
pub const OPTION_PREFIX: &str = "opt_";
pub const RESUME_KEY: &str = "menu_resume";
pub const RESTART_KEY: &str = "menu_restart";
pub const QUIT_KEY: &str = "menu_quit";
/// Dims the game; always covers the whole viewport.
pub const BACKDROP_KEY: &str = "menu_backdrop";
pub const PANEL_KEY: &str = "menu_panel";
pub const TITLE_KEY: &str = "menu_title";
pub const HINT_KEY: &str = "menu_hint";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRole {
    Tab(MenuTab),
    Option(MenuSetting),
    Resume,
    Restart,
    Quit,
    /// Panel, title, backdrop and hint: drawn, never focused or clicked.
    Decoration,
}

#[must_use]
pub fn menu_role(key: &str) -> Option<MenuRole> {
    if let Some(tab) = key.strip_prefix(TAB_PREFIX) {
        return MenuTab::parse(tab).map(MenuRole::Tab);
    }
    if let Some(setting) = key.strip_prefix(OPTION_PREFIX) {
        return MenuSetting::parse(setting).map(MenuRole::Option);
    }
    match key {
        RESUME_KEY => Some(MenuRole::Resume),
        RESTART_KEY => Some(MenuRole::Restart),
        QUIT_KEY => Some(MenuRole::Quit),
        BACKDROP_KEY | PANEL_KEY | TITLE_KEY | HINT_KEY => Some(MenuRole::Decoration),
        _ => None,
    }
}

/// What the running platform and project can really do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuPlatform {
    /// Play inside the editor: the window and the frame pacing are the editor's.
    pub embedded: bool,
    /// Phone or tablet: no keyboard, no window modes, no process to quit.
    pub mobile: bool,
    pub ray_tracing: bool,
    pub languages: usize,
    /// 2D engine: no scene lighting, camera lens or mouse look.
    pub flat: bool,
    /// Bit per [KeyAction::ALL] entry that nothing in the project listens to.
    pub unused_keys: u16,
}

#[must_use]
pub fn role_available(role: MenuRole, platform: MenuPlatform) -> bool {
    match role {
        MenuRole::Option(setting) => setting.available(platform),
        MenuRole::Quit => !platform.mobile,
        MenuRole::Tab(tab) => MenuSetting::ALL
            .into_iter()
            .any(|setting| setting.tab() == tab && setting.available(platform)),
        _ => true,
    }
}

/// Per-element render state of the open game menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItemView {
    pub hidden: bool,
    /// Current value of a setting row.
    pub value: Option<String>,
    pub selected_tab: bool,
    /// Replace the authored position so hidden rows and tabs leave no gap.
    pub center_x: Option<f32>,
    pub center_y: Option<f32>,
    /// `0..=1` entrance progress of the rows after a tab change.
    pub appear: f32,
}

impl Default for MenuItemView {
    fn default() -> Self {
        Self {
            hidden: false,
            value: None,
            selected_tab: false,
            center_x: None,
            center_y: None,
            appear: 1.0,
        }
    }
}

/// Reassigns the authored row positions (top first) to the visible rows.
/// `rows` is `(authored center_y, visible)`; the result is parallel to it.
#[must_use]
pub fn compact_rows(rows: &[(f32, bool)]) -> Vec<Option<f32>> {
    let mut slots: Vec<f32> = rows.iter().map(|(y, _)| *y).collect();
    slots.sort_by(|a, b| b.total_cmp(a));
    let mut order: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].1).collect();
    order.sort_by(|&a, &b| rows[b].0.total_cmp(&rows[a].0));
    let mut result = vec![None; rows.len()];
    for (slot, row) in slots.into_iter().zip(order) {
        result[row] = Some(slot);
    }
    result
}

/// Like [compact_rows] for a horizontal strip, kept centred.
#[must_use]
pub fn center_slots(slots: &[(f32, bool)]) -> Vec<Option<f32>> {
    let mirrored: Vec<(f32, bool)> = slots.iter().map(|(x, on)| (-x, *on)).collect();
    let packed: Vec<Option<f32>> = compact_rows(&mirrored)
        .into_iter()
        .map(|x| x.map(|x| -x))
        .collect();
    let used: Vec<f32> = packed.iter().flatten().copied().collect();
    if used.is_empty() {
        return packed;
    }
    let shift = slots.iter().map(|(x, _)| x).sum::<f32>() / slots.len() as f32
        - used.iter().sum::<f32>() / used.len() as f32;
    packed.into_iter().map(|x| x.map(|x| x + shift)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_roles() {
        assert_eq!(
            menu_role("menu_tab_audio"),
            Some(MenuRole::Tab(MenuTab::Audio))
        );
        assert_eq!(
            menu_role("opt_vsync"),
            Some(MenuRole::Option(MenuSetting::Vsync))
        );
        assert_eq!(menu_role("menu_panel"), Some(MenuRole::Decoration));
        assert_eq!(menu_role("opt_nothing"), None);
        assert_eq!(menu_role("slot_1"), None);
    }

    #[test]
    fn unsupported_rows_are_unavailable() {
        let preview = MenuPlatform {
            embedded: true,
            ..MenuPlatform::default()
        };
        let mobile = MenuPlatform {
            mobile: true,
            ..MenuPlatform::default()
        };
        let option = MenuRole::Option;
        assert!(!role_available(option(MenuSetting::Fullscreen), preview));
        assert!(!role_available(option(MenuSetting::FpsLimit), preview));
        assert!(!role_available(option(MenuSetting::BindForward), mobile));
        assert!(!role_available(option(MenuSetting::Language), preview));
        assert!(!role_available(MenuRole::Quit, mobile));
        assert!(role_available(MenuRole::Quit, preview));
    }

    #[test]
    fn hidden_tabs_keep_the_strip_centred() {
        let tabs = [(-0.3, false), (-0.1, true), (0.1, true), (0.3, true)];
        let packed = center_slots(&tabs);
        assert_eq!(packed[0], None);
        let used: Vec<f32> = packed.iter().flatten().copied().collect();
        assert!(used.iter().sum::<f32>().abs() < 1e-5);
        assert!(used.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn flat_games_offer_no_3d_rows() {
        let flat = MenuPlatform {
            flat: true,
            embedded: true,
            unused_keys: 0b1,
            ..MenuPlatform::default()
        };
        assert!(!role_available(MenuRole::Tab(MenuTab::Graphics), flat));
        assert!(!role_available(MenuRole::Option(MenuSetting::Fov), flat));
        assert!(!role_available(
            MenuRole::Option(MenuSetting::BindForward),
            flat
        ));
        assert!(role_available(
            MenuRole::Option(MenuSetting::BindJump),
            flat
        ));
    }

    #[test]
    fn hidden_rows_leave_no_gap() {
        let rows = [(0.4, true), (0.2, false), (0.0, true)];
        assert_eq!(compact_rows(&rows), [Some(0.4), None, Some(0.2)]);
    }
}
